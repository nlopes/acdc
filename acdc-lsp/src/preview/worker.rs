//! A single worker owns the preview files and serializes writes to their
//! stable URLs. PDF rendering can delegate work to its own small pool.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    thread,
};

use tokio::sync::{Mutex, mpsc, oneshot};
use tower_lsp_server::jsonrpc::{Error, Result};
#[cfg(feature = "preview-pdf")]
use tower_lsp_server::ls_types::Uri;

use super::{PreviewInput, PreviewStore, RenderedPreview, request_failed};

#[derive(Default)]
pub(crate) struct Previews {
    worker: Mutex<Option<Worker>>,
}

struct Worker {
    sender: mpsc::Sender<Request>,
    finished: oneshot::Receiver<()>,
}

enum Request {
    Render(PreviewInput, oneshot::Sender<Result<RenderedPreview>>),
    #[cfg(feature = "preview-pdf")]
    Close(Uri),
}

impl Previews {
    pub(crate) async fn render(&self, input: PreviewInput) -> Result<RenderedPreview> {
        let (reply, result) = oneshot::channel();
        let mut slot = self.worker.lock().await;
        let worker = match slot.as_ref() {
            Some(worker) => worker,
            None => slot.insert(Worker::start().map_err(|error| {
                request_failed(format!("Could not start preview worker: {error}"))
            })?),
        };
        worker
            .sender
            .send(Request::Render(input, reply))
            .await
            .map_err(|_| Error::internal_error())?;
        drop(slot);
        result.await.map_err(|_| Error::internal_error())?
    }

    #[cfg(feature = "preview-pdf")]
    pub(crate) async fn close(&self, uri: Uri) {
        if let Some(worker) = self.worker.lock().await.as_ref() {
            let _ = worker.sender.send(Request::Close(uri)).await;
        }
    }

    pub(crate) async fn shutdown(&self) {
        if let Some(worker) = self.worker.lock().await.take() {
            drop(worker.sender);
            // Wait for in-flight work and temporary file cleanup off the runtime.
            let _ = worker.finished.await;
        }
    }
}

impl Worker {
    fn start() -> std::io::Result<Self> {
        let (sender, mut queue) = mpsc::channel(1);
        let (done, finished) = oneshot::channel();
        thread::Builder::new()
            .name("acdc-preview".into())
            .spawn(move || {
                let mut store = PreviewStore::default();
                while let Some(request) = queue.blocking_recv() {
                    match request {
                        Request::Render(input, reply) => {
                            if reply.is_closed() {
                                continue;
                            }
                            // Keep the worker and previously published previews
                            // available even if a converter panics.
                            let result = catch_unwind(AssertUnwindSafe(|| store.render(&input)))
                                .map_err(|_| Error::internal_error())
                                .and_then(|rendered| rendered.map_err(request_failed));
                            let _ = reply.send(result);
                            // The client can open the PDF while this worker
                            // releases old layout. Close and shutdown still
                            // wait for cleanup through the same queue.
                            #[cfg(feature = "preview-pdf")]
                            if let Some((_, active)) = &mut store.pdf {
                                active.session.finish_preview();
                            }
                        }
                        #[cfg(feature = "preview-pdf")]
                        Request::Close(uri) => store.close(&uri),
                    }
                }
                drop(store);
                let _ = done.send(());
            })?;
        Ok(Self { sender, finished })
    }
}

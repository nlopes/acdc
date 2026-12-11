#![cfg(feature = "network")]

use std::{
    error::Error,
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use acdc_parser::{
    Options, ParseResult, SafeMode,
    ast::{BlockKind, BlockRef, InlineKind},
    parse_file,
};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TempDocument {
    directory: PathBuf,
    path: PathBuf,
}

impl TempDocument {
    fn new(source: &str) -> io::Result<Self> {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "acdc-parser-uri-recovery-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&directory)?;
        let path = directory.join("main.adoc");
        fs::write(&path, source)?;
        Ok(Self { directory, path })
    }
}

impl Drop for TempDocument {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

struct ResponseServer {
    uri: String,
    stop: mpsc::Sender<()>,
    handle: Option<JoinHandle<io::Result<bool>>>,
}

impl ResponseServer {
    fn start(path: &str, response: String) -> io::Result<Self> {
        Self::start_with_close_check(path, response, false)
    }

    fn start_with_close_check(
        path: &str,
        response: String,
        expect_close: bool,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let uri = format!("http://{address}/{path}");
        let (stop, stopped) = mpsc::channel();
        let handle = thread::spawn(move || {
            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false)?;
                        read_request_headers(&mut stream)?;
                        if let Err(error) = stream.write_all(response.as_bytes())
                            && !matches!(
                                error.kind(),
                                io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset
                            )
                        {
                            return Err(error);
                        }
                        if expect_close {
                            // Limit the wait if the client incorrectly waits for the rest of the response.
                            stream.set_read_timeout(Some(Duration::from_secs(10)))?;
                            let mut byte = [0];
                            match stream.read(&mut byte) {
                                Ok(0) => (),
                                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => (),
                                Err(error) => return Err(error),
                                Ok(_) => {
                                    return Err(io::Error::other(
                                        "expected the client to close the response",
                                    ));
                                }
                            }
                        }
                        return Ok(true);
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        match stopped.try_recv() {
                            Ok(()) | Err(TryRecvError::Disconnected) => return Ok(false),
                            Err(TryRecvError::Empty) => thread::sleep(Duration::from_millis(5)),
                        }
                    }
                    Err(error) => return Err(error),
                }
            }
        });

        Ok(Self {
            uri,
            stop,
            handle: Some(handle),
        })
    }

    fn with_status(status: &str) -> io::Result<Self> {
        Self::start(
            "missing.adoc",
            format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
        )
    }

    fn with_truncated_body(body: &str) -> io::Result<Self> {
        Self::start(
            "truncated.adoc",
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len() + 1
            ),
        )
    }

    fn finish(mut self) -> TestResult {
        let _ = self.stop.send(());
        let handle = self
            .handle
            .take()
            .ok_or_else(|| io::Error::other("test server already finished"))?;
        let requested = handle
            .join()
            .map_err(|_| io::Error::other("test server thread failed"))??;
        assert!(requested);
        Ok(())
    }
}

impl Drop for ResponseServer {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_request_headers(stream: &mut TcpStream) -> io::Result<()> {
    let mut request = Vec::new();
    let mut buffer = [0; 1024];
    loop {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "request ended before its headers",
            ));
        }
        let bytes = buffer
            .get(..read)
            .ok_or_else(|| io::Error::other("socket read exceeded request buffer"))?;
        request.extend_from_slice(bytes);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            return Ok(());
        }
    }
}

fn refused_uri() -> io::Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let address = listener.local_addr()?;
    drop(listener);
    Ok(format!("http://{address}/missing.adoc"))
}

#[test]
fn finite_line_selection_closes_an_oversized_response_after_its_prefix() -> TestResult {
    let body = format!("Chosen.\n{}", "x".repeat(10 * 1024 * 1024));
    let server = ResponseServer::start(
        "large.adoc",
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ),
    )?;
    let (_document, parsed) = parse_authorized_uri(&server.uri)?;
    assert_eq!(paragraph_texts(&parsed)?, ["BEFORE", "Chosen.", "AFTER"]);
    assert_eq!(parsed.warnings(), []);
    server.finish()
}

#[test]
fn transfer_limit_still_applies_before_the_requested_line() -> TestResult {
    let body = format!("{}\nChosen.\n", "x".repeat(10 * 1024 * 1024));
    let server = ResponseServer::start(
        "large.adoc",
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ),
    )?;
    let document = TempDocument::new(&format!("include::{}[lines=2]", server.uri))?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Unsafe)
        .with_attribute("allow-uri-read", true)
        .build()?;
    match parse_file(&document.path, &options) {
        Err(error) if error.kind() == acdc_parser::ErrorKind::Network => {
            let message = error.to_string();
            assert!(message.contains("transfer limit"), "{message}");
        }
        Err(error) => return Err(format!("expected transfer limit, got {error:?}").into()),
        Ok(_) => return Err("expected transfer limit".into()),
    }
    server.finish()
}

#[test]
fn incomplete_http_tail_does_not_invalidate_a_completed_selection() -> TestResult {
    let server = ResponseServer::with_truncated_body("Chosen.\n")?;
    let (_document, parsed) = parse_authorized_uri(&server.uri)?;
    assert_eq!(paragraph_texts(&parsed)?, ["BEFORE", "Chosen.", "AFTER"]);
    assert_eq!(parsed.warnings(), []);
    server.finish()
}

#[test]
fn finite_line_selection_closes_before_the_server_sends_the_tail() -> TestResult {
    let server = ResponseServer::start_with_close_check(
        "prefix.adoc",
        "HTTP/1.1 200 OK\r\nContent-Length: 99999\r\nConnection: close\r\n\r\nChosen.\n"
            .to_string(),
        true,
    )?;
    let (_document, parsed) = parse_authorized_uri(&server.uri)?;
    assert_eq!(paragraph_texts(&parsed)?, ["BEFORE", "Chosen.", "AFTER"]);
    assert_eq!(parsed.warnings(), []);
    server.finish()
}

fn parse_authorized_uri(uri: &str) -> Result<(TempDocument, ParseResult), acdc_parser::Error> {
    let document = TempDocument::new(&format!("BEFORE\n\ninclude::{uri}[lines=1]\n\nAFTER"))?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Server)
        .with_attribute("allow-uri-read", true)
        .build()?;
    let result = parse_file(&document.path, &options)?;
    Ok((document, result))
}

fn paragraph_texts(result: &ParseResult) -> TestResult<Vec<String>> {
    result
        .document()
        .blocks()
        .map(|block| {
            let BlockKind::Paragraph(paragraph) = block.kind() else {
                return Err(format!("expected paragraph, got {block:?}").into());
            };
            paragraph
                .content()
                .inlines()
                .map(|inline| {
                    let InlineKind::Plain(text) = inline.kind() else {
                        return Err(format!("expected plain paragraph text, got {inline:?}").into());
                    };
                    Ok(text.text())
                })
                .collect::<TestResult<Vec<_>>>()
                .map(|parts| parts.concat())
        })
        .collect()
}

fn assert_uri_recovery(result: &ParseResult, uri: &str, source: &Path) -> TestResult {
    let unresolved = format!("Unresolved directive in main.adoc - include::{uri}[lines=1]");
    assert_eq!(
        paragraph_texts(result)?,
        ["BEFORE".to_string(), unresolved, "AFTER".to_string()]
    );
    let [warning] = result.warnings() else {
        return Err(format!("expected one warning, got {:?}", result.warnings()).into());
    };
    assert_eq!(
        warning.kind.to_string(),
        format!("include uri not readable: {uri}")
    );
    let Some(location) = warning.source_location() else {
        return Err("expected the warning to have a source location".into());
    };
    assert_eq!(location.file.as_deref(), Some(source));
    assert_eq!(location.location.start.line, 3);

    let Some(BlockKind::Paragraph(fallback)) =
        result.document().blocks().nth(1).map(BlockRef::kind)
    else {
        return Err("expected the fallback paragraph".into());
    };
    assert_eq!(fallback.location().start().line(), 3);
    assert!(fallback.location().start().include_chain().is_none());
    Ok(())
}

#[test]
fn connection_failure_inserts_fallback_and_continues() -> TestResult {
    let uri = refused_uri()?;
    let (document, result) = parse_authorized_uri(&uri)?;

    assert_uri_recovery(&result, &uri, &document.path)
}

#[test]
fn http_status_failure_inserts_fallback_and_continues() -> TestResult {
    let server = ResponseServer::with_status("404 Not Found")?;
    let (document, result) = parse_authorized_uri(&server.uri)?;

    assert_uri_recovery(&result, &server.uri, &document.path)?;
    server.finish()
}

#[test]
fn response_body_read_failure_inserts_fallback_and_continues() -> TestResult {
    let server = ResponseServer::with_truncated_body("PARTIAL")?;
    let (document, result) = parse_authorized_uri(&server.uri)?;

    assert_uri_recovery(&result, &server.uri, &document.path)?;
    server.finish()
}

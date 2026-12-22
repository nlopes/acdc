#![cfg(feature = "network")]

use std::{
    error::Error,
    fs,
    io::{self, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use acdc_parser::{
    Options, ParseResult, SafeMode,
    ast::{BlockKind, BlockRef, InlineKind, InlineRef},
    parse_file,
};

use super::http::read_request_headers;

type TestResult = Result<(), Box<dyn Error>>;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TempDocument {
    directory: PathBuf,
    path: PathBuf,
}

impl TempDocument {
    fn new(source: &str) -> io::Result<Self> {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "acdc-parser-uri-authority-{}-{sequence}",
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

struct TestServer {
    uri: String,
    downloaded_path: PathBuf,
    stop: mpsc::Sender<()>,
    handle: Option<JoinHandle<io::Result<bool>>>,
}

impl TestServer {
    fn start(body: &'static str) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let file_name = format!("remote-{}.adoc", listener.local_addr()?.port());
        Self::start_with_listener(listener, body, &file_name)
    }

    fn start_with_file_name(body: &'static str, file_name: &str) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        Self::start_with_listener(listener, body, file_name)
    }

    fn start_with_listener(
        listener: TcpListener,
        body: &'static str,
        file_name: &str,
    ) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let uri = format!("http://{address}/{file_name}");
        let downloaded_path = std::env::temp_dir().join(file_name);
        let (stop, stopped) = mpsc::channel();
        let handle = thread::spawn(move || {
            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        read_request_headers(&mut stream)?;
                        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        stream.write_all(response.as_bytes())?;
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
            downloaded_path,
            stop,
            handle: Some(handle),
        })
    }

    fn finish(mut self) -> io::Result<bool> {
        let _ = self.stop.send(());
        let handle = self
            .handle
            .take()
            .ok_or_else(|| io::Error::other("test server already finished"))?;
        handle
            .join()
            .map_err(|_| io::Error::other("test server thread failed"))?
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        let _ = fs::remove_file(&self.downloaded_path);
    }
}

fn assert_single_paragraph(result: &ParseResult, expected: &str) -> TestResult {
    let [BlockKind::Paragraph(paragraph)] = &*result
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(format!(
            "expected one paragraph, got {:?}",
            result.document().blocks().collect::<Vec<_>>()
        )
        .into());
    };
    let [InlineKind::Plain(text)] = &*paragraph
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(format!("expected plain paragraph text, got {paragraph:?}").into());
    };
    assert_eq!(text.text(), expected);
    Ok(())
}

fn paragraph_source_text(block: BlockKind<'_>) -> Result<String, Box<dyn Error>> {
    let BlockKind::Paragraph(paragraph) = block else {
        return Err(format!("expected paragraph, got {block:?}").into());
    };
    paragraph
        .content()
        .inlines()
        .map(|inline| {
            if let InlineKind::Plain(text) = inline.kind() {
                Ok(text.text().to_string())
            } else {
                Err(format!("expected plain text, got {inline:?}").into())
            }
        })
        .collect::<Result<Vec<_>, Box<dyn Error>>>()
        .map(|parts| parts.concat())
}

fn assert_include_fallback(result: &ParseResult, target: &str) -> TestResult {
    let [BlockKind::Paragraph(paragraph)] = &*result
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(format!(
            "expected one fallback paragraph, got {:?}",
            result.document().blocks().collect::<Vec<_>>()
        )
        .into());
    };
    let [InlineKind::Link(link)] = &*paragraph
        .content()
        .inlines()
        .map(InlineRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(format!("expected one fallback link, got {paragraph:?}").into());
    };
    assert_eq!(link.target().to_string(), target);
    assert!(link.text().is_empty());
    assert_eq!(link.roles().iter().collect::<Vec<_>>(), ["include"]);
    let [warning] = result.warnings() else {
        return Err("expected a content-recovery warning".into());
    };
    assert!(matches!(
        warning.kind,
        acdc_parser::WarningKind::ContentRecovery { .. }
    ));
    let location = warning
        .source_location()
        .ok_or("missing recovery location")?;
    assert!(location.file.is_some());
    assert_eq!(
        location.location.start.line,
        paragraph.location().start().line()
    );
    Ok(())
}

#[test]
fn server_waits_for_the_end_of_request_headers() -> TestResult {
    let server = TestServer::start("Remote content.")?;
    let address = server
        .uri
        .strip_prefix("http://")
        .and_then(|uri| uri.split_once('/'))
        .map(|(address, _)| address)
        .ok_or("test server address")?;
    let mut client = TcpStream::connect(address)?;
    client.set_read_timeout(Some(Duration::from_secs(3)))?;
    client.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n")?;
    client.shutdown(Shutdown::Write)?;
    assert_eq!(
        client.read(&mut [0])?,
        0,
        "server replied before the blank line"
    );
    let error = server
        .finish()
        .err()
        .ok_or("accepted an incomplete request")?;
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    Ok(())
}

#[test]
fn document_attribute_cannot_grant_uri_read_authority() -> TestResult {
    let server = TestServer::start("Remote content.")?;
    let document = TempDocument::new(&format!(":allow-uri-read:\n\ninclude::{}[]", server.uri))?;

    let options = Options::builder()
        .with_safe_mode(SafeMode::Server)
        .build()?;
    let result = parse_file(&document.path, &options)?;

    assert_include_fallback(&result, &server.uri)?;
    assert!(!server.finish()?);

    Ok(())
}

#[test]
fn caller_attribute_presence_grants_uri_read_authority() -> TestResult {
    for value in ["", "false"] {
        let server = TestServer::start("Remote content.")?;
        let document = TempDocument::new(&format!("include::{}[]", server.uri))?;
        let options = Options::builder()
            .with_safe_mode(SafeMode::Server)
            .with_attribute("allow-uri-read", value)
            .build()?;

        let result = parse_file(&document.path, &options)?;

        assert_single_paragraph(&result, "Remote content.")?;
        assert_eq!(result.warnings(), []);
        assert!(server.finish()?);
    }

    Ok(())
}

#[test]
fn authorized_uri_with_internal_spaces_uses_ureq_recovery() -> TestResult {
    let server = TestServer::start_with_file_name("Remote content.", "remote chapter.adoc")?;
    let document = TempDocument::new(&format!("BEFORE\n\ninclude::{}[]\n\nAFTER", server.uri))?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Server)
        .with_attribute("allow-uri-read", true)
        .build()?;

    let result = parse_file(&document.path, &options)?;

    let [before, unresolved, after] = &*result
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(format!(
            "expected before, unresolved directive, and after, got {:?}",
            result.document().blocks().collect::<Vec<_>>()
        )
        .into());
    };
    assert_eq!(paragraph_source_text(*before)?, "BEFORE");
    assert_eq!(
        paragraph_source_text(*unresolved)?,
        format!(
            "Unresolved directive in main.adoc - include::{}[]",
            server.uri
        )
    );
    assert_eq!(paragraph_source_text(*after)?, "AFTER");

    let [warning] = result.warnings() else {
        return Err(format!("expected one warning, got {:?}", result.warnings()).into());
    };
    assert_eq!(
        warning.kind.to_string(),
        format!("include uri not readable: {}", server.uri)
    );
    let Some(location) = warning.source_location() else {
        return Err("expected the warning to have a source location".into());
    };
    assert_eq!(location.file.as_deref(), Some(document.path.as_path()));
    assert_eq!(location.location.start.line, 3);
    assert!(!server.finish()?);

    Ok(())
}

#[test]
fn unset_caller_values_do_not_grant_uri_read_authority() -> TestResult {
    let options = [
        Options::builder()
            .with_safe_mode(SafeMode::Server)
            .with_attribute("allow-uri-read", false)
            .build()?,
        Options::builder()
            .with_safe_mode(SafeMode::Server)
            .with_attribute("allow-uri-read", ())
            .build()?,
    ];

    for options in options {
        let server = TestServer::start("Remote content.")?;
        let document = TempDocument::new(&format!("include::{}[]", server.uri))?;

        let result = parse_file(&document.path, &options)?;

        assert_include_fallback(&result, &server.uri)?;
        assert!(!server.finish()?);
    }

    Ok(())
}

#[test]
fn document_cannot_revoke_caller_uri_read_authority() -> TestResult {
    let server = TestServer::start("Remote content.")?;
    let document = TempDocument::new(&format!(":allow-uri-read!:\n\ninclude::{}[]", server.uri))?;
    let options = Options::builder()
        .with_safe_mode(SafeMode::Server)
        .with_attribute("allow-uri-read", true)
        .build()?;

    let result = parse_file(&document.path, &options)?;

    assert_single_paragraph(&result, "Remote content.")?;
    assert!(result.document().attributes().contains("allow-uri-read"));
    assert_eq!(result.warnings(), []);
    assert!(server.finish()?);

    Ok(())
}

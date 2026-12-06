use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use acdc_parser::{
    Options,
    ast::{BlockKind, BlockRef, InlineKind, InlineRef, ParagraphRef},
    parse_file,
};

type TestResult = Result<(), Box<dyn Error>>;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TempDocument {
    directory: PathBuf,
    main: PathBuf,
}

impl TempDocument {
    fn new(source: &str) -> io::Result<Self> {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "acdc-parser-uri-classification-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&directory)?;
        let main = directory.join("main.adoc");
        fs::write(&main, source)?;
        Ok(Self { directory, main })
    }

    fn write(&self, relative: impl AsRef<Path>, content: &str) -> io::Result<()> {
        let path = self.directory.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, content)
    }

    /// Plants the local file a URI target would name if it were read as a path. Windows
    /// rejects `:` in a file name, so there the target cannot name a local file at all.
    fn write_uri_decoy(&self, relative: &str) -> io::Result<()> {
        if cfg!(windows) {
            return Ok(());
        }
        self.write(relative, "LOCAL FILE MUST NOT BE READ")
    }
}

impl Drop for TempDocument {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn plain_text(paragraph: ParagraphRef<'_>) -> Result<String, Box<dyn Error>> {
    paragraph
        .content()
        .inlines()
        .map(|node| {
            let InlineKind::Plain(text) = node.kind() else {
                return Err(format!("unexpected inline node: {node:?}").into());
            };
            Ok(text.text())
        })
        .collect()
}

#[test]
fn denied_non_http_uri_uses_link_fallback_instead_of_local_file_handling() -> TestResult {
    let target = "ftp://example.test/part.adoc";
    let document = TempDocument::new(&format!("BEFORE\n\ninclude::{target}[]\n\nAFTER"))?;
    document.write_uri_decoy("ftp:/example.test/part.adoc")?;

    for compat_mode in [false, true] {
        let options = if compat_mode {
            Options::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .with_attribute("compat-mode", true)
                .build()?
        } else {
            Options::builder()
                .with_safe_mode(acdc_parser::SafeMode::Unsafe)
                .build()?
        };
        let result = parse_file(&document.main, &options)?;

        let [
            BlockKind::Paragraph(before),
            BlockKind::Paragraph(fallback),
            BlockKind::Paragraph(after),
        ] = &*result
            .document()
            .blocks()
            .map(BlockRef::kind)
            .collect::<Vec<_>>()
        else {
            return Err(format!(
                "unexpected blocks: {:?}",
                result.document().blocks().collect::<Vec<_>>()
            )
            .into());
        };
        assert_eq!(plain_text(*before)?, "BEFORE");
        assert_eq!(plain_text(*after)?, "AFTER");

        let [InlineKind::Link(link)] = &*fallback
            .content()
            .inlines()
            .map(InlineRef::kind)
            .collect::<Vec<_>>()
        else {
            return Err(format!("unexpected fallback: {fallback:?}").into());
        };
        assert_eq!(link.target().to_string(), target);
        assert_eq!(
            link.roles().iter().next(),
            (!compat_mode).then_some("include")
        );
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
        assert_eq!(location.file.as_deref(), Some(document.main.as_path()));
        assert_eq!(location.location.start.line, 3);
    }
    Ok(())
}

#[test]
fn authorized_unsupported_uri_recovers_without_reading_a_local_file() -> TestResult {
    let target = "ftp://example.test/part.adoc";
    let document = TempDocument::new(&format!("BEFORE\n\ninclude::{target}[]\n\nAFTER"))?;
    document.write_uri_decoy("ftp:/example.test/part.adoc")?;
    let options = Options::builder()
        .with_safe_mode(acdc_parser::SafeMode::Unsafe)
        .with_attribute("allow-uri-read", true)
        .build()?;

    let result = parse_file(&document.main, &options)?;

    let [
        BlockKind::Paragraph(before),
        BlockKind::Paragraph(fallback),
        BlockKind::Paragraph(after),
    ] = &*result
        .document()
        .blocks()
        .map(BlockRef::kind)
        .collect::<Vec<_>>()
    else {
        return Err(format!(
            "unexpected blocks: {:?}",
            result.document().blocks().collect::<Vec<_>>()
        )
        .into());
    };
    assert_eq!(plain_text(*before)?, "BEFORE");
    assert_eq!(plain_text(*after)?, "AFTER");
    let text = plain_text(*fallback)?;
    assert!(text.contains(&format!("include::{target}[]")));
    assert!(!text.contains("LOCAL FILE"));

    let [warning] = result.warnings() else {
        return Err(format!("unexpected warnings: {:?}", result.warnings()).into());
    };
    assert_eq!(
        warning.kind.to_string(),
        format!("include uri not readable: {target}")
    );
    let Some(location) = warning.source_location() else {
        return Err("expected a located warning".into());
    };
    assert_eq!(location.file.as_deref(), Some(document.main.as_path()));
    assert_eq!(location.location.start.line, 3);
    Ok(())
}

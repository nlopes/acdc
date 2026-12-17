//! On-demand previews of editor buffers in the system's external viewer.

use std::{borrow::Cow, collections::HashMap, io::Write, path::PathBuf, sync::Arc};

use acdc_converters_core::{Converter as _, Diagnostics, GeneratorMetadata, Options};
use acdc_converters_html::{Converter, HtmlVariant};
#[cfg(feature = "preview-pdf")]
use acdc_converters_pdf::PreviewSession;
use acdc_parser::{IncludeLoader, SafeMode, ast::DocumentRef};
use lol_html::{RewriteStrSettings, element, html_content::ContentType, rewrite_str};
use tempfile::{NamedTempFile, TempDir};
use tower_lsp_server::{
    jsonrpc::{Error, ErrorCode},
    ls_types::{
        CodeAction, CodeActionContext, CodeActionKind, Command, Uri, error_codes::REQUEST_FAILED,
    },
};

use crate::{config::AnalysisBackend, convert::file_path_to_uri};

mod worker;
pub(crate) use worker::Previews;

pub(crate) const COMMAND: &str = "acdc.preview";
pub(crate) const HTML_COMMAND: &str = "acdc.previewHtml";
#[cfg(not(feature = "preview-pdf"))]
const PDF_UNAVAILABLE: &str = "PDF preview requires an acdc-lsp build with the preview-pdf feature";

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PreviewFormat {
    Html,
    SemanticHtml,
    Pdf,
}

impl PreviewFormat {
    pub(crate) fn for_backend(backend: AnalysisBackend) -> Option<Self> {
        match backend {
            AnalysisBackend::Html5 => Some(Self::Html),
            AnalysisBackend::Html5s => Some(Self::SemanticHtml),
            AnalysisBackend::Pdf => Some(Self::Pdf),
            AnalysisBackend::Docbook5
            | AnalysisBackend::Manpage
            | AnalysisBackend::Markdown
            | AnalysisBackend::Terminal => None,
        }
    }

    const fn available(self) -> bool {
        !matches!(self, Self::Pdf) || cfg!(feature = "preview-pdf")
    }

    const fn title(self) -> &'static str {
        match self {
            Self::Html => "Preview AsciiDoc as HTML",
            Self::SemanticHtml => "Preview AsciiDoc as semantic HTML",
            Self::Pdf => "Preview AsciiDoc as PDF",
        }
    }

    const fn extension(self) -> &'static str {
        match self {
            Self::Html | Self::SemanticHtml => "html",
            Self::Pdf => "pdf",
        }
    }
}

pub(crate) fn request_failed(message: impl Into<Cow<'static, str>>) -> Error {
    Error {
        code: ErrorCode::ServerError(REQUEST_FAILED),
        message: message.into(),
        data: None,
    }
}

pub(crate) fn code_actions(
    uri: &Uri,
    context: &CodeActionContext,
    backend: AnalysisBackend,
) -> Vec<CodeAction> {
    if context.only.as_ref().is_some_and(|kinds| {
        !kinds
            .iter()
            .any(|kind| kind.as_str().is_empty() || *kind == CodeActionKind::SOURCE)
    }) {
        return Vec::new();
    }
    let mut actions = Vec::new();
    if let Some(format) = PreviewFormat::for_backend(backend)
        && format.available()
    {
        actions.push(code_action(uri, COMMAND, format.title()));
    }
    if backend != AnalysisBackend::Html5 {
        actions.push(code_action(uri, HTML_COMMAND, PreviewFormat::Html.title()));
    }
    actions
}

fn code_action(uri: &Uri, command: &str, title: &str) -> CodeAction {
    CodeAction {
        title: title.into(),
        kind: Some(CodeActionKind::SOURCE),
        command: Some(Command {
            title: title.into(),
            command: command.into(),
            arguments: Some(vec![serde_json::json!(uri)]),
        }),
        ..CodeAction::default()
    }
}

#[cfg(feature = "preview-pdf")]
#[derive(Default)]
struct ActivePdf {
    session: PreviewSession,
    revision: Option<(std::sync::Weak<String>, acdc_parser::CompatibilityMode)>,
}

#[cfg(feature = "preview-pdf")]
impl ActivePdf {
    fn same_revision(&self, input: &PreviewInput) -> bool {
        // The workspace keeps this allocation only when it can move the
        // existing analysis to a new version of exactly the same text.
        self.revision.as_ref().is_some_and(|(text, mode)| {
            *mode == input.compatibility_mode && text.ptr_eq(&Arc::downgrade(&input.text))
        })
    }

    fn can_repeat(&self, input: &PreviewInput) -> bool {
        // The workspace offers a snapshot only for a matching PDF configuration
        // without includes, timestamps or parse diagnostics. Check the live
        // version separately. Queued requests still hold their old text.
        self.same_revision(input)
            && input
                .pdf_parse
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .is_some()
    }

    fn repeat(&mut self, input: &PreviewInput) -> Option<Cow<'_, [u8]>> {
        if self.can_repeat(input) {
            self.session.repeat_without_images()
        } else {
            None
        }
    }
}

/// Keeps preview URLs valid until shutdown, including after a buffer is closed.
#[derive(Default)]
pub(crate) struct PreviewStore {
    // Close the active PDF handle before removing its directory.
    #[cfg(feature = "preview-pdf")]
    pdf: Option<(Uri, ActivePdf)>,
    directory: Option<TempDir>,
    files: HashMap<(Uri, PreviewFormat), PathBuf>,
    #[cfg(feature = "preview-pdf")]
    pdf_pool: std::cell::OnceCell<Option<rayon::ThreadPool>>,
}

pub(crate) struct RenderedPreview {
    pub(crate) uri: Uri,
    pub(crate) warnings: Vec<String>,
}

pub(crate) struct PreviewInput {
    #[cfg(feature = "preview-pdf")]
    pub(crate) pdf_parse: Option<std::sync::Weak<acdc_parser::ParseResult>>,
    pub(crate) compatibility_mode: acdc_parser::CompatibilityMode,
    pub(crate) format: PreviewFormat,
    pub(crate) source_uri: Uri,
    pub(crate) text: Arc<String>,
    pub(crate) base_dir: Option<PathBuf>,
    pub(crate) include_loader: IncludeLoader,
}

impl PreviewStore {
    #[cfg(feature = "preview-pdf")]
    fn close(&mut self, uri: &Uri) {
        if self.pdf.as_ref().is_some_and(|(active, _)| active == uri) {
            self.pdf = None;
        }
    }

    pub(crate) fn render(&mut self, input: &PreviewInput) -> Result<RenderedPreview, String> {
        // Only put the session back after the new PDF has been published.
        // A failed render or a switch to another document drops its cache.
        #[cfg(feature = "preview-pdf")]
        let mut session = self.pdf.take().filter(|(uri, _)| *uri == input.source_uri);
        if self.directory.is_none() {
            self.directory = Some(
                tempfile::Builder::new()
                    .prefix("acdc-lsp-preview-")
                    .tempdir()
                    .map_err(|error| format!("Could not create preview directory: {error}"))?,
            );
        }
        let directory = self.directory.as_ref().ok_or("Missing preview directory")?;
        // Browser launchers resolve symlinks; fragment links must use that same URL.
        let directory_path = directory
            .path()
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let key = (input.source_uri.clone(), input.format);
        let path = self.files.get(&key).cloned().unwrap_or_else(|| {
            directory_path.join(format!(
                "preview-{}.{}",
                self.files.len(),
                input.format.extension()
            ))
        });
        let uri = file_path_to_uri(&path).ok_or("Could not create preview file URI")?;
        let snapshot = |bytes: &[u8]| -> Result<NamedTempFile, String> {
            let mut file =
                NamedTempFile::new_in(directory.path()).map_err(|error| error.to_string())?;
            file.write_all(bytes).map_err(|error| error.to_string())?;
            Ok(file)
        };
        let (file, warnings) = match input.format {
            PreviewFormat::Html | PreviewFormat::SemanticHtml => {
                let variant = if input.format == PreviewFormat::Html {
                    HtmlVariant::Standard
                } else {
                    HtmlVariant::Semantic
                };
                let (bytes, warnings) = render_html(input, &uri, variant)?;
                (snapshot(&bytes)?, warnings)
            }
            #[cfg(feature = "preview-pdf")]
            PreviewFormat::Pdf => {
                let (_, active) = session.get_or_insert_with(|| {
                    (
                        input.source_uri.clone(),
                        ActivePdf {
                            session: PreviewSession::with_deferred_cleanup(),
                            revision: None,
                        },
                    )
                });
                if active.can_repeat(input)
                    && let Some(file) = active
                        .session
                        .copy_published_without_images(directory.path())
                        .map_err(|error| error.to_string())?
                {
                    (file, Vec::new())
                } else if let Some(bytes) = active.repeat(input) {
                    (snapshot(&bytes)?, Vec::new())
                } else {
                    let pool = self.pdf_pool.get_or_init(preview_pool);
                    let (bytes, warnings) = match pool {
                        Some(pool) => on_layout_worker(pool, || render_pdf(input, active))?,
                        None => render_pdf(input, active)?,
                    };
                    active.revision = input
                        .pdf_parse
                        .as_ref()
                        .filter(|parse| warnings.is_empty() && parse.strong_count() > 0)
                        .map(|_| (Arc::downgrade(&input.text), input.compatibility_mode));
                    (snapshot(&bytes)?, warnings)
                }
            }
            #[cfg(not(feature = "preview-pdf"))]
            PreviewFormat::Pdf => return Err(PDF_UNAVAILABLE.into()),
        };

        // Replace the previous snapshot only after conversion and writing succeed.
        let published = file.persist(&path).map_err(|error| error.to_string())?;
        #[cfg(feature = "preview-pdf")]
        if input.format == PreviewFormat::Pdf
            && let Some((_, active)) = &mut session
        {
            active.session.record_published_pdf(published);
        }
        #[cfg(not(feature = "preview-pdf"))]
        drop(published);
        self.files.insert(key, path);
        #[cfg(feature = "preview-pdf")]
        {
            self.pdf = session;
        }
        Ok(RenderedPreview { uri, warnings })
    }
}

#[cfg(all(test, feature = "preview-pdf"))]
#[test]
fn pdf_preview_shares_only_the_matching_editor_revision() -> Result<(), Box<dyn std::error::Error>>
{
    use acdc_parser::CompatibilityMode;

    use crate::{config::ServerOptions, state::Workspace};

    let workspace = Workspace::new();
    let uri: Uri = "untitled:shared.adoc".parse()?;
    let text = "= Preview\n\nifdef::backend-pdf[]\n== Only in PDF\nendif::[]\n\nifndef::allow-uri-read[]\nLocal only.\nendif::[]\n";
    for mode in [CompatibilityMode::Asciidoctor, CompatibilityMode::Draft] {
        workspace.initialize_analysis(
            ServerOptions {
                backend: AnalysisBackend::Pdf,
                compatibility_mode: mode,
            },
            Vec::new(),
        );
        workspace.update_document(uri.clone(), text.to_owned(), 1);
        let input = workspace.preview_input(uri.clone(), false)?;
        assert!(
            workspace
                .preview_input(uri.clone(), true)?
                .pdf_parse
                .is_none()
        );
        let snapshot = input.pdf_parse.as_ref().ok_or("missing shared parse")?;
        {
            let shared = snapshot.upgrade().ok_or("expired parse")?;
            let current = workspace.get_document(&uri).ok_or("missing document")?;
            assert!(std::ptr::eq(
                shared.as_ref(),
                current.ast().ok_or("missing parse")?
            ));
            assert!(!shared.document().attributes().contains("allow-uri-read"));
        }
        let expected = render_pdf(&input, &mut ActivePdf::default())?;
        workspace.update_document(uri.clone(), "Changed.".to_owned(), 2);
        assert!(snapshot.upgrade().is_none());
        // A queued request still has its original text if the index has moved on.
        let fresh = render_pdf(&input, &mut ActivePdf::default())?;
        assert_eq!(expected.1, fresh.1);
        assert!(
            expected.0 == fresh.0,
            "queued preview rendered a different document"
        );
        workspace.update_document(uri.clone(), "= Title\n\n=== Skipped Level\n".to_owned(), 3);
        let warned = workspace.preview_input(uri.clone(), false)?;
        assert!(warned.pdf_parse.is_none());
        let (_, warnings) = render_pdf(&warned, &mut ActivePdf::default())?;
        assert!(
            warnings
                .iter()
                .any(|message| message.contains("section title out of sequence")),
            "missing parser warning in {warnings:?}"
        );
    }
    Ok(())
}

#[cfg(all(test, feature = "preview-pdf"))]
#[test]
fn html_previews_leave_pdf_workers_idle() -> Result<(), Box<dyn std::error::Error>> {
    let mut store = PreviewStore::default();
    let mut input = PreviewInput {
        pdf_parse: None,
        compatibility_mode: acdc_parser::CompatibilityMode::default(),
        format: PreviewFormat::Html,
        source_uri: "untitled:formats.adoc".parse()?,
        text: Arc::new("= Formats\n\nPreview text.\n".into()),
        base_dir: None,
        include_loader: IncludeLoader::Disabled,
    };
    store.render(&input)?;
    input.format = PreviewFormat::SemanticHtml;
    store.render(&input)?;
    assert!(store.pdf_pool.get().is_none());
    input.format = PreviewFormat::Pdf;
    store.render(&input)?;
    let pool = store.pdf_pool.get().ok_or("PDF worker setup was skipped")?;
    if let Some(pool) = pool {
        assert_eq!(pool.current_num_threads(), 2);
    }
    Ok(())
}

#[cfg(all(test, feature = "preview-pdf"))]
#[test]
fn same_editor_revision_still_tracks_swapped_missing_and_restored_images()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{config::ServerOptions, state::Workspace};

    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let uri = file_path_to_uri(&root.join("report.adoc")).ok_or("invalid path")?;
    let a = root.join("a.svg");
    let b = root.join("b.svg");
    let red = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="red"/></svg>"#;
    let tan = red.replace("red", "tan");
    std::fs::write(&a, red)?;
    std::fs::write(&b, &tan)?;
    let workspace = Workspace::new();
    workspace.initialize_analysis(
        ServerOptions {
            backend: AnalysisBackend::Pdf,
            compatibility_mode: acdc_parser::CompatibilityMode::default(),
        },
        Vec::new(),
    );
    let text = "= Preview\n\nimage::a.svg[A]\n\nimage::b.svg[B]\n";
    workspace.update_document(uri.clone(), text.to_owned(), 1);
    let input = workspace.preview_input(uri, false)?;
    let mut store = PreviewStore::default();
    let first = store.render(&input)?;
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let path = first.uri.to_file_path().ok_or("missing output file")?;
    let original = std::fs::read(&path)?;
    let (_, active) = store.pdf.as_ref().ok_or("lost PDF session")?;
    assert!(active.same_revision(&input));
    store.render(&input)?;
    assert!(std::fs::read(&path)? == original);
    std::fs::write(&a, tan)?;
    std::fs::write(&b, red)?;
    let changed = store.render(&input)?;
    let swapped = std::fs::read(&path)?;
    assert!(swapped != original);
    assert_eq!(changed.warnings, Vec::<String>::new());
    assert!(swapped == render_pdf(&input, &mut ActivePdf::default())?.0);

    std::fs::remove_file(&b)?;
    let missing = store.render(&input)?;
    assert!(
        missing
            .warnings
            .iter()
            .any(|message| message.contains("b.svg"))
    );
    let (_, active) = store.pdf.as_ref().ok_or("lost PDF session")?;
    assert!(!active.same_revision(&input));
    std::fs::write(&b, red)?;
    assert_eq!(store.render(&input)?.warnings, Vec::<String>::new());
    assert!(std::fs::read(&path)? == swapped);
    Ok(())
}

#[cfg(all(test, feature = "preview-pdf"))]
#[test]
fn repeated_pdf_needs_the_same_live_editor_revision() -> Result<(), Box<dyn std::error::Error>> {
    use crate::{config::ServerOptions, state::Workspace};

    let workspace = Workspace::new();
    let settings = ServerOptions {
        backend: AnalysisBackend::Pdf,
        compatibility_mode: acdc_parser::CompatibilityMode::Asciidoctor,
    };
    workspace.initialize_analysis(settings, Vec::new());
    let uri: Uri = "untitled:repeat.adoc".parse()?;
    let text = "= Preview\n\nHello.\n";
    workspace.update_document(uri.clone(), text.to_owned(), 1);
    let mut store = PreviewStore::default();
    let first = workspace.preview_input(uri.clone(), false)?;
    let published = store.render(&first)?.uri;
    let path = published.to_file_path().ok_or("missing output file")?;
    let original = std::fs::read(&path)?;
    std::fs::write(&path, "replaced")?;
    store.render(&workspace.preview_input(uri.clone(), true)?)?;
    let repeated = workspace.preview_input(uri.clone(), false)?;
    let (_, active) = store.pdf.as_mut().ok_or("lost PDF session")?;
    assert!(matches!(active.repeat(&repeated), Some(Cow::Borrowed(_))));
    assert_eq!(store.render(&repeated)?.uri, published);
    assert!(std::fs::read(&path)? == original);

    workspace.update_document(uri.clone(), text.to_owned(), 2);
    let next = workspace.preview_input(uri.clone(), false)?;
    let (_, active) = store.pdf.as_mut().ok_or("lost PDF session")?;
    assert!(active.repeat(&first).is_none());
    assert!(matches!(active.repeat(&next), Some(Cow::Borrowed(bytes)) if bytes == original));
    assert_eq!(store.render(&next)?.uri, published);
    assert!(std::fs::read(&path)? == original);

    workspace.initialize_analysis(
        ServerOptions {
            backend: AnalysisBackend::Pdf,
            compatibility_mode: acdc_parser::CompatibilityMode::Draft,
        },
        Vec::new(),
    );
    let changed_mode = workspace.preview_input(uri.clone(), false)?;
    let (_, active) = store.pdf.as_mut().ok_or("lost PDF session")?;
    assert!(Arc::ptr_eq(&next.text, &changed_mode.text));
    assert!(!active.same_revision(&changed_mode));
    assert!(active.repeat(&changed_mode).is_none());
    workspace.initialize_analysis(settings, Vec::new());
    workspace.update_document(uri.clone(), "Changed.".to_owned(), 3);
    let edited = workspace.preview_input(uri, false)?;
    assert_eq!(next.compatibility_mode, edited.compatibility_mode);
    assert!(active.repeat(&next).is_none());
    assert!(active.repeat(&edited).is_none());
    store.render(&edited)?;
    assert!(std::fs::read(&path)? != original);
    Ok(())
}

#[cfg(all(test, feature = "preview-pdf"))]
#[test]
fn resending_identical_text_still_checks_images_on_disk() -> Result<(), Box<dyn std::error::Error>>
{
    use crate::{config::ServerOptions, state::Workspace};

    let directory = tempfile::tempdir()?;
    let root = directory.path().canonicalize()?;
    let uri = file_path_to_uri(&root.join("article.adoc")).ok_or("invalid path")?;
    let image = root.join("figure.svg");
    let red = r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><circle cx="6" cy="6" r="6" fill="red"/></svg>"#;
    let tan = red.replace("red", "tan");
    let workspace = Workspace::new();
    workspace.initialize_analysis(
        ServerOptions {
            backend: AnalysisBackend::Pdf,
            compatibility_mode: acdc_parser::CompatibilityMode::default(),
        },
        Vec::new(),
    );
    let input = |version| {
        workspace.update_document(uri.clone(), "image::figure.svg[]\n".to_owned(), version);
        workspace.preview_input(uri.clone(), false)
    };
    std::fs::write(&image, red)?;
    let mut store = PreviewStore::default();
    let first = store.render(&input(1)?)?;
    let path = first.uri.to_file_path().ok_or("missing output file")?;
    let original = std::fs::read(&path)?;
    std::fs::write(&image, &tan)?;
    let next = input(2)?;
    let (_, active) = store.pdf.as_mut().ok_or("lost PDF session")?;
    assert!(active.same_revision(&next));
    assert!(active.repeat(&next).is_none());
    let warnings = store.render(&next)?.warnings;
    assert!(warnings.is_empty(), "{warnings:?}");
    let changed = std::fs::read(&path)?;
    assert!(changed != original);
    assert!(changed == render_pdf(&next, &mut ActivePdf::default())?.0);

    std::fs::remove_file(&image)?;
    let missing = store.render(&input(3)?)?;
    assert!(
        missing
            .warnings
            .iter()
            .any(|message| message.contains("figure.svg"))
    );
    assert!(std::fs::read(&path)? != changed);
    std::fs::write(&image, red)?;
    let warnings = store.render(&input(4)?)?.warnings;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(std::fs::read(&path)? == original);
    Ok(())
}

#[cfg(all(test, feature = "preview-pdf"))]
#[test]
fn html_preview_preserves_the_published_pdf_handle() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Seek;

    // Fill the PDF metadata without laying out a large document. Escaping
    // ampersands in the XML title takes the PDF past the in-memory limit.
    let markup = String::from(
        r#"#set document(title: "&" * 1800000)
Preview"#,
    );
    let mut session = PreviewSession::default();
    let (assets, config) = Default::default();
    let first = session.render_generated(markup.clone(), &assets, &config)?;
    assert!(first.pdf.len() > 8 * 1024 * 1024);
    let mut file = tempfile::tempfile()?;
    file.write_all(&first.pdf)?;
    file.rewind()?;
    // Both handles share a cursor. Reading the original PDF moves it to EOF.
    session.record_published_pdf(file.try_clone()?);
    let mut input = PreviewInput {
        pdf_parse: None,
        compatibility_mode: acdc_parser::CompatibilityMode::default(),
        format: PreviewFormat::Html,
        source_uri: "untitled:formats.adoc".parse()?,
        text: Arc::new("= Formats\n\nPreview text.\n".into()),
        base_dir: None,
        include_loader: IncludeLoader::Disabled,
    };
    let mut store = PreviewStore {
        pdf: Some((
            input.source_uri.clone(),
            ActivePdf {
                session,
                revision: None,
            },
        )),
        ..PreviewStore::default()
    };
    store.render(&input)?;
    input.format = PreviewFormat::SemanticHtml;
    store.render(&input)?;
    let (_, active) = store.pdf.as_mut().ok_or("lost PDF session")?;
    let repeat = active.session.render_generated(markup, &assets, &config)?;
    assert!(repeat.pdf == first.pdf);
    assert_eq!(file.stream_position()?, file.metadata()?.len());
    Ok(())
}

#[cfg(all(test, feature = "preview-pdf"))]
#[test]
fn closing_a_preview_releases_only_the_active_cache_and_preserves_output()
-> Result<(), Box<dyn std::error::Error>> {
    let mut store = PreviewStore::default();
    let mut input = PreviewInput {
        pdf_parse: None,
        compatibility_mode: acdc_parser::CompatibilityMode::default(),
        format: PreviewFormat::Pdf,
        source_uri: "untitled:first.adoc".parse()?,
        text: Arc::new("= First\n\nAlpha\n".into()),
        base_dir: None,
        include_loader: IncludeLoader::Disabled,
    };
    let first = store.render(&input)?.uri;
    let previous = input.source_uri;
    input.source_uri = "untitled:second.adoc".parse()?;
    input.text = Arc::new("= Second\n\nBeta\n".into());
    let second = store.render(&input)?.uri;
    assert_ne!(first, second);
    store.close(&previous);
    assert_eq!(
        store.pdf.as_ref().map(|(uri, _)| uri),
        Some(&input.source_uri)
    );
    store.close(&input.source_uri);
    assert!(store.pdf.is_none());
    for uri in [&first, &second] {
        assert!(uri.to_file_path().is_some_and(|path| path.exists()));
    }
    assert_eq!(store.render(&input)?.uri, second);
    Ok(())
}

fn parser_options(input: &PreviewInput) -> acdc_parser::OptionsBuilder {
    let mut parser_options = acdc_parser::Options::builder()
        .with_safe_mode(SafeMode::Server)
        .with_compatibility_mode(input.compatibility_mode)
        .with_include_loader(input.include_loader.clone());
    if let Some(directory) = &input.base_dir {
        parser_options = parser_options.with_base_dir(directory);
    }
    parser_options
}

fn convert<'a, C: acdc_converters_core::Converter<'a>>(
    input: &PreviewInput,
    converter: &C,
    indexed: Option<&acdc_parser::ParseResult>,
    render: impl FnOnce(DocumentRef<'_>, &mut Diagnostics<'_>) -> Result<Vec<u8>, C::Error>,
) -> Result<(Vec<u8>, Vec<String>), String> {
    let fresh;
    let parsed = if let Some(parsed) = indexed {
        parsed
    } else {
        fresh = acdc_parser::parse(&input.text, converter.parser_options()).map_err(|error| {
            format!(
                "Could not parse preview: {}",
                acdc_parser::error_message(&error)
            )
        })?;
        &fresh
    };
    let mut warnings: Vec<String> = parsed.warnings().iter().map(ToString::to_string).collect();
    let mut converter_warnings = Vec::new();
    let source = converter.warning_source();
    let bytes = render(
        parsed.document(),
        &mut Diagnostics::new(&source, &mut converter_warnings),
    )
    .map_err(|error| {
        format!(
            "Could not render preview: {}",
            acdc_parser::error_message(&error)
        )
    })?;
    warnings.extend(converter_warnings.iter().map(ToString::to_string));
    Ok((bytes, warnings))
}

#[cfg(feature = "preview-pdf")]
fn on_layout_worker<T: Send>(
    pool: &rayon::ThreadPool,
    render: impl FnOnce() -> Result<T, String> + Send,
) -> Result<T, String> {
    // install() can pick a different worker on each request. When that
    // happens, the allocator can keep a large layout's worth of pages on
    // both threads. Keep layout on worker zero. The other worker returns
    // immediately and can help with compression and image processing.
    let job = std::sync::Mutex::new(Some(render));
    pool.broadcast(|worker| {
        if worker.index() != 0 {
            return None;
        }
        let run = job.lock().ok()?.take()?;
        Some(run())
    })
    .into_iter()
    .flatten()
    .next()
    .ok_or("Could not schedule PDF layout")?
}

#[cfg(all(test, feature = "preview-pdf"))]
#[test]
fn consecutive_previews_lay_out_on_the_same_pool_thread() -> Result<(), Box<dyn std::error::Error>>
{
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build()?;
    let mut first = None;
    for _ in 0..8 {
        let worker = on_layout_worker(&pool, || {
            assert_eq!(rayon::current_thread_index(), Some(0));
            assert_eq!(rayon::current_num_threads(), 2);
            Ok(std::thread::current().id())
        })?;
        assert_eq!(worker, *first.get_or_insert(worker));
    }
    Ok(())
}

#[cfg(feature = "preview-pdf")]
fn preview_pool() -> Option<rayon::ThreadPool> {
    // Typst lays out most of a document sequentially. One other thread
    // can compress finished pages without spreading page buffers across
    // all the workers in the global pool. If that pool is already small
    // or a new one cannot be started, keep the default behavior.
    if std::thread::available_parallelism().is_ok_and(|n| n.get() <= 2)
        || std::env::var("RAYON_NUM_THREADS")
            .ok()
            .and_then(|count| count.parse::<usize>().ok())
            .is_some_and(|count| matches!(count, 1 | 2))
    {
        return None;
    }
    rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .thread_name(|index| format!("acdc-preview-pdf-{index}"))
        .build()
        .ok()
}

#[cfg(feature = "preview-pdf")]
fn render_pdf(
    input: &PreviewInput,
    active: &mut ActivePdf,
) -> Result<(Vec<u8>, Vec<String>), String> {
    // Untitled buffers have no directory to confine image reads to.
    let safe_mode = if input.base_dir.is_some() {
        SafeMode::Server
    } else {
        SafeMode::Secure
    };
    let converter = acdc_converters_pdf::Converter::new(
        Options::builder().safe_mode(safe_mode).build(),
        parser_options(input).with_attribute("allow-uri-read", false),
    )
    .map_err(|error| acdc_parser::error_message(&error))?;
    let source_file = input
        .base_dir
        .as_ref()
        .and_then(|_| input.source_uri.to_file_path());
    let indexed = input.pdf_parse.as_ref().and_then(std::sync::Weak::upgrade);
    convert(input, &converter, indexed.as_deref(), |doc, diagnostics| {
        if indexed.is_some() && active.same_revision(input) {
            converter.refresh_preview(
                doc,
                source_file.as_deref(),
                diagnostics,
                &mut active.session,
            )
        } else {
            converter.render_preview(
                doc,
                source_file.as_deref(),
                diagnostics,
                &mut active.session,
            )
        }
    })
}

fn render_html(
    input: &PreviewInput,
    preview_uri: &Uri,
    variant: HtmlVariant,
) -> Result<(Vec<u8>, Vec<String>), String> {
    let parser_options = parser_options(input)
        .with_attribute("stylesheet", "")
        .with_attribute("linkcss", false)
        .with_attribute("docinfo", false)
        .with_attribute("csp", true);
    let converter = Converter::new_with_variant(
        Options::builder()
            .safe_mode(SafeMode::Secure)
            .generator_metadata(GeneratorMetadata::new(
                env!("CARGO_PKG_NAME"),
                env!("CARGO_PKG_VERSION"),
            ))
            .build(),
        parser_options,
        variant,
    )
    .map_err(|error| acdc_parser::error_message(&error))?;
    let (bytes, warnings) = convert(input, &converter, None, |doc, diagnostics| {
        let mut bytes = Vec::new();
        converter.write_to(doc, &mut bytes, None, None, diagnostics)?;
        Ok(bytes)
    })?;
    if input.base_dir.is_none() {
        return Ok((bytes, warnings));
    }
    let html = String::from_utf8(bytes).map_err(|error| error.to_string())?;
    let base = input
        .source_uri
        .as_str()
        .replace('&', "&amp;")
        .replace('"', "&quot;");
    let html = rewrite_str(
        &html,
        RewriteStrSettings::new()
            .append_element_content_handler(element!("head", |element| {
                element.prepend(&format!("<base href=\"{base}\">\n"), ContentType::Html);
                Ok(())
            }))
            // A base URL also affects #fragment links; those must stay in the preview.
            .append_element_content_handler(element!("[href]", |element| {
                if let Some(href) = element.get_attribute("href")
                    && (href.is_empty() || href.starts_with('#'))
                {
                    element.set_attribute("href", &format!("{}{href}", preview_uri.as_str()))?;
                }
                Ok(())
            })),
    )
    .map_err(|error| acdc_parser::error_message(&error))?;
    Ok((html.into_bytes(), warnings))
}

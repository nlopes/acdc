//! Native renderer activation, dispatch, failures, and conversion-local state.

use std::{
    cell::Cell,
    io::{self, Write},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Instant,
};

use acdc_converters_core::{
    Converter as _, Diagnostics, Options,
    docinfo::{DocinfoContext, DocinfoHook, DocinfoPosition},
    pipeline::{ExtensionCatalog, Extensions, Pipeline},
    render::{BlockRenderProcessor, BlockRenderer, Next, RenderContext, RenderError},
};
use acdc_converters_html::{Converter, HtmlVariant};
use acdc_parser::{
    Options as ParserOptions,
    ast::{BlockKind, BlockRef},
    extensions::BlockContext,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Counter {
    calls: Rc<Cell<usize>>,
}

impl BlockRenderProcessor for Counter {
    fn accepts(&self, block: BlockRef<'_>, _: &mut dyn RenderContext) -> Result<bool, RenderError> {
        Ok(matches!(block.kind(), BlockKind::Paragraph(_)))
    }
    fn render(&self, _: BlockRef<'_>, mut next: Next<'_, '_>) -> Result<(), RenderError> {
        let host = next.host();
        self.calls.set(self.calls.get() + 1);
        host.write(format!("<p>native:{}</p>\n", self.calls.get()).as_bytes())?;
        Ok(())
    }
}

fn available(created: &Arc<AtomicUsize>) -> Result<ExtensionCatalog, Box<dyn std::error::Error>> {
    let created = Arc::clone(created);
    let mut catalog = ExtensionCatalog::default();
    catalog.register(
        "counter",
        Extensions::default().with_renderer(BlockRenderer::new("html", move || {
            created.fetch_add(1, Ordering::SeqCst);
            Counter {
                calls: Rc::new(Cell::new(0)),
            }
        })),
    )?;
    Ok(catalog)
}

fn pipeline(
    selection: Option<Extensions>,
) -> Result<Pipeline<Converter<'static>>, acdc_converters_html::Error> {
    let pipeline = Pipeline::new(Converter::new(
        Options::builder().embedded(true).build(),
        ParserOptions::builder(),
    )?);
    Ok(match selection {
        Some(selection) => pipeline.with_extensions(selection),
        None => pipeline,
    })
}

fn render(
    pipeline: &Pipeline<Converter<'_>>,
    source: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let parsed = pipeline.parse(source)?;
    let mut output = Vec::new();
    let mut warnings = Vec::new();
    let warning_source = pipeline.converter().warning_source();
    pipeline.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&warning_source, &mut warnings),
    )?;
    assert!(warnings.is_empty(), "{warnings:?}");
    Ok(String::from_utf8(output)?)
}

#[test]
fn pipeline_writer_uses_the_explicit_render_and_docinfo_selection() -> TestResult {
    let pipeline = Pipeline::new(Converter::new(
        Options::default(),
        ParserOptions::builder(),
    )?);
    let doc = pipeline.parse("Ordinary.")?;
    let selected = Extensions::default()
        .with_renderer(paragraphs())
        .with_docinfo(DocinfoHook::new("html", || {
            |ctx: DocinfoContext<'_>, _: &mut Diagnostics<'_>| {
                Ok((ctx.position == DocinfoPosition::Footer)
                    .then(|| "<!-- supplied footer -->".to_owned()))
            }
        }));
    let mut output = Vec::new();
    pipeline.write_to_with_extensions(
        doc.document(),
        &mut output,
        None,
        None,
        &selected,
        &mut Diagnostics::new(&pipeline.warning_source(), &mut Vec::new()),
    )?;
    let html = String::from_utf8(output)?;
    assert!(html.contains("<p>native:1</p>"));
    assert!(html.contains("<!-- supplied footer -->"));
    let directory = tempfile::tempdir()?;
    let output = directory.path().join("rendered.html");
    let outer = Pipeline::new(pipeline).with_extensions(selected);
    outer.convert_to_file(doc.document(), None, &output)?;
    assert_eq!(std::fs::read_to_string(output)?, html);
    Ok(())
}

#[test]
fn native_renderers_are_explicit_and_fresh_across_nested_and_parallel_conversions() -> TestResult {
    let created = Arc::new(AtomicUsize::new(0));
    let available = available(&created)?;
    assert_eq!(created.load(Ordering::SeqCst), 0);
    let inactive = pipeline(None)?;
    assert!(render(&inactive, "ordinary")?.contains("ordinary"));
    assert_eq!(created.load(Ordering::SeqCst), 0);
    let selected = available
        .select(["counter", "counter"])?
        .ok_or("selection")?;
    assert!(selected.parser_registry().is_none());
    let active = pipeline(Some(selected))?;
    assert_eq!(created.load(Ordering::SeqCst), 0);
    let source = "one\n\n====\ntwo\n====\n\n[cols=a]\n|===\n|three\n|===";
    let first = render(&active, source)?;
    assert!(first.contains("native:1"));
    assert!(first.contains("native:2"));
    assert!(first.contains("native:3"));
    assert!(!first.contains("native:4"));
    assert_eq!(first, render(&active, source)?);
    assert_eq!(created.load(Ordering::SeqCst), 2);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..3)
            .map(|_| {
                let available = &available;
                scope.spawn(move || -> Result<(), String> {
                    let pipeline = pipeline(
                        available
                            .select(["counter"])
                            .map_err(|error| error.to_string())?,
                    )
                    .map_err(|error| error.to_string())?;
                    let output =
                        render(&pipeline, "parallel").map_err(|error| error.to_string())?;
                    assert!(output.contains("native:1"));
                    Ok(())
                })
            })
            .collect();
        for handle in handles {
            handle.join().map_err(|_| "thread failure")??;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })?;
    assert_eq!(created.load(Ordering::SeqCst), 5);
    Ok(())
}

struct Fail(Arc<AtomicUsize>);
impl BlockRenderProcessor for Fail {
    fn accepts(&self, _: BlockRef<'_>, _: &mut dyn RenderContext) -> Result<bool, RenderError> {
        Ok(true)
    }
    fn render(&self, _: BlockRef<'_>, _: Next<'_, '_>) -> Result<(), RenderError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(std::io::Error::other("native failure").into())
    }
}

#[test]
fn native_renderer_errors_stop_once_and_other_backend_factories_stay_inactive() -> TestResult {
    let created = Arc::new(AtomicUsize::new(0));
    let other = Arc::clone(&created);
    let registrations =
        Extensions::default().with_renderer(BlockRenderer::new("markdown", move || {
            other.fetch_add(1, Ordering::SeqCst);
            Counter {
                calls: Rc::new(Cell::new(0)),
            }
        }));
    assert!(render(&pipeline(Some(registrations))?, "ordinary")?.contains("ordinary"));
    assert_eq!(created.load(Ordering::SeqCst), 0);
    let calls = Arc::new(AtomicUsize::new(0));
    let factory_calls = Arc::clone(&calls);
    let registrations = Extensions::default()
        .with_renderer(BlockRenderer::new("html", move || {
            Fail(Arc::clone(&factory_calls))
        }));
    let pipeline = pipeline(Some(registrations))?;
    let error = render(&pipeline, "one\n\ntwo")
        .err()
        .ok_or("expected failure")?;
    assert!(matches!(
        error.downcast_ref::<acdc_converters_html::Error>(),
        Some(acdc_converters_html::Error::Extension(_))
    ));
    assert!(error.to_string().contains("native failure"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

struct Decision {
    label: &'static str,
    handled: bool,
    trace: Arc<Mutex<Vec<&'static str>>>,
}

impl BlockRenderProcessor for Decision {
    fn accepts(&self, block: BlockRef<'_>, _: &mut dyn RenderContext) -> Result<bool, RenderError> {
        if !matches!(block.kind(), BlockKind::Paragraph(_)) {
            return Ok(false);
        }
        self.trace
            .lock()
            .map_err(|_| "trace lock poisoned")?
            .push(self.label);
        Ok(self.handled)
    }
    fn render(&self, _: BlockRef<'_>, mut next: Next<'_, '_>) -> Result<(), RenderError> {
        next.host().write(self.label.as_bytes())
    }
}

#[test]
fn native_renderer_dispatch_follows_selection_order_and_stops_when_handled() -> TestResult {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let mut available = ExtensionCatalog::default();
    for (label, handled) in [("decline", false), ("second", true), ("third", true)] {
        let trace = Arc::clone(&trace);
        available.register(
            label,
            Extensions::default().with_renderer(BlockRenderer::new("html", move || Decision {
                label,
                handled,
                trace: Arc::clone(&trace),
            })),
        )?;
    }
    let active = pipeline(available.select(["decline", "second", "third"])?)?;
    assert_eq!(render(&active, "source")?, "second");
    assert_eq!(
        *trace.lock().map_err(|_| "trace lock poisoned")?,
        ["decline", "second"]
    );
    trace.lock().map_err(|_| "trace lock poisoned")?.clear();
    let active = pipeline(available.select(["third", "second", "decline"])?)?;
    assert_eq!(render(&active, "source")?, "third");
    assert_eq!(*trace.lock().map_err(|_| "trace lock poisoned")?, ["third"]);
    Ok(())
}

#[test]
fn decorators_wrap_the_next_handler_and_declines_only_emit_diagnostics() -> TestResult {
    struct Decorator(&'static str);
    impl BlockRenderProcessor for Decorator {
        fn accepts(
            &self,
            _: BlockRef<'_>,
            context: &mut dyn RenderContext,
        ) -> Result<bool, RenderError> {
            if self.0 == "decline" {
                context.diagnostics().warn("declined");
                return Ok(false);
            }
            Ok(true)
        }
        fn render(&self, _: BlockRef<'_>, mut next: Next<'_, '_>) -> Result<(), RenderError> {
            next.host().write(format!("<{}>", self.0).as_bytes())?;
            next.render()?.write(format!("</{}>", self.0).as_bytes())
        }
    }
    let mut extensions = Extensions::default();
    for tag in ["outer", "decline", "inner"] {
        extensions = extensions.with_renderer(BlockRenderer::new("html", move || Decorator(tag)));
    }
    let pipeline = pipeline(Some(extensions))?.with_timings(true);
    let parsed = pipeline.parse("ordinary")?;
    let start = Instant::now();
    let mut warnings = Vec::new();
    let mut output = Vec::new();
    pipeline.write_to(
        parsed.document(),
        &mut output,
        None,
        None,
        &mut Diagnostics::new(&pipeline.converter().warning_source(), &mut warnings),
    )?;
    let html = String::from_utf8(output)?;
    let elapsed = start.elapsed();
    let timings = pipeline.timings().ok_or("missing timings")?;
    let [package] = timings.extensions() else {
        return Err("missing decorators".into());
    };
    let [render, selection] = package.callbacks() else {
        return Err("missing callbacks".into());
    };
    assert_eq!(render.callback, "render");
    assert_eq!(render.calls, 2);
    assert_eq!(selection.callback, "renderer selection");
    assert_eq!(selection.calls, 3);
    assert!(package.total() <= elapsed);
    assert!(html.starts_with("<outer><inner>"), "{html}");
    assert!(html.ends_with("</inner></outer>"), "{html}");
    assert_eq!(html.matches("<p>ordinary</p>").count(), 1);
    assert_eq!(warnings.len(), 1);
    Ok(())
}

struct SemanticOnly;

impl BlockRenderProcessor for SemanticOnly {
    fn accepts(
        &self,
        block: BlockRef<'_>,
        context: &mut dyn RenderContext,
    ) -> Result<bool, RenderError> {
        Ok(matches!(block.kind(), BlockKind::Paragraph(_)) && context.variant() == "semantic")
    }
    fn render(&self, _: BlockRef<'_>, mut next: Next<'_, '_>) -> Result<(), RenderError> {
        next.host().write(b"<p>semantic-markup</p>\n")
    }
}

#[test]
fn family_hooks_see_the_variant_and_converter_names_other_hooks_use() -> TestResult {
    let (names, recorded) = mpsc::channel();
    let docinfo = DocinfoHook::new("html", move || {
        let names = names.clone();
        move |ctx: DocinfoContext<'_>, _: &mut Diagnostics<'_>| {
            if ctx.position == DocinfoPosition::Footer {
                names.send(ctx.backend.to_owned())?;
            }
            Ok(None)
        }
    });
    let selection = Extensions::default()
        .with_renderer(BlockRenderer::new("html", || SemanticOnly))
        .with_docinfo(docinfo);
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let converter = Converter::new_with_variant(
            Options::builder().embedded(false).build(),
            ParserOptions::builder(),
            variant,
        )?;
        let name = converter.name();
        let p = Pipeline::new(converter).with_extensions(selection.clone());
        let html = render(&p, "= Title\n\nParagraph.")?;
        assert_eq!(
            html.contains("semantic-markup"),
            variant == HtmlVariant::Semantic,
            "{variant}: {html}"
        );
        assert_eq!(recorded.try_iter().collect::<Vec<_>>(), [name]);
    }
    Ok(())
}

/// Wraps every offered block in a tag named after its context, numbering
/// re-entrant calls on the same processor.
struct Wrap {
    tag: &'static str,
    depth: Cell<usize>,
}

impl Wrap {
    fn new(tag: &'static str) -> Self {
        Self {
            tag,
            depth: Cell::new(0),
        }
    }
}

impl BlockRenderProcessor for Wrap {
    fn accepts(&self, _: BlockRef<'_>, _: &mut dyn RenderContext) -> Result<bool, RenderError> {
        Ok(true)
    }
    fn render(&self, _: BlockRef<'_>, mut next: Next<'_, '_>) -> Result<(), RenderError> {
        let depth = self.depth.get() + 1;
        self.depth.set(depth);
        next.host()
            .write(format!("<{} depth=\"{depth}\">\n", self.tag).as_bytes())?;
        let host = next.render()?;
        self.depth.set(depth - 1);
        host.write(format!("</{}>\n", self.tag).as_bytes())
    }
}

/// Replaces an offered container's markup and keeps its children.
struct Replace(&'static str);

impl BlockRenderProcessor for Replace {
    fn accepts(&self, _: BlockRef<'_>, _: &mut dyn RenderContext) -> Result<bool, RenderError> {
        Ok(true)
    }
    fn render(&self, block: BlockRef<'_>, mut next: Next<'_, '_>) -> Result<(), RenderError> {
        let host = next.host();
        host.open_block(block, self.0, "themed")?;
        host.title(block, "<header>", "</header>\n")?;
        host.render_children()?;
        host.write(format!("</{}>\n", self.0).as_bytes())
    }
}

fn with(renderers: impl IntoIterator<Item = BlockRenderer>) -> Extensions {
    renderers
        .into_iter()
        .fold(Extensions::default(), Extensions::with_renderer)
}

fn paragraphs() -> BlockRenderer {
    BlockRenderer::new("html", || Counter {
        calls: Rc::new(Cell::new(0)),
    })
}

/// Records the blocks it's offered and declines them all.
struct Record(Arc<Mutex<Vec<(&'static str, BlockContext)>>>);

impl BlockRenderProcessor for Record {
    fn accepts(&self, block: BlockRef<'_>, _: &mut dyn RenderContext) -> Result<bool, RenderError> {
        let kind = if matches!(block.kind(), BlockKind::Paragraph(_)) {
            "paragraph"
        } else if matches!(block.kind(), BlockKind::DelimitedListing(_)) {
            "listing"
        } else if matches!(block.kind(), BlockKind::DelimitedLiteral(_)) {
            "literal"
        } else {
            "other"
        };
        self.0
            .lock()
            .map_err(|_| "record lock poisoned")?
            .push((kind, BlockContext::of(block)));
        Ok(false)
    }
    fn render(&self, _: BlockRef<'_>, _: Next<'_, '_>) -> Result<(), RenderError> {
        Err("a declining renderer rendered".into())
    }
}

fn recorded(
    renderer: impl FnOnce(BlockRenderer) -> BlockRenderer,
    source: &str,
) -> Result<Vec<(&'static str, BlockContext)>, Box<dyn std::error::Error>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let factory_seen = Arc::clone(&seen);
    let registration = renderer(BlockRenderer::new("html", move || {
        Record(Arc::clone(&factory_seen))
    }));
    let html = render(&pipeline(Some(with([registration])))?, source)?;
    assert_eq!(html, render(&pipeline(None)?, source)?);
    let seen = seen.lock().map_err(|_| "record lock poisoned")?.clone();
    Ok(seen)
}

/// One block of each kind the default selection and its styles touch.
const KINDS: &str = "\
Plain.

[quote]
Quoted.

[source]
source paragraph

[sidebar]
Aside.

----
listing
----

[literal]
----
literal listing
----

....
literal
....

[source]
....
source literal
....

[source]
--
source open
--

====
Example.
====

NOTE: Simple.

[NOTE]
====
First.

Second.
====

// comment

:attribute: value

* Item
+
Attached.

[cols=1a]
|===
|Cell.
|===";

#[test]
fn renderers_without_a_declaration_see_paragraphs_listings_and_literals_by_kind() -> TestResult {
    use BlockContext::{Listing, Literal, Paragraph, Quote, Sidebar};
    assert_eq!(
        recorded(|renderer| renderer, KINDS)?,
        [
            ("paragraph", Paragraph),
            ("paragraph", Quote),
            ("paragraph", Listing),
            ("paragraph", Sidebar),
            ("listing", Listing),
            ("literal", Literal),
            ("literal", Literal),
            ("listing", Listing),
            ("listing", Listing),
            ("paragraph", Paragraph),
            ("paragraph", Paragraph),
            ("paragraph", Paragraph),
            ("paragraph", Paragraph),
            ("paragraph", Paragraph),
        ]
    );
    Ok(())
}

#[test]
fn undeclared_blocks_never_reach_accepts() -> TestResult {
    use BlockContext::{Admonition, Comment, DocumentAttribute, Listing, Open};
    let declared = recorded(
        |renderer| {
            renderer
                .with_contexts([Admonition, Comment])
                .with_contexts([DocumentAttribute, Listing, Admonition])
        },
        KINDS,
    )?;
    assert_eq!(
        declared,
        [
            ("paragraph", Listing),
            ("listing", Listing),
            ("listing", Listing),
            ("listing", Listing),
            ("other", Admonition),
            ("other", Admonition),
        ]
    );
    assert_eq!(recorded(|renderer| renderer.with_contexts([]), KINDS)?, []);
    assert_eq!(
        recorded(|renderer| renderer.with_contexts([Open]), "Plain.")?,
        [],
        "an open block declaration must not see paragraphs"
    );
    Ok(())
}

#[test]
fn admonition_wrappers_and_replacements_keep_children_on_the_chain() -> TestResult {
    let source = "[NOTE]\n====\nFirst.\n\nSecond.\n====";
    let wrapped = render(
        &pipeline(Some(with([
            BlockRenderer::new("html", || Wrap::new("wrapped-admonition"))
                .with_contexts([BlockContext::Admonition]),
            paragraphs(),
        ])))?,
        source,
    )?;
    assert!(
        wrapped
            .starts_with("<wrapped-admonition depth=\"1\">\n<div class=\"admonitionblock note\">"),
        "{wrapped}"
    );
    assert!(
        wrapped.ends_with("</div>\n</wrapped-admonition>\n"),
        "{wrapped}"
    );
    assert!(
        wrapped.contains("native:1") && wrapped.contains("native:2"),
        "{wrapped}"
    );

    let replaced = render(
        &pipeline(Some(with([
            BlockRenderer::new("html", || Replace("aside"))
                .with_contexts([BlockContext::Admonition]),
            paragraphs(),
        ])))?,
        &format!(".Heads up\n[#tip]\n{source}"),
    )?;
    assert_eq!(
        replaced,
        "<aside class=\"themed\" id=\"tip\">\n<header>Heads up</header>\n<p>native:1</p>\n<p>native:2</p>\n</aside>\n"
    );
    Ok(())
}

#[test]
fn example_wrappers_reach_list_items_and_asciidoc_table_cells() -> TestResult {
    let example = || {
        BlockRenderer::new("html", || Wrap::new("wrapped-example"))
            .with_contexts([BlockContext::Example])
    };
    let listed = render(
        &pipeline(Some(with([example()])))?,
        "* Item\n+\n====\nInside.\n====",
    )?;
    let order = [
        "<li>",
        "<wrapped-example depth=\"1\">",
        "exampleblock",
        "Inside.",
        "</wrapped-example>",
        "</li>",
    ]
    .map(|marker| listed.find(marker));
    assert!(order.iter().all(Option::is_some), "{listed}");
    assert!(order.is_sorted(), "{listed}");

    let table = BlockRenderer::new("html", || Wrap::new("wrapped-table"))
        .with_contexts([BlockContext::Table]);
    let celled = render(
        &pipeline(Some(with([table, example(), paragraphs()])))?,
        "[cols=1a]\n|===\n|\n====\nIn cell.\n====\n|===",
    )?;
    let order = [
        "<wrapped-table depth=\"1\">",
        "<table",
        "<wrapped-example depth=\"1\">",
        "exampleblock",
        "native:1",
        "</wrapped-example>",
        "</table>",
        "</wrapped-table>",
    ]
    .map(|marker| celled.find(marker));
    assert!(order.iter().all(Option::is_some), "{celled}");
    assert!(order.is_sorted(), "{celled}");
    Ok(())
}

#[test]
fn section_wrappers_reenter_and_replacements_keep_section_state() -> TestResult {
    let section = BlockRenderer::new("html", || Wrap::new("wrapped-section"))
        .with_contexts([BlockContext::Section]);
    let wrapped = render(
        &pipeline(Some(with([section])))?,
        "== One\n\n=== Two\n\nText.",
    )?;
    let order = [
        "<wrapped-section depth=\"1\">",
        "<div class=\"sect1\">",
        "<wrapped-section depth=\"2\">",
        "<div class=\"sect2\">",
        "Text.",
        "</wrapped-section>\n</div>\n</div>\n</wrapped-section>",
    ]
    .map(|marker| wrapped.find(marker));
    assert!(order.iter().all(Option::is_some), "{wrapped}");
    assert!(order.is_sorted(), "{wrapped}");

    let source = "[bibliography]\n== References\n\n* [[[book]]] A book.";
    let builtin = render(&pipeline(None)?, source)?;
    assert!(
        builtin.contains("<div class=\"ulist bibliography\">"),
        "{builtin}"
    );
    let replaced = render(
        &pipeline(Some(with([BlockRenderer::new("html", || {
            Replace("section")
        })
        .with_contexts([BlockContext::Section])])))?,
        source,
    )?;
    assert!(
        replaced.starts_with("<section class=\"themed\" id=\"_references\">\n<header>References</header>\n<div class=\"ulist bibliography\">"),
        "{replaced}"
    );
    assert!(replaced.ends_with("</section>\n"), "{replaced}");
    Ok(())
}

#[test]
fn replaced_section_titles_and_bodies_index_terms_under_their_section() -> TestResult {
    let source =
        "= Doc\n:acdc-index:\n\n== Alpha ((Term))\n\nBody (((Other))).\n\n[index]\n== Index";
    let catalog = |html: &str| -> Result<String, Box<dyn std::error::Error>> {
        let start = html
            .find("<dl class=\"indexterms\">")
            .ok_or("missing catalog")?;
        let end = html.rfind("</dl>").ok_or("unterminated catalog")?;
        Ok(html[start..end].to_owned())
    };
    let builtin = catalog(&render(&pipeline(None)?, source)?)?;
    assert_eq!(builtin.matches(">Alpha Term</a>").count(), 2, "{builtin}");
    let replaced = render(
        &pipeline(Some(with([BlockRenderer::new("html", || {
            Replace("section")
        })
        .with_contexts([BlockContext::Section])])))?,
        source,
    )?;
    assert!(
        replaced.contains("<header>Alpha <a id=\"_indexterm_0\"></a>Term</header>"),
        "{replaced}"
    );
    assert_eq!(catalog(&replaced)?, builtin);
    Ok(())
}

#[test]
fn replacing_a_block_without_children_reports_how_to_delegate() -> TestResult {
    for (context, source, expected) in [
        (
            BlockContext::UnorderedList,
            "* Item",
            "UnorderedList blocks have no child blocks",
        ),
        (
            BlockContext::Quote,
            "[quote]\nSaid.",
            "paragraphs, whatever their style, have no child blocks",
        ),
    ] {
        let pipeline = pipeline(Some(with([
            BlockRenderer::new("html", || Replace("div")).with_contexts([context])
        ])))?;
        let error = render(&pipeline, source).err().ok_or("expected an error")?;
        assert!(error.to_string().contains(expected), "{error}");
    }
    Ok(())
}

struct Omit;
impl BlockRenderProcessor for Omit {
    fn accepts(&self, block: BlockRef<'_>, _: &mut dyn RenderContext) -> Result<bool, RenderError> {
        let kind = block.kind();
        Ok(
            matches!(kind, BlockKind::Section(section) if section.metadata().roles().contains("omit"))
                || matches!(kind, BlockKind::Paragraph(paragraph) if paragraph.metadata().roles().contains("omit")),
        )
    }
    fn render(&self, _: BlockRef<'_>, _: Next<'_, '_>) -> Result<(), RenderError> {
        Ok(())
    }
}

#[test]
fn replaced_section_replays_body_attributes_and_skips_cell_scope() -> TestResult {
    struct ObserveAfterDelegation;
    impl BlockRenderProcessor for ObserveAfterDelegation {
        fn accepts(&self, _: BlockRef<'_>, _: &mut dyn RenderContext) -> Result<bool, RenderError> {
            Ok(true)
        }
        fn render(&self, _: BlockRef<'_>, next: Next<'_, '_>) -> Result<(), RenderError> {
            let host = next.render()?;
            if host.document_attributes().contains_key("nofooter") {
                host.write(b"<!-- nofooter after delegation -->")?;
            }
            Ok(())
        }
    }
    let source = "= Doc\n\n[.omit]\n== Replaced\n\nFirst.\n\n:nofooter!:\n\n=== Nested\n\n:nofooter:\n\n[cols=a]\n|===\n|Cell.\n\n:nofooter!:\n|===";
    let extensions = Extensions::default()
        .with_renderer(
            BlockRenderer::new("html", || ObserveAfterDelegation)
                .with_contexts([BlockContext::Section]),
        )
        .with_renderer(BlockRenderer::new("html", || Omit).with_contexts([BlockContext::Section]))
        .with_docinfo(DocinfoHook::new("html", || {
            |ctx: DocinfoContext<'_>, _: &mut Diagnostics<'_>| {
                Ok((ctx.position == DocinfoPosition::Footer).then(|| {
                    format!(
                        "<!-- nofooter={} -->",
                        ctx.attributes.contains_key("nofooter")
                    )
                }))
            }
        }));
    let pipeline = Pipeline::new(Converter::new(
        Options::default(),
        ParserOptions::builder(),
    )?)
    .with_extensions(extensions);
    let html = render(&pipeline, source)?;
    assert!(!html.contains("id=\"footer\""));
    assert!(html.contains("<!-- nofooter=true -->"));
    assert!(html.contains("<!-- nofooter after delegation -->"));
    assert!(!html.contains("First."));
    Ok(())
}

#[test]
fn replaced_footnotes_keep_only_definitions_with_rendered_links() -> TestResult {
    let source = "[.omit]\nRemoved footnote:[omitted-outer] footnote:shared[retained-note]\n\nVisible footnote:shared[]\n\n[cols=a]\n|===\n|Cell footnote:[visible-cell]\n\n[.omit]\nHidden footnote:[omitted-cell]\n|===";
    for variant in [HtmlVariant::Standard, HtmlVariant::Semantic] {
        let converter = Converter::new_with_variant(
            Options::builder().embedded(true).build(),
            ParserOptions::builder(),
            variant,
        )?;
        let p =
            Pipeline::new(converter).with_extensions(with([BlockRenderer::new("html", || Omit)]));
        let html = render(&p, source)?;
        for hidden in ["omitted-outer", "omitted-cell"] {
            assert!(!html.contains(hidden), "{html}");
        }
        for visible in ["retained-note", "visible-cell"] {
            assert_eq!(html.matches(visible).count(), 1, "{html}");
        }
        for number in [2, 3] {
            assert_eq!(
                html.matches(&format!("id=\"_footnoteref_{number}\""))
                    .count(),
                1,
                "{html}"
            );
            assert!(
                html.contains(&format!("href=\"#_footnoteref_{number}\"")),
                "{html}"
            );
        }
    }
    Ok(())
}

#[test]
fn declined_renderer_preserves_builtin_writer_error() -> TestResult {
    struct BrokenWriter;
    impl Write for BrokenWriter {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let seen = Arc::new(Mutex::new(Vec::new()));
    let records = Arc::clone(&seen);
    let p = pipeline(Some(with([BlockRenderer::new("html", move || {
        Record(Arc::clone(&records))
    })])))?;
    let doc = p.parse("Ordinary.")?;
    let error = p
        .write_to(
            doc.document(),
            BrokenWriter,
            None,
            None,
            &mut Diagnostics::new(&p.warning_source(), &mut Vec::new()),
        )
        .err()
        .ok_or("expected a broken pipe")?;
    assert_eq!(
        *seen.lock().map_err(|_| "trace lock poisoned")?,
        [("paragraph", BlockContext::Paragraph)]
    );
    assert!(
        matches!(error, acdc_converters_html::Error::Io(e) if e.kind() == io::ErrorKind::BrokenPipe)
    );
    Ok(())
}

//! Automatic cross-reference display-text resolution.

use std::{borrow::Cow, cell::Cell, fmt, rc::Rc, sync::Arc};

use acdc_parser::{
    DocumentAttributeValue, XrefCaptionLabel, XrefSignifier, XrefStyle,
    ast::{
        CaptionRef, ContentRef, CrossReferenceRef, InlineKind, InlineRef, PlainRef, RawRef,
        ReferenceTargetRef, ReferencesRef, TextPartRef,
    },
};

use crate::{
    Options, OptionsBuilder, TraversalContext, document_attribute_text,
    substitutions::TextBoundaries,
};

/// A site's destination and automatic link text for one cross-reference.
///
/// Supply either field or both. Omitted values keep the backend's defaults.
/// Author-written link text always wins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReferenceResolution {
    /// Published URL, including any fragment. The converter handles escaping.
    pub url: Option<String>,
    /// Literal text. Markup and character references are displayed as written.
    pub text: Option<String>,
}

type Lookup = dyn Fn(CrossReferenceRef<'_>) -> Option<ReferenceResolution> + Send + Sync;

#[derive(Clone)]
pub(super) struct ReferenceResolver(Arc<Lookup>);

impl fmt::Debug for ReferenceResolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReferenceResolver")
    }
}

impl OptionsBuilder {
    /// Look up interdocument references and missing local IDs during conversion.
    ///
    /// The callback sees the parsed target and the occurrence's source location.
    /// Use `xref.location().start().include_chain()` to distinguish occurrences
    /// in included files. Return `None` for normal backend behavior. The lookup
    /// can run more than once for the same occurrence, for example in a TOC.
    /// It does not modify the document or any parser diagnostics.
    ///
    /// ```
    /// use acdc_converters_core::{Options, xref::ReferenceResolution};
    ///
    /// let options = Options::builder().reference_resolver(|xref| {
    ///     match xref.target() {
    ///         "guide/install.adoc#prereqs" => Some(ReferenceResolution {
    ///             url: None,
    ///             text: Some("Prerequisites".into()),
    ///         }),
    ///         "knuth84" => Some(ReferenceResolution {
    ///             url: Some("/bibliography/#knuth84".into()),
    ///             text: Some("Knuth (1984)".into()),
    ///         }),
    ///         _ => None,
    ///     }
    /// }).build();
    /// ```
    ///
    /// # Resolve a shared link by guide
    ///
    /// Suppose `main.adoc` includes `linux.adoc` and `windows.adoc`. Both
    /// guides include `shared.adoc`, which contains `xref:install.adoc#steps[]`.
    /// The first file in the include chain identifies the guide. The last
    /// file is `shared.adoc` in both cases. Returning `None` keeps the usual
    /// path and label for other targets and for links in `main.adoc`.
    ///
    /// ```
    /// use acdc_converters_core::{Options, xref::ReferenceResolution};
    ///
    /// let options = Options::builder().reference_resolver(|xref| {
    ///     if xref.target() != "install.adoc#steps" {
    ///         return None;
    ///     }
    ///     let guide = xref.location().start().include_chain()?.next()?;
    ///     let (url, text) = match guide {
    ///         "linux.adoc" => ("/linux/install/#steps", "Install on Linux"),
    ///         "windows.adoc" => ("/windows/install/#steps", "Install on Windows"),
    ///         _ => return None,
    ///     };
    ///     Some(ReferenceResolution {
    ///         url: Some(url.into()),
    ///         text: Some(text.into()),
    ///     })
    /// }).build();
    /// # use std::fs::write;
    /// # use acdc_converters_core::xref::XrefGuard;
    /// # use acdc_parser::{Options as ParserOptions, SafeMode, ast::InlineKind, parse_file};
    /// # let dir = tempfile::tempdir()?;
    /// # let main = dir.path().join("main.adoc");
    /// # write(&main, "include::linux.adoc[]\n\ninclude::windows.adoc[]\n\nxref:install.adoc#steps[]\n")?;
    /// # for guide in ["linux.adoc", "windows.adoc"] {
    /// #     write(dir.path().join(guide), "include::shared.adoc[]\n")?;
    /// # }
    /// # write(dir.path().join("shared.adoc"), "xref:install.adoc#steps[] and xref:other.adoc[]\n")?;
    /// # let parser = ParserOptions::builder()
    /// #     .with_base_dir(dir.path())
    /// #     .with_safe_mode(SafeMode::Safe)
    /// #     .build()?;
    /// # let parsed = parse_file(&main, &parser)?;
    /// # let doc = parsed.document();
    /// # let guard = XrefGuard::default();
    /// # let mut links = Vec::new();
    /// # for node in doc.content_occurrences().flat_map(|field| field.content().inlines()) {
    /// #     if let InlineKind::CrossReference(xref) = node.kind() {
    /// #         links.push(options.resolve_site_reference(xref, Some(doc.references()), &guard));
    /// #     }
    /// # }
    /// # let link = |url: &str, text: &str| Some(ReferenceResolution {
    /// #     url: Some(url.into()),
    /// #     text: Some(text.into()),
    /// # });
    /// # assert_eq!(links, [
    /// #     link("/linux/install/#steps", "Install on Linux"), None,
    /// #     link("/windows/install/#steps", "Install on Windows"), None,
    /// #     None, // The same target in main.adoc.
    /// # ]);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn reference_resolver(
        mut self,
        lookup: impl Fn(CrossReferenceRef<'_>) -> Option<ReferenceResolution> + Send + Sync + 'static,
    ) -> Self {
        self.reference_resolver = Some(ReferenceResolver(Arc::new(lookup)));
        self
    }
}

impl Options {
    /// Consult the site only after checking the complete local catalog.
    /// Nested references and references to the document itself stay local.
    /// Discard any replacement label when the source provides its own.
    #[must_use]
    pub fn resolve_site_reference(
        &self,
        xref: CrossReferenceRef<'_>,
        references: Option<ReferencesRef<'_>>,
        guard: &XrefGuard,
    ) -> Option<ReferenceResolution> {
        let resolver = self.reference_resolver.as_ref()?;
        if guard.is_resolving()
            || (xref.target_is_local()
                && (xref.target().is_empty()
                    || references.is_some_and(|refs| refs.contains(xref.target()))))
        {
            return None;
        }
        let mut result = (resolver.0)(xref)?;
        if !xref.text().is_empty() {
            result.text = None;
        }
        if result.url.is_none() && result.text.is_none() {
            return None;
        }
        Some(result)
    }
}

impl ReferenceResolution {
    /// Fill missing fields using the backend's normal interdocument paths.
    /// A missing local ID has no published URL unless the site gives it one.
    /// A missing text field after this step means to render the authored label.
    #[must_use]
    pub fn with_defaults(
        mut self,
        xref: CrossReferenceRef<'_>,
        links: InterdocumentLinks<'_>,
    ) -> Self {
        if self.url.is_none() || (self.text.is_none() && xref.text().is_empty()) {
            if let Some((url, text)) = links.resolve(xref) {
                self.url.get_or_insert(url);
                if xref.text().is_empty() {
                    self.text.get_or_insert(text);
                }
            } else if xref.text().is_empty() {
                self.text
                    .get_or_insert_with(|| format!("[{}]", xref.target()));
            }
        }
        self
    }
}

/// Display content for an automatic cross-reference.
#[derive(Debug)]
pub enum XrefDisplay<'r, Content> {
    /// The target's title, to render through the converter's inline pipeline.
    /// Backends that give a title a house style (manpage upper-cases a level-1
    /// section) apply it to this arm only.
    ///
    /// The scope marks the resolution as in progress: hold it while rendering
    /// the nodes so that a cross-reference inside them falls back to `[id]`.
    Title(Content, XrefScope<'r>),
    /// The target's reference label, rendered through the converter's inline
    /// pipeline as written. Carries the same scope as [`XrefDisplay::Title`].
    Label(Content, XrefScope<'r>),
    /// A caption label and number or custom prefix, without the target title.
    ShortCaption(String),
    /// A parsed custom prefix, with its final unformatted period and space omitted.
    /// Render it through [`CaptionPrefix`] while holding the scope.
    ShortCustomCaption(Content, XrefScope<'r>),
    /// A parsed custom prefix followed by the target title in quotation marks.
    /// Render the prefix through [`CaptionPrefix`] while holding the scope.
    FullCustomCaption(Content, Content, XrefScope<'r>),
    /// A caption prefix and the target title in quotation marks. A numbered
    /// section other than a chapter or appendix takes this form too, as in
    /// `Section 1.1, "Title"`.
    FullCaption(String, Content, XrefScope<'r>),
    /// A chapter or appendix title in emphasis, optionally preceded by its
    /// signifier and number, as in `Chapter 2, _Title_` for a full reference.
    Emphasized(Option<String>, Content, XrefScope<'r>),
    /// An inter-document target as written, such as `other.adoc#section`.
    External(String),
    /// The literal `[id]` fallback for a target that is in the catalog but has
    /// no reference text. A link to the target still resolves.
    Fallback(String),
    /// The literal `[id]` fallback for a target that is absent from the
    /// catalog. No anchor exists for it, so a backend whose links must resolve
    /// to a real anchor (a Typst label) renders the text alone.
    Unresolved(String),
    /// The literal `[id]` fallback for a cross-reference inside another
    /// cross-reference's text. Links do not nest, so no backend links this.
    Nested(String),
}

/// Guards cross-reference resolution against unbounded recursion.
///
/// A target's reference text can hold a cross-reference of its own — a block
/// title such as `.See <<a>> again`, or two titles that reference each other.
/// Resolving those through the same path would recurse until the stack
/// overflows, so while one resolution is in progress every nested
/// cross-reference resolves to [`XrefDisplay::Nested`]. Asciidoctor guards the
/// same case and renders the inner reference as `[refid]`.
///
/// Clones share one flag: converters clone their converter freely — per inline
/// node, and for the sub-visitors that render into a buffer — and a nested
/// render must see the resolution its parent started.
#[derive(Clone, Debug, Default)]
pub struct XrefGuard(Rc<Cell<bool>>);

impl XrefGuard {
    /// Whether a resolution is in progress.
    #[must_use]
    pub fn is_resolving(&self) -> bool {
        self.0.get()
    }

    /// Open a resolution, which the returned scope closes when it drops.
    fn enter(&self) -> XrefScope<'_> {
        self.0.set(true);
        XrefScope(self)
    }
}

/// Marks a cross-reference resolution as in progress for as long as it lives.
///
/// Hold this scope while rendering the returned content to prevent nested
/// resolution. Dropping it enables automatic resolution again.
#[derive(Debug)]
pub struct XrefScope<'g>(&'g XrefGuard);

impl Drop for XrefScope<'_> {
    fn drop(&mut self) {
        self.0.0.set(false);
    }
}

/// The default reference label or title stored in the target catalog.
/// [`resolve_reference`] also selects a document label captured at the occurrence.
#[must_use]
pub fn reference_text(reference: ReferenceTargetRef<'_>) -> Option<ContentRef<'_>> {
    reference.xreflabel().or_else(|| reference.title())
}

/// Resolve an empty cross-reference's display content.
///
/// Accepts typed handles and references to cross-reference owners. The result
/// borrows the catalog or the occurrence's retained document label. Keep both
/// alive while rendering the result; the guard has an independent lifetime.
///
/// Explicit reference labels take precedence over caption styles and target
/// titles. Numbered sections honor the style with their word and number, as
/// in `Section 1.1`; an unnumbered one is referenced by its title under every
/// style. Selecting a style emphasizes chapter and appendix titles even without
/// a number. Empty custom captions fall back to the title. Other custom captions
/// omit one final unformatted period and space in short and full references.
/// Formatted prefixes retain their prepared inline content. Captioned targets
/// honor the style; table, example, and listing references can override the
/// target label with the label recorded at the reference position. Unknown
/// local and untitled targets fall back to `[id]`,
/// matching Asciidoctor, and so does a reference that `guard` reports as nested
/// inside another one's text. Inter-document targets are returned separately
/// for backend-specific links, even if the local catalog contains the same ID.
#[must_use]
pub fn resolve_reference<'doc, 'guard>(
    reference: Option<ReferenceTargetRef<'doc>>,
    xref: impl Into<CrossReferenceRef<'doc>>,
    guard: &'guard XrefGuard,
) -> XrefDisplay<'guard, ContentRef<'doc>> {
    let xref = xref.into();
    resolve_content(
        reference,
        reference.and_then(ReferenceTargetRef::title),
        occurrence_label(reference, xref),
        xref,
        guard,
    )
}

/// Resolve reference text as local content, regardless of the occurrence's locality.
///
/// Manpages use matching local labels even for interdocument syntax. This keeps
/// their display policy separate from the parser's retained target classification.
/// Empty reference labels use the target title or the ID fallback.
/// Select the catalog entry with [`local_reference_id`].
/// Label precedence, styles, fallbacks, and recursion guards follow
/// [`resolve_reference`]; the occurrence remains unchanged.
#[must_use]
pub fn resolve_local_reference<'doc, 'guard>(
    reference: Option<ReferenceTargetRef<'doc>>,
    xref: impl Into<CrossReferenceRef<'doc>>,
    guard: &'guard XrefGuard,
) -> XrefDisplay<'guard, ContentRef<'doc>> {
    let xref = xref.into();
    let target = local_reference_id(xref);
    resolve_local_content(
        reference,
        reference.and_then(ReferenceTargetRef::title),
        occurrence_label(reference, xref).filter(|label| !label.is_empty()),
        &target,
        xref,
        guard,
    )
}

pub(crate) fn reference_text_at<'doc>(
    reference: ReferenceTargetRef<'doc>,
    xref: CrossReferenceRef<'doc>,
) -> Option<ContentRef<'doc>> {
    occurrence_label(Some(reference), xref).or_else(|| reference.title())
}

fn occurrence_label<'doc>(
    reference: Option<ReferenceTargetRef<'doc>>,
    xref: CrossReferenceRef<'doc>,
) -> Option<ContentRef<'doc>> {
    if reference.is_some_and(ReferenceTargetRef::is_document)
        && let Some(label) = xref.document_reftext()
    {
        return (!label.is_empty()).then_some(label);
    }
    reference.and_then(ReferenceTargetRef::xreflabel)
}

/// Catalog key for displaying a reference without an interdocument link.
///
/// Source-document references use their stem and retain nonempty fragments.
/// Other external paths keep their extension.
/// A trailing `#` does not contribute to the catalog key.
/// Local IDs keep their spelling, including filename-like IDs. The occurrence's
/// target and locality remain unchanged.
#[must_use]
pub fn local_reference_id(xref: CrossReferenceRef<'_>) -> Cow<'_, str> {
    let target = xref.target();
    if xref.target_is_local() {
        return Cow::Borrowed(target);
    }
    let (path, fragment) = target
        .split_once('#')
        .map_or((target, None), |(path, fragment)| (path, Some(fragment)));
    let stem = xref.external_source_stem().unwrap_or(path);
    match fragment.filter(|fragment| !fragment.is_empty()) {
        None => Cow::Borrowed(stem),
        Some(_) if stem == path => Cow::Borrowed(target),
        Some(fragment) => Cow::Owned(format!("{stem}#{fragment}")),
    }
}

fn resolve_content<'doc, 'guard>(
    reference: Option<ReferenceTargetRef<'doc>>,
    title: Option<ContentRef<'doc>>,
    label: Option<ContentRef<'doc>>,
    xref: CrossReferenceRef<'_>,
    guard: &'guard XrefGuard,
) -> XrefDisplay<'guard, ContentRef<'doc>> {
    let target = xref.target();
    if !xref.target_is_local() {
        return XrefDisplay::External(target.to_string());
    }
    resolve_local_content(reference, title, label, target, xref, guard)
}

fn resolve_local_content<'doc, 'guard>(
    reference: Option<ReferenceTargetRef<'doc>>,
    title: Option<ContentRef<'doc>>,
    label: Option<ContentRef<'doc>>,
    target: &str,
    xref: CrossReferenceRef<'_>,
    guard: &'guard XrefGuard,
) -> XrefDisplay<'guard, ContentRef<'doc>> {
    let fallback = if target.is_empty() { "^top" } else { target };
    let Some(reference) = reference else {
        return XrefDisplay::Unresolved(format!("[{fallback}]"));
    };
    if guard.is_resolving() {
        return XrefDisplay::Nested(format!("[{fallback}]"));
    }
    if let Some(label) = label {
        XrefDisplay::Label(label, guard.enter())
    } else if let (Some(title), Some(name), Some(number)) = (
        title,
        reference.section_category(),
        reference.section_number(),
    ) && matches!(xref.xrefstyle(), XrefStyle::Short | XrefStyle::Full)
    {
        let prefix = section_prefix(name, number, xref.signifier());
        if xref.xrefstyle() == XrefStyle::Short {
            XrefDisplay::ShortCaption(prefix)
        } else if matches!(name, "chapter" | "appendix") {
            XrefDisplay::Emphasized(Some(prefix), title, guard.enter())
        } else {
            XrefDisplay::FullCaption(prefix, title, guard.enter())
        }
    } else if let Some(title) = title
        && xref.xrefstyle() != XrefStyle::Default
        && matches!(reference.section_category(), Some("chapter" | "appendix"))
    {
        XrefDisplay::Emphasized(None, title, guard.enter())
    } else if let (Some(title), Some(CaptionRef::CustomContent(prefix))) =
        (title, reference.caption())
    {
        let empty = crate::InlineTextTransform::default()
            .rendered()
            .content_to_string(prefix)
            .is_empty();
        if !empty && xref.xrefstyle() == XrefStyle::Short {
            XrefDisplay::ShortCustomCaption(prefix, guard.enter())
        } else if !empty && xref.xrefstyle() == XrefStyle::Full {
            XrefDisplay::FullCustomCaption(prefix, title, guard.enter())
        } else {
            XrefDisplay::Title(title, guard.enter())
        }
    } else if let (Some(title), Some(prefix)) = (
        title,
        reference
            .caption()
            .and_then(|caption| caption_prefix(caption, xref)),
    ) {
        if xref.xrefstyle() == XrefStyle::Short {
            XrefDisplay::ShortCaption(prefix)
        } else if xref.xrefstyle() == XrefStyle::Full {
            XrefDisplay::FullCaption(prefix, title, guard.enter())
        } else {
            XrefDisplay::Title(title, guard.enter())
        }
    } else if let Some(title) = title {
        XrefDisplay::Title(title, guard.enter())
    } else {
        XrefDisplay::Fallback(format!("[{fallback}]"))
    }
}

/// A numbered section's word and number: `Section 1.1`, or the number alone
/// when the section's `<name>-refsig` was unset where the reference is written.
///
/// An empty refsig still leaves the space before the number, which is what
/// Asciidoctor prints for one.
fn section_prefix(name: &str, number: &str, signifier: XrefSignifier<'_>) -> String {
    let word = match signifier {
        XrefSignifier::AtReference(word) => Some(word),
        XrefSignifier::Omitted => None,
        XrefSignifier::Standard | _ => match name {
            "part" => Some("Part"),
            "chapter" => Some("Chapter"),
            "section" => Some("Section"),
            "appendix" => Some("Appendix"),
            _ => None,
        },
    };
    match word {
        Some(word) => format!("{word} {number}"),
        None => number.to_string(),
    }
}

fn caption_prefix(caption: CaptionRef<'_>, xref: CrossReferenceRef<'_>) -> Option<String> {
    match caption {
        CaptionRef::Numbered {
            label,
            number: Some(number),
            ..
        } => {
            let label = if let XrefCaptionLabel::AtReference(label) = xref.caption_label() {
                label
            } else if xref.caption_label() == XrefCaptionLabel::NumberOnly {
                ""
            } else {
                label
            };
            if label.is_empty() {
                Some(number.to_string())
            } else {
                Some(format!("{label} {number}"))
            }
        }
        CaptionRef::Custom(prefix) => {
            (!prefix.is_empty()).then(|| prefix.strip_suffix(". ").unwrap_or(prefix).to_string())
        }
        CaptionRef::CustomContent(_) | CaptionRef::Numbered { .. } | CaptionRef::Unnumbered | _ => {
            None
        }
    }
}

/// A custom reference prefix without one final unformatted period and space.
///
/// Render the [leading](Self::leading) inlines unchanged, then the
/// [tail](Self::tail), if any. Formatting, raw substitutions, identity and
/// source spans remain intact; punctuation inside formatting remains visible.
/// The content itself is unchanged.
///
/// Typography reads the neighbors of each piece as if the shortened prefix
/// were one run of inlines: render the leading inlines inside
/// [`Self::leading_boundaries`] and the tail inside [`Self::tail_boundaries`].
#[derive(Clone, Copy, Debug)]
pub struct CaptionPrefix<'doc> {
    content: ContentRef<'doc>,
    leading: usize,
    tail: Option<CaptionTail<'doc>>,
}

/// The final text inline of a [`CaptionPrefix`], with its text shortened.
///
/// Render `text` the way the node's own text renders.
#[derive(Clone, Copy, Debug)]
pub enum CaptionTail<'doc> {
    /// Plain text. The node keeps its escape state.
    Plain {
        /// The plain inline.
        node: PlainRef<'doc>,
        /// The shortened text.
        text: &'doc str,
    },
    /// Passthrough text without an ID or roles.
    Raw {
        /// The raw inline.
        node: RawRef<'doc>,
        /// The shortened text, with the node's remaining substitutions.
        text: TextPartRef<'doc>,
    },
}

impl<'doc> CaptionPrefix<'doc> {
    /// Select the part of a parsed custom caption that a reference displays.
    #[must_use]
    pub fn new(content: ContentRef<'doc>) -> Self {
        let (leading, tail) = caption_tail(content).unwrap_or((content.inlines().len(), None));
        Self {
            content,
            leading,
            tail,
        }
    }

    /// The inlines before the tail, rendered unchanged.
    pub fn leading(
        self,
    ) -> impl DoubleEndedIterator<Item = InlineRef<'doc>> + ExactSizeIterator + Clone + 'doc {
        self.content.inlines().take(self.leading)
    }

    /// The final text inline with its shortened text, when the period and
    /// space end inside it.
    #[must_use]
    pub fn tail(self) -> Option<CaptionTail<'doc>> {
        self.tail
    }

    /// Whether nothing remains to render.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.leading == 0 && self.tail.is_none()
    }

    /// The boundaries to render the leading inlines inside, from `outer`, the
    /// boundaries the whole prefix renders inside. The tail's shortened text
    /// follows the leading inlines.
    #[must_use]
    pub fn leading_boundaries(self, outer: TextBoundaries) -> TextBoundaries {
        if let Some(tail) = self.tail
            && let Some(node) = self.tail_inline()
        {
            outer.followed_by(node, tail.text())
        } else {
            outer
        }
    }

    /// The boundaries to render the tail inside, from `outer`, the boundaries
    /// the whole prefix renders inside. The leading inlines precede the tail.
    #[must_use]
    pub fn tail_boundaries(self, outer: TextBoundaries) -> TextBoundaries {
        if self.tail.is_none() {
            return outer;
        }
        outer.for_inline_refs(self.tail_inline(), self.leading().rev(), std::iter::empty())
    }

    /// The tail's own inline, whose kind sets its typography context.
    fn tail_inline(self) -> Option<InlineRef<'doc>> {
        self.content.inlines().nth(self.leading)
    }
}

impl<'doc> CaptionTail<'doc> {
    /// The shortened text.
    #[must_use]
    pub fn text(self) -> &'doc str {
        match self {
            Self::Plain { text, .. } => text,
            Self::Raw { text, .. } => text.text(),
        }
    }

    /// The same node with its text cut to `len` bytes, unless that leaves
    /// no text.
    fn shorten(self, len: usize) -> Option<Self> {
        if len == 0 {
            return None;
        }
        match self {
            Self::Plain { node, text } => Some(Self::Plain {
                node,
                text: text.get(..len)?,
            }),
            Self::Raw { node, text } => Some(Self::Raw {
                node,
                text: text.prefix(len)?,
            }),
        }
    }
}

/// Find the inline where a custom caption's final unformatted ". " starts.
///
/// Returns its index and, when text remains before the suffix, that inline
/// with the remaining text. The suffix can span several trailing plain or raw
/// text inlines; a raw inline with an ID or roles ends the search.
fn caption_tail(content: ContentRef<'_>) -> Option<(usize, Option<CaptionTail<'_>>)> {
    let mut suffix = ". ";
    for (index, node) in content.inlines().enumerate().rev() {
        let tail = if let InlineKind::Plain(node) = node.kind() {
            CaptionTail::Plain {
                node,
                text: node.text(),
            }
        } else if let InlineKind::Raw(node) = node.kind()
            && node.id().is_none()
            && node.roles().is_empty()
        {
            CaptionTail::Raw {
                node,
                text: node.text_part(),
            }
        } else {
            return None;
        };
        let text = tail.text();
        if let Some(prefix) = text.strip_suffix(suffix) {
            return Some((index, tail.shorten(prefix.len())));
        }
        suffix = suffix.strip_suffix(text)?;
    }
    None
}

/// Output paths for inter-document cross-references at one document position.
///
/// Backends that link to other documents map their paths here, so the file
/// attributes mean the same thing in each. A source-document path such as
/// `guide.adoc` takes `relfilesuffix` exactly as written, even when it is empty.
/// Without it, the path takes `outfilesuffix`, or the backend's own suffix.
/// Relative paths then take `relfileprefix`, and so does the automatic link
/// text. Absolute and scheme-relative URIs never take the prefix, although
/// Asciidoctor 2.0.26 can prepend it to them.
///
/// ```
/// use acdc_converters_core::{TraversalContext, xref::InterdocumentLinks};
/// use acdc_parser::{Options, ast::{BlockKind, InlineKind}, parse};
///
/// let parsed = parse(
///     "= Guide\n:relfileprefix: ../\n:relfilesuffix: /\n\nxref:install.adoc#setup[]\n",
///     &Options::default(),
/// )?;
/// let doc = parsed.document();
/// let context = TraversalContext::new(doc.attributes());
/// let links = InterdocumentLinks::at(&context, ".html");
/// let BlockKind::Paragraph(paragraph) = doc.blocks().next().unwrap().kind() else { unreachable!() };
/// let inline = paragraph.content().inlines().next().unwrap();
/// let InlineKind::CrossReference(xref) = inline.kind() else { unreachable!() };
/// assert_eq!(
///     links.resolve(xref),
///     Some(("../install/#setup".to_string(), "../install/".to_string()))
/// );
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterdocumentLinks<'a> {
    prefix: &'a str,
    suffix: OutputSuffix<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutputSuffix<'a> {
    /// A `relfilesuffix` value, appended as written.
    Exact(&'a str),
    /// An output file extension, without its leading period.
    Extension(&'a str),
}

impl<'a> InterdocumentLinks<'a> {
    /// Paths with an output suffix such as `.html`, ignoring the file attributes.
    ///
    /// The leading period is optional.
    #[must_use]
    pub fn new(outfilesuffix: &'a str) -> Self {
        Self {
            prefix: "",
            suffix: OutputSuffix::Extension(
                outfilesuffix.strip_prefix('.').unwrap_or(outfilesuffix),
            ),
        }
    }

    /// Read `relfileprefix`, `relfilesuffix`, and `outfilesuffix` at `context`'s
    /// position.
    ///
    /// `default_suffix` is the backend's output suffix, for a document without
    /// `outfilesuffix`.
    #[must_use]
    pub fn at(context: &TraversalContext<'a>, default_suffix: &'a str) -> Self {
        let outfilesuffix = context
            .get("outfilesuffix")
            .and_then(DocumentAttributeValue::text)
            .unwrap_or(default_suffix);
        let mut links = Self::new(outfilesuffix);
        if let Some(suffix) = document_attribute_text(context.get("relfilesuffix")) {
            links.suffix = OutputSuffix::Exact(suffix);
        }
        links.prefix = document_attribute_text(context.get("relfileprefix")).unwrap_or_default();
        links
    }

    /// The published destination and automatic link text. Local references return `None`.
    /// Only the destination includes the fragment.
    #[must_use]
    pub fn resolve<'doc>(
        self,
        xref: impl Into<CrossReferenceRef<'doc>>,
    ) -> Option<(String, String)> {
        let xref = xref.into();
        if xref.target_is_local() {
            return None;
        }
        let target = xref.target();
        let (path, fragment) = target.split_at(target.find('#').unwrap_or(target.len()));
        let prefix = if !self.prefix.is_empty()
            && !target.starts_with("//")
            && url::Url::parse(target).is_err()
        {
            self.prefix
        } else {
            ""
        };
        let text = match (xref.external_source_stem(), self.suffix) {
            (Some(stem), OutputSuffix::Exact(suffix)) => format!("{prefix}{stem}{suffix}"),
            (Some(stem), OutputSuffix::Extension(ext)) => format!("{prefix}{stem}.{ext}"),
            (None, _) => format!("{prefix}{path}"),
        };
        Some((format!("{text}{fragment}"), text))
    }
}

#[cfg(test)]
mod tests {
    use acdc_parser::{
        Error, Options, ParseResult, XrefStyle,
        ast::{
            BlockKind, BlockRef, CaptionRef, ContentRef, CrossReferenceRef, DocumentRef,
            InlineKind, InlineRef,
        },
        parse,
    };

    use super::{
        CaptionPrefix, CaptionTail, InterdocumentLinks, OutputSuffix, XrefDisplay, XrefGuard,
        local_reference_id, resolve_local_reference, resolve_reference,
    };
    use crate::{TraversalContext, substitutions::TextBoundaries};

    type TestError = Box<dyn std::error::Error>;

    /// The cross-references in paragraphs, including those inside sections,
    /// in document order.
    fn paragraph_xrefs<'doc>(
        blocks: impl Iterator<Item = BlockRef<'doc>>,
    ) -> Vec<CrossReferenceRef<'doc>> {
        let mut references = Vec::new();
        for block in blocks {
            if let BlockKind::Section(section) = block.kind() {
                references.extend(paragraph_xrefs(section.blocks()));
            } else if let BlockKind::Paragraph(paragraph) = block.kind() {
                references.extend(content_xrefs(paragraph.content().inlines()));
            }
        }
        references
    }

    fn content_xrefs<'doc>(
        inlines: impl Iterator<Item = InlineRef<'doc>>,
    ) -> impl Iterator<Item = CrossReferenceRef<'doc>> {
        inlines.filter_map(|inline| {
            if let InlineKind::CrossReference(xref) = inline.kind() {
                Some(xref)
            } else {
                None
            }
        })
    }

    /// The last cross-reference in a paragraph of the document.
    fn last_xref(document: DocumentRef<'_>) -> Result<CrossReferenceRef<'_>, TestError> {
        paragraph_xrefs(document.blocks())
            .pop()
            .ok_or_else(|| "missing cross-reference".into())
    }

    /// Parse a document whose catalog holds `labelled` (an explicit label),
    /// `titled` (a title), and `untitled` (neither), followed by `references`.
    fn catalog(references: &str) -> Result<ParseResult, Error> {
        let input = format!(
            "= Doc\n\n\
             Some [[labelled,A label]]text.\n\n\
             [[titled]]\n\
             .A title\n\
             ====\n\
             body\n\
             ====\n\n\
             [[untitled]]\n\
             ====\n\
             body\n\
             ====\n\n\
             {references}\n"
        );
        parse(&input, &Options::default())
    }

    /// A book with a numbered chapter, a section inside it and an appendix,
    /// plus an unnumbered one before sectnums is turned on, followed by
    /// `references`.
    fn book(references: &str) -> Result<ParseResult, Error> {
        let input = format!(
            "= Book\n:doctype: book\n\n[preface]\n== P\n\n\
             [[plain]]\n== Plain\n\nx\n\n:sectnums:\n\n\
             [[ch]]\n== Chap\n\n[[sec]]\n=== Sec\n\nx\n\n\
             [appendix]\n[[app]]\n== App\n\nx\n\n{references}\n"
        );
        parse(&input, &Options::default())
    }

    /// Resolve every paragraph and footnote reference in `source` as a short
    /// reference, including those written before `xrefstyle` is set.
    fn short_prefixes(source: &str) -> Result<Vec<String>, TestError> {
        let options = Options::builder()
            .with_attribute("xrefstyle", "short")
            .build()?;
        let parsed = parse(source, &options)?;
        let document = parsed.document();
        let mut xrefs = paragraph_xrefs(document.blocks());
        for footnote in document.footnotes() {
            xrefs.extend(content_xrefs(footnote.content().inlines()));
        }
        let references = document.references();
        Ok(xrefs
            .into_iter()
            .map(|xref| {
                let guard = XrefGuard::default();
                let display = resolve_reference(references.get(xref.target()), xref, &guard);
                if let XrefDisplay::ShortCaption(prefix) = display {
                    prefix
                } else {
                    format!("unexpected reference: {display:?}")
                }
            })
            .collect())
    }

    #[test]
    fn appendix_signifiers_follow_the_refsig_at_each_reference() -> Result<(), TestError> {
        assert_eq!(
            short_prefixes(include_str!(
                "../../../acdc-parser/fixtures/tests/xref_signifier_appendix.adoc"
            ))?,
            [
                "Early Appendix A",
                "Early Appendix A",
                "Later Appendix A",
                " A",
                "A",
                "Final Appendix A",
                "Early Appendix A",
            ]
        );
        Ok(())
    }

    #[test]
    fn footnote_signifiers_follow_the_refsig_at_the_reference() -> Result<(), TestError> {
        for (refsig, expected) in [
            ("", "Appendix A"),
            (":appendix-refsig: Chapter\n", "Chapter A"),
            (":appendix-refsig: Custom\n", "Custom A"),
            (":appendix-refsig:\n", " A"),
            (":appendix-refsig!:\n", "A"),
        ] {
            let source = format!(
                "= Reference signifiers\n:doctype: book\n:sectnums:\n{refsig}\n\
                 [preface]\n== Preface\n\nNote.footnote:[Footnote: <<target>>.]\n\n\
                 [appendix]\n[[target]]\n== Target\n"
            );
            assert_eq!(short_prefixes(&source)?, [expected]);
        }
        Ok(())
    }

    /// What a section reference resolves to, as `(form, prefix)`. `settings`
    /// are attribute entries written before the reference.
    fn section_form(target: &str, settings: &str) -> Result<(&'static str, String), TestError> {
        let parsed = book(&format!("{settings}\n\n<<{target}>>"))?;
        let document = parsed.document();
        let xref = last_xref(document)?;
        let guard = XrefGuard::default();
        Ok(
            match resolve_reference(document.references().get(target), xref, &guard) {
                XrefDisplay::Title(..) => ("title", String::new()),
                XrefDisplay::ShortCaption(prefix) => ("short", prefix),
                XrefDisplay::FullCaption(prefix, ..) => ("quoted", prefix),
                XrefDisplay::Emphasized(prefix, ..) => ("emphasized", prefix.unwrap_or_default()),
                // Reported as a value so the assertion shows what came back.
                other @ (XrefDisplay::ShortCustomCaption(..)
                | XrefDisplay::FullCustomCaption(..)
                | XrefDisplay::Label(..)
                | XrefDisplay::External(_)
                | XrefDisplay::Fallback(_)
                | XrefDisplay::Unresolved(_)
                | XrefDisplay::Nested(_)) => ("unexpected", format!("{other:?}")),
            },
        )
    }

    #[test]
    fn a_numbered_section_honors_the_style() -> Result<(), TestError> {
        assert_eq!(
            section_form("sec", ":xrefstyle: basic")?,
            ("title", String::new())
        );
        assert_eq!(
            section_form("sec", ":xrefstyle: short")?,
            ("short", "Section 1.1".to_string())
        );
        assert_eq!(
            section_form("sec", ":xrefstyle: full")?,
            ("quoted", "Section 1.1".to_string())
        );
        Ok(())
    }

    #[test]
    fn a_special_section_has_no_standard_signifier() -> Result<(), TestError> {
        let source = format!(
            "{}\n\n:xrefstyle: short\n\n<<_preface>>\n",
            include_str!(
                "../../html/tests/fixtures/source/html/embedded/book_special_section_numbering_all.adoc"
            )
        );
        let parsed = parse(&source, &Options::default())?;
        let document = parsed.document();
        let xref = last_xref(document)?;
        assert_eq!(xref.target(), "_preface");
        let guard = XrefGuard::default();
        assert!(matches!(
            resolve_reference(document.references().get("_preface"), xref, &guard),
            XrefDisplay::ShortCaption(prefix) if prefix == "1"
        ));
        Ok(())
    }

    #[test]
    fn a_chapter_or_appendix_title_is_emphasized_not_quoted() -> Result<(), TestError> {
        assert_eq!(
            section_form("ch", ":xrefstyle: full")?,
            ("emphasized", "Chapter 1".to_string())
        );
        assert_eq!(
            section_form("app", ":xrefstyle: full")?,
            ("emphasized", "Appendix A".to_string())
        );
        assert_eq!(
            section_form("ch", ":xrefstyle: short")?,
            ("short", "Chapter 1".to_string())
        );
        Ok(())
    }

    #[test]
    fn an_unnumbered_chapter_keeps_selected_title_emphasis() -> Result<(), TestError> {
        assert_eq!(section_form("plain", "")?, ("title", String::new()));
        for style in ["basic", "short", "full"] {
            assert_eq!(
                section_form("plain", &format!(":xrefstyle: {style}"))?,
                ("emphasized", String::new())
            );
        }
        Ok(())
    }

    #[test]
    fn the_signifier_recorded_at_the_reference_is_used() -> Result<(), TestError> {
        assert_eq!(
            section_form("sec", ":xrefstyle: short\n:section-refsig: Abschnitt")?,
            ("short", "Abschnitt 1.1".to_string())
        );
        assert_eq!(
            section_form("sec", ":xrefstyle: short\n:section-refsig!:")?,
            ("short", "1.1".to_string())
        );
        // An empty refsig still leaves the space before the number.
        assert_eq!(
            section_form("sec", ":xrefstyle: short\n:section-refsig:")?,
            ("short", " 1.1".to_string())
        );
        Ok(())
    }

    /// Resolve the last reference in `references`, appended to the catalog.
    fn resolve_in_catalog<T>(
        references: &str,
        target: &str,
        check: impl FnOnce(XrefDisplay<'_, acdc_parser::ast::ContentRef<'_>>) -> T,
    ) -> Result<T, TestError> {
        let parsed = catalog(references)?;
        let document = parsed.document();
        let xref = last_xref(document)?;
        let guard = XrefGuard::default();
        Ok(check(resolve_reference(
            document.references().get(target),
            xref,
            &guard,
        )))
    }

    #[test]
    fn label_takes_precedence_over_title() -> Result<(), TestError> {
        // `[[labelled,A label]]` sits on an inline anchor, which has no title;
        // a section with both is covered by the html and terminal fixtures.
        assert!(resolve_in_catalog(
            ":xrefstyle: basic\n\n<<labelled>>",
            "labelled",
            |display| matches!(display, XrefDisplay::Label(..))
        )?);
        Ok(())
    }

    #[test]
    fn title_resolves_when_there_is_no_label() -> Result<(), TestError> {
        assert!(resolve_in_catalog(
            ":xrefstyle: basic\n\n<<titled>>",
            "titled",
            |display| matches!(display, XrefDisplay::Title(..))
        )?);
        Ok(())
    }

    #[test]
    fn captioned_target_resolves_short_and_full_styles() -> Result<(), TestError> {
        assert!(resolve_in_catalog(
            ":xrefstyle: short\n\n<<titled>>",
            "titled",
            |display| matches!(display, XrefDisplay::ShortCaption(prefix) if prefix == "Example 1")
        )?);
        assert!(resolve_in_catalog(
            ":xrefstyle: full\n\n<<titled>>",
            "titled",
            |display| matches!(
                display,
                XrefDisplay::FullCaption(prefix, title, _scope)
                    if prefix == "Example 1"
                        && matches!(
                            title.inlines().map(InlineRef::kind).collect::<Vec<_>>().as_slice(),
                            [InlineKind::Plain(text)] if text.text() == "A title"
                        )
            )
        )?);
        assert!(resolve_in_catalog(
            ":xrefstyle: short\n:example-caption:\n\n<<titled>>",
            "titled",
            |display| matches!(display, XrefDisplay::ShortCaption(prefix) if prefix == "1")
        )?);
        Ok(())
    }

    #[test]
    fn caption_labels_follow_reference_and_target_source_order() -> Result<(), TestError> {
        let parsed = parse(
            ":figure-caption: BeforeFigure\n:table-caption: BeforeTable\n:example-caption: BeforeExample\n:listing-caption: BeforeListing\n:xrefstyle: short\n\nForward: <<figure>>; <<table>>; <<example>>; <<listing>>.\n\n:figure-caption: TargetFigure\n:table-caption: TargetTable\n:example-caption: TargetExample\n:listing-caption: TargetListing\n\n[[figure]]\n.Figure title\nimage::figure.svg[]\n\n[[table]]\n.Table title\n|===\n|Cell\n|===\n\n[[example]]\n.Example title\n====\nBody.\n====\n\n[[listing]]\n.Listing title\n----\nbody\n----\n\n:figure-caption: AfterFigure\n:table-caption: AfterTable\n:example-caption: AfterExample\n:listing-caption: AfterListing\n\nBackward: <<figure>>; <<table>>; <<example>>; <<listing>>.\n",
            &Options::default(),
        )?;
        let document = parsed.document();
        let references = document.references();
        let guard = XrefGuard::default();
        let prefixes = paragraph_xrefs(document.blocks())
            .into_iter()
            .filter_map(|xref| {
                let XrefDisplay::ShortCaption(prefix) =
                    resolve_reference(references.get(xref.target()), xref, &guard)
                else {
                    return None;
                };
                Some(prefix)
            })
            .collect::<Vec<_>>();

        assert_eq!(
            prefixes,
            [
                "TargetFigure 1",
                "BeforeTable 1",
                "BeforeExample 1",
                "BeforeListing 1",
                "TargetFigure 1",
                "AfterTable 1",
                "AfterExample 1",
                "AfterListing 1",
            ]
        );
        Ok(())
    }

    #[test]
    fn custom_and_disabled_captions_resolve_like_asciidoctor() -> Result<(), TestError> {
        let resolve = |style: &str,
                       target: &str,
                       check: &dyn Fn(
            &XrefDisplay<'_, acdc_parser::ast::ContentRef<'_>>,
        ) -> bool| {
            let parsed = parse(
                &format!(
                    ":figure-caption!:\n\n[[disabled]]\n.Disabled title\nimage::disabled.svg[]\n\n[[custom]]\n.Custom title\n[caption=\"Exhibit: \"]\nimage::custom.svg[]\n\n:xrefstyle: {style}\n\n<<{target}>>\n"
                ),
                &Options::default(),
            )?;
            let document = parsed.document();
            let xref = last_xref(document)?;
            let guard = XrefGuard::default();
            let display = resolve_reference(document.references().get(target), xref, &guard);
            Ok::<_, TestError>(check(&display))
        };

        assert!(resolve("short", "disabled", &|display| matches!(
            display,
            XrefDisplay::Title(..)
        ))?);
        assert!(resolve("short", "custom", &|display| matches!(
            display,
            XrefDisplay::ShortCustomCaption(prefix, _scope)
                if crate::InlineTextTransform::default().content_to_string(*prefix) == "Exhibit: "
        ))?);
        assert!(resolve("full", "custom", &|display| matches!(
            display,
            XrefDisplay::FullCustomCaption(prefix, ..)
                if crate::InlineTextTransform::default().content_to_string(*prefix) == "Exhibit: "
        ))?);
        Ok(())
    }

    #[test]
    fn untitled_target_falls_back_to_its_id() -> Result<(), TestError> {
        assert!(resolve_in_catalog(
            ":xrefstyle: basic\n\n<<untitled>>",
            "untitled",
            |display| matches!(display, XrefDisplay::Fallback(text) if text == "[untitled]")
        )?);
        Ok(())
    }

    #[test]
    fn absent_target_is_unresolved() -> Result<(), TestError> {
        assert!(resolve_in_catalog(
            ":xrefstyle: basic\n\n<<no-such-id>>",
            "no-such-id",
            |display| matches!(display, XrefDisplay::Unresolved(text) if text == "[no-such-id]")
        )?);
        Ok(())
    }

    #[test]
    fn external_reference_ignores_a_matching_local_catalog_entry() -> Result<(), TestError> {
        let parsed = catalog(":xrefstyle: basic\n\nxref:titled.adoc[]")?;
        let document = parsed.document();
        let external = last_xref(document)?;
        assert!(!external.target_is_local());
        assert_eq!(local_reference_id(external), "titled");
        let guard = XrefGuard::default();
        assert!(matches!(
            resolve_reference(document.references().get("titled"), external, &guard),
            XrefDisplay::External(target) if target == "titled.adoc"
        ));
        Ok(())
    }

    #[test]
    fn local_display_preserves_label_precedence_and_occurrence_locality() -> Result<(), TestError> {
        for (target, expected) in [("labelled", "A label"), ("titled", "A title")] {
            let parsed = catalog(&format!(":xrefstyle: full\n\nxref:{target}.adoc[]"))?;
            let references = parsed.document().references();
            let external = last_xref(parsed.document())?;
            let file = format!("{target}.adoc");
            let guard = XrefGuard::default();
            assert!(
                matches!(resolve_reference(references.get(target), external, &guard), XrefDisplay::External(value) if value == file)
            );
            assert_eq!(local_reference_id(external), target);
            let display = resolve_local_reference(references.get(target), external, &guard);
            let content = if let XrefDisplay::Label(content, _) = &display {
                assert_eq!(target, "labelled");
                *content
            } else if let XrefDisplay::FullCaption(prefix, content, _) = &display {
                assert_eq!(target, "titled");
                assert_eq!(prefix, "Example 1");
                *content
            } else {
                return Err(format!("expected local content: {display:?}").into());
            };
            assert_eq!(
                crate::InlineTextTransform::default().content_to_string(content),
                expected
            );
            assert!(guard.is_resolving());
            assert!(
                matches!(resolve_local_reference(references.get(target), external, &guard), XrefDisplay::Nested(value) if value == format!("[{target}]"))
            );
            drop(display);
            assert!(!guard.is_resolving());
            assert!(!external.target_is_local());
            assert_eq!(external.target(), file);
            assert_eq!(external.xrefstyle(), XrefStyle::Full);
        }
        Ok(())
    }

    #[test]
    fn local_display_keeps_unresolved_and_top_fallbacks() -> Result<(), TestError> {
        let guard = XrefGuard::default();
        for (reference, expected) in [
            ("xref:#[]", "[^top]"),
            ("xref:missing.adoc[]", "[missing]"),
            ("xref:other.adoc#part[]", "[other#part]"),
        ] {
            let parsed = parse(&format!("{reference}\n"), &Options::default())?;
            let xref = last_xref(parsed.document())?;
            assert!(
                matches!(resolve_local_reference(None, xref, &guard), XrefDisplay::Unresolved(value) if value == expected),
                "{reference}"
            );
            assert!(!guard.is_resolving());
        }
        Ok(())
    }

    #[test]
    fn local_catalog_keys_preserve_locality_and_non_source_extensions() -> Result<(), TestError> {
        for (reference, target, local, expected) in [
            ("xref:guide.adoc[]", "guide.adoc", false, "guide"),
            (
                "xref:guide.adoc#part[]",
                "guide.adoc#part",
                false,
                "guide#part",
            ),
            ("xref:guide.adoc#[]", "guide.adoc#", false, "guide"),
            ("xref:guide.pdf#[]", "guide.pdf#", false, "guide.pdf"),
            (
                "xref:dir/guide.adoc[]",
                "dir/guide.adoc",
                false,
                "dir/guide",
            ),
            (
                "xref:guide.pdf#part[]",
                "guide.pdf#part",
                false,
                "guide.pdf#part",
            ),
            (
                "xref:guide.asciidoc[]",
                "guide.asciidoc",
                false,
                "guide.asciidoc",
            ),
            (
                "xref:guide.adoc.bak[]",
                "guide.adoc.bak",
                false,
                "guide.adoc.bak",
            ),
            ("<<guide.adoc>>", "guide.adoc", true, "guide.adoc"),
            (
                "<<guide.asciidoc>>",
                "guide.asciidoc",
                true,
                "guide.asciidoc",
            ),
            (
                "<<guide.adoc.bak>>",
                "guide.adoc.bak",
                true,
                "guide.adoc.bak",
            ),
            (
                "<<dir/guide.adoc>>",
                "dir/guide.adoc",
                true,
                "dir/guide.adoc",
            ),
        ] {
            let parsed = parse(&format!("{reference}\n"), &Options::default())?;
            let read = last_xref(parsed.document())?;
            assert_eq!(read.target(), target, "{reference}");
            assert_eq!(read.target_is_local(), local, "{reference}");
            assert_eq!(local_reference_id(read), expected, "{reference}");
        }
        Ok(())
    }

    #[test]
    fn file_reference_display_uses_the_stem_catalog_entry() -> Result<(), Box<dyn std::error::Error>>
    {
        for mode in [
            acdc_parser::CompatibilityMode::Asciidoctor,
            acdc_parser::CompatibilityMode::Draft,
        ] {
            let parsed = parse(
                "[#external.adoc,reftext=\"Stem label\"]\nTarget.\n\n[[external.adoc,Exact ID label]]\nOther target.\n\nxref:external.adoc[]\n",
                &Options::builder().with_compatibility_mode(mode).build()?,
            )?;
            let references = parsed.document().references();
            let Some(BlockKind::Paragraph(paragraph)) =
                parsed.document().blocks().last().map(BlockRef::kind)
            else {
                return Err("expected reference paragraph".into());
            };
            let Some(InlineKind::CrossReference(occurrence)) =
                paragraph.content().inlines().next().map(InlineRef::kind)
            else {
                return Err("expected cross-reference".into());
            };
            assert_eq!(occurrence.target(), "external.adoc");
            assert!(!occurrence.target_is_local());
            assert!(references.contains("external"));
            assert!(references.contains("external.adoc"));
            let key = local_reference_id(occurrence);
            let reference = references.get(&key);
            let guard = XrefGuard::default();
            assert!(matches!(
                resolve_reference(reference, occurrence, &guard),
                XrefDisplay::External(target) if target == "external.adoc"
            ));
            let display = resolve_local_reference(reference, occurrence, &guard);
            let XrefDisplay::Label(content, _) = display else {
                return Err("expected the stem's reference label".into());
            };
            assert_eq!(
                crate::InlineTextTransform::default().content_to_string(content),
                "Stem label"
            );
            assert_eq!(occurrence.target(), "external.adoc");
            assert!(!occurrence.target_is_local());
        }
        Ok(())
    }

    #[test]
    fn interdocument_target_is_not_an_unresolved_local_id() -> Result<(), TestError> {
        let parsed = parse(
            ":xrefstyle: basic\n\n<<other.adoc#part>>\n",
            &Options::default(),
        )?;
        let xref = last_xref(parsed.document())?;
        let guard = XrefGuard::default();
        assert!(matches!(
            resolve_reference(None, xref, &guard),
            XrefDisplay::External(target) if target == "other.adoc#part"
        ));
        Ok(())
    }

    fn resolve_source(
        links: InterdocumentLinks<'_>,
        source: &str,
    ) -> Result<Option<(String, String)>, TestError> {
        let parsed = parse(source, &Options::default())?;
        Ok(links.resolve(last_xref(parsed.document())?))
    }

    #[test]
    fn interdocument_target_uses_backend_suffix_and_hides_fragment() -> Result<(), TestError> {
        assert_eq!(
            resolve_source(InterdocumentLinks::new("pdf"), "xref:other.adoc#part[]")?,
            Some(("other.pdf#part".to_string(), "other.pdf".to_string()))
        );
        assert_eq!(
            resolve_source(InterdocumentLinks::new("html"), "xref:manual.pdf#part[]")?,
            Some(("manual.pdf#part".to_string(), "manual.pdf".to_string()))
        );
        assert_eq!(
            resolve_source(InterdocumentLinks::new("html"), "xref:local-id[]")?,
            None
        );
        Ok(())
    }

    #[test]
    fn interdocument_suffix_is_literal_and_can_be_empty() -> Result<(), TestError> {
        for (suffix, file) in [
            (".xhtml", "guide.xhtml"),
            ("", "guide"),
            ("html", "guidehtml"),
        ] {
            let links = InterdocumentLinks {
                prefix: "",
                suffix: OutputSuffix::Exact(suffix),
            };
            for source in [
                "xref:guide.adoc#part[]",
                "<<guide.asciidoc#part>>",
                "xref:guide#part[]",
            ] {
                assert_eq!(
                    resolve_source(links, source)?,
                    Some((format!("{file}#part"), file.to_string()))
                );
            }
            assert_eq!(
                resolve_source(links, "xref:guide.adoc[]")?,
                Some((file.to_string(), file.to_string()))
            );
            assert_eq!(
                resolve_source(links, "xref:guide.pdf#part[]")?,
                Some(("guide.pdf#part".to_string(), "guide.pdf".to_string()))
            );
        }
        let links = InterdocumentLinks {
            prefix: "",
            suffix: OutputSuffix::Exact(""),
        };
        for source in ["xref:#part[]", "xref:part[]"] {
            assert_eq!(resolve_source(links, source)?, None);
        }
        Ok(())
    }

    #[test]
    fn interdocument_links_apply_file_attributes() -> Result<(), Box<dyn std::error::Error>> {
        let cases = [
            (
                "",
                "other.adoc#sec",
                ".pdf",
                Some(("other.pdf#sec", "other.pdf")),
            ),
            (
                ":outfilesuffix: .xhtml\n",
                "other.adoc",
                ".html",
                Some(("other.xhtml", "other.xhtml")),
            ),
            (
                ":relfilesuffix: /\n",
                "other.adoc#sec",
                ".html",
                Some(("other/#sec", "other/")),
            ),
            (
                ":relfilesuffix:\n",
                "other.adoc",
                ".md",
                Some(("other", "other")),
            ),
            (
                ":relfileprefix: ../\n",
                "sub/other.adoc",
                ".md",
                Some(("../sub/other.md", "../sub/other.md")),
            ),
            (
                ":relfileprefix: ../\n",
                "other.pdf#sec",
                ".html",
                Some(("../other.pdf#sec", "../other.pdf")),
            ),
            (
                ":relfileprefix: ../\n:relfilesuffix: /\n",
                "other.adoc#sec",
                ".html",
                Some(("../other/#sec", "../other/")),
            ),
            (
                ":relfileprefix: ../\n:relfilesuffix: /\n",
                "https://example.org/other.adoc#sec",
                ".html",
                Some((
                    "https://example.org/other/#sec",
                    "https://example.org/other/",
                )),
            ),
            (
                ":relfileprefix: ../\n:relfilesuffix: /\n",
                "//example.org/other.adoc#sec",
                ".html",
                Some(("//example.org/other/#sec", "//example.org/other/")),
            ),
            (
                ":relfileprefix: ../\n:relfilesuffix: /\n",
                "sec",
                ".html",
                None,
            ),
        ];
        for (header, target, default_suffix, expected) in cases {
            let input = format!("= Files\n{header}\nxref:{target}[]\n");
            let parsed = parse(&input, &Options::default())?;
            let document = parsed.document();
            let Some(BlockKind::Paragraph(paragraph)) =
                document.blocks().next().map(BlockRef::kind)
            else {
                return Err(format!("expected paragraph for {input}").into());
            };
            let Some(InlineKind::CrossReference(xref)) =
                paragraph.content().inlines().next().map(InlineRef::kind)
            else {
                return Err(format!("expected cross-reference for {input}").into());
            };
            let context = TraversalContext::new(document.attributes());
            assert_eq!(
                InterdocumentLinks::at(&context, default_suffix).resolve(xref),
                expected.map(|(destination, text)| (destination.to_owned(), text.to_owned())),
                "{header:?} {target:?}"
            );
        }
        assert_eq!(
            InterdocumentLinks::new(".html"),
            InterdocumentLinks::new("html")
        );
        Ok(())
    }

    #[test]
    fn reference_inside_reference_text_is_nested() -> Result<(), TestError> {
        let parsed = catalog(":xrefstyle: basic\n\n<<titled>> <<labelled>>")?;
        let document = parsed.document();
        let references = document.references();
        let xrefs = paragraph_xrefs(document.blocks());
        let &[titled, labelled] = xrefs.as_slice() else {
            return Err("expected two cross-references".into());
        };
        let guard = XrefGuard::default();

        let display = resolve_reference(references.get("titled"), titled, &guard);
        assert!(matches!(display, XrefDisplay::Title(..)));
        assert!(guard.is_resolving());
        // While the outer resolution is open, a nested one cannot recurse.
        assert!(matches!(
            resolve_reference(references.get("labelled"), labelled, &guard),
            XrefDisplay::Nested(text) if text == "[labelled]"
        ));

        drop(display);
        assert!(!guard.is_resolving());
        assert!(matches!(
            resolve_reference(references.get("labelled"), labelled, &guard),
            XrefDisplay::Label(..)
        ));
        Ok(())
    }

    /// The parsed custom caption of the document's `target`.
    fn custom_caption(parsed: &ParseResult) -> Result<ContentRef<'_>, TestError> {
        let reference = parsed
            .document()
            .references()
            .get("target")
            .ok_or("missing target")?;
        let Some(CaptionRef::CustomContent(caption)) = reference.caption() else {
            return Err("expected a parsed custom caption".into());
        };
        Ok(caption)
    }

    fn caption_document(caption: &str) -> Result<ParseResult, Error> {
        parse(
            &format!("[#target,caption='{caption}']\n.Title\n====\nBody.\n====\n"),
            &Options::default(),
        )
    }

    #[test]
    fn caption_prefix_pieces_read_the_neighbors_of_the_shortened_caption() -> Result<(), TestError>
    {
        let outers = [
            TextBoundaries::BOTH,
            TextBoundaries::NONE,
            TextBoundaries::BOTH.with_ordinary_replacements(false),
            TextBoundaries::BOTH.with_neighbors(Some('q'), Some('r')),
        ];
        for (caption, shortened, tail, raw_tail) in [
            ("pass:r[a--]b. ", "pass:r[a--]b", Some("b"), false),
            (
                "pass:r[a--]bcdef. ",
                "pass:r[a--]bcdef",
                Some("bcdef"),
                false,
            ),
            ("*A* pass:r[-- B. ]", "*A* pass:r[-- B]", Some("B"), true),
            ("*A* pass:c[<b>. ]", "*A* pass:c[<b>]", Some("<b>"), true),
            ("*A* pass:r[x]. ", "*A* pass:r[x]", None, false),
            ("Plain text. ", "Plain text", Some("Plain text"), false),
            ("*Bold*", "*Bold*", None, false),
        ] {
            let parsed = caption_document(caption)?;
            let expected = caption_document(shortened)?;
            let prefix = CaptionPrefix::new(custom_caption(&parsed)?);
            let run = custom_caption(&expected)?;
            assert_eq!(prefix.tail().map(CaptionTail::text), tail, "{caption}");
            assert_eq!(
                matches!(prefix.tail(), Some(CaptionTail::Raw { .. })),
                raw_tail,
                "{caption}"
            );
            let len = prefix.leading().len() + usize::from(prefix.tail().is_some());
            assert_eq!(len, run.inlines().len(), "{caption}");
            let boundaries = |outer: TextBoundaries, index: usize| {
                outer.for_inline_refs(
                    run.inlines().nth(index),
                    run.inlines().take(index).rev(),
                    run.inlines().skip(index + 1),
                )
            };
            for outer in outers {
                let leading = prefix.leading_boundaries(outer);
                for (index, node) in prefix.leading().enumerate() {
                    let actual = leading.for_inline_refs(
                        Some(node),
                        prefix.leading().take(index).rev(),
                        prefix.leading().skip(index + 1),
                    );
                    assert_eq!(actual, boundaries(outer, index), "{caption}: {index}");
                }
                if prefix.tail().is_some() {
                    let index = prefix.leading().len();
                    assert_eq!(
                        prefix.tail_boundaries(outer),
                        boundaries(outer, index),
                        "{caption}: tail"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn clones_of_a_guard_share_one_resolution() -> Result<(), TestError> {
        let parsed = catalog(":xrefstyle: basic\n\n<<titled>>")?;
        let document = parsed.document();
        let occurrence = last_xref(document)?;
        let guard = XrefGuard::default();
        let clone = guard.clone();

        let display = resolve_reference(document.references().get("titled"), occurrence, &guard);
        assert!(clone.is_resolving());
        drop(display);
        assert!(!clone.is_resolving());
        Ok(())
    }
}

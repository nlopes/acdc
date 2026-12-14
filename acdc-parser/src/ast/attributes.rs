use crate::{
    BlockMetadata, CrossReference, DiscreteHeading, ElementAttributes, Formatted, Header, Icon,
    Image, IndexTerm, IndexTermRelationship, InlineImage, Link, Mailto, Raw, TableOfContents,
    ThematicBreak, TitleSlot, UrlMacro,
};

use super::{
    AnchorRef, AttributeValueRef, ContentListRef, ContentRef, ElementIdRef, IdOrigin,
    SubstitutionSpecRef, TokensRef,
};

/// Named values on an element.
///
/// Reads cover titles, image alt, inline tooltips, IDs, styles, role/option tokens,
/// attribution, citation, authored captions, named reftext, substitution settings,
/// and scalar controls. Generated caption labels and anchor labels are separate.
/// Restricted owners expose only the fields they retain. Section and discrete
/// heading IDs include parser-assigned values; other ID reads select the
/// retained primary identity.
///
/// Dedicated fields supply their values even when the scalar map contains a
/// conflicting entry. An absent field stays absent; it does not reveal a stale
/// map value. An explicit empty role/option assignment remains present with no
/// tokens; an omitted assignment has no attribute entry.
///
/// ```
/// use acdc_parser::{Options, ast::{AttributeValueRef, BlockKind}, parse};
///
/// let parsed = parse("[width=120]\nText.", &Options::default())?;
/// let block = parsed.document().blocks().next().unwrap();
/// let BlockKind::Paragraph(paragraph) = block.kind() else { panic!("expected paragraph") };
/// let attributes = paragraph.metadata().attributes();
/// assert_eq!(attributes.get("width"), Some(AttributeValueRef::Text("120")));
/// assert!(!attributes.contains("title"));
/// # Ok::<(), acdc_parser::Error>(())
/// ```
///
/// Attribute reads cannot outlive their owner:
///
/// ```compile_fail,E0597
/// use acdc_parser::{Options, ast::BlockKind, parse};
///
/// let attributes = {
///     let parsed = parse("[width=120]\nText.", &Options::default()).unwrap();
///     let BlockKind::Paragraph(paragraph) = parsed.document().blocks().next().unwrap().kind()
///         else { panic!("expected paragraph") };
///     paragraph.metadata().attributes()
/// };
/// println!("{}", attributes.is_empty());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct AttributesRef<'doc> {
    owner: Owner<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum Owner<'doc> {
    /// A block or the document header.
    Block(BlockOwner<'doc>),
    Section(super::SectionRef<'doc>),
    Raw(&'doc Raw<'doc>),
    Formatted(&'doc Formatted<'doc>),
    InlineImage(&'doc InlineImage<'doc>),
    Icon(&'doc Icon<'doc>),
    CrossReference(&'doc CrossReference<'doc>),
    IndexTerm(&'doc IndexTerm<'doc>),
    Link(&'doc Link<'doc>),
    UrlMacro(&'doc UrlMacro<'doc>),
    Mailto(&'doc Mailto<'doc>),
}

/// A block's metadata and title. A block that retains neither, such as a line
/// comment, reads as empty.
#[derive(Clone, Copy, Debug)]
struct BlockOwner<'doc> {
    metadata: Option<&'doc BlockMetadata<'doc>>,
    /// `None` when the block has no title slot, so `title` reads from the map.
    title: Option<&'doc TitleSlot<'doc>>,
    shape: BlockShape<'doc>,
}

/// Where a block's reads differ from the common block rules.
#[derive(Clone, Copy, Debug)]
enum BlockShape<'doc> {
    /// The ID is the metadata's primary anchor.
    Common,
    /// The ID is the heading anchor.
    Header,
    /// The ID is the metadata's primary anchor, else the generated ID.
    DiscreteHeading(&'doc DiscreteHeading<'doc>),
    /// Anchors and a title, without block metadata.
    ThematicBreak(&'doc ThematicBreak<'doc>),
    /// The common rules, plus alt text.
    Image(&'doc Image<'doc>),
}

// Keep lookup and iteration in agreement. Resolve the name once, then
// check the owner's small inventory without comparing strings again.
macro_rules! attribute_fields {
    ($($field:ident => $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Eq, PartialEq)]
        enum Field { $($field),+ }

        impl Field {
            fn name(self) -> &'static str {
                match self { $(Self::$field => $name),+ }
            }

            fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$field),)+
                    _ => None,
                }
            }
        }
    };
}

attribute_fields! {
    Title => "title",
    Id => "id",
    Roles => "role",
    Options => "opts",
    Style => "style",
    Alt => "alt",
    XrefStyle => "xrefstyle",
    Terms => "terms",
    See => "see",
    SeeAlso => "see-also",
    Attribution => "attribution",
    CiteTitle => "citetitle",
    Caption => "caption",
    Reftext => "reftext",
    Substitutions => "subs",
}

impl<'doc> AttributesRef<'doc> {
    fn from_block(
        metadata: Option<&'doc BlockMetadata<'doc>>,
        title: Option<&'doc TitleSlot<'doc>>,
        shape: BlockShape<'doc>,
    ) -> Self {
        Self {
            owner: Owner::Block(BlockOwner {
                metadata,
                title,
                shape,
            }),
        }
    }

    pub(super) fn empty() -> Self {
        Self::from_block(None, None, BlockShape::Common)
    }

    /// A block that follows the common block rules.
    pub(super) fn block(metadata: &'doc BlockMetadata<'doc>, title: &'doc TitleSlot<'doc>) -> Self {
        Self::from_block(Some(metadata), Some(title), BlockShape::Common)
    }

    /// Block metadata read without its block, which supplies no title.
    pub(crate) fn block_metadata(metadata: &'doc BlockMetadata<'doc>) -> Self {
        Self::from_block(Some(metadata), None, BlockShape::Common)
    }

    pub(super) fn table_of_contents(owner: &'doc TableOfContents<'doc>) -> Self {
        Self::block_metadata(&owner.metadata)
    }

    pub(super) fn header(owner: &'doc Header<'doc>) -> Self {
        Self::from_block(
            Some(&owner.metadata),
            Some(&owner.title),
            BlockShape::Header,
        )
    }

    pub(super) fn section(section: super::SectionRef<'doc>) -> Self {
        Self {
            owner: Owner::Section(section),
        }
    }

    pub(super) fn discrete_heading(owner: &'doc DiscreteHeading<'doc>) -> Self {
        Self::from_block(
            Some(&owner.metadata),
            Some(&owner.title),
            BlockShape::DiscreteHeading(owner),
        )
    }

    pub(super) fn thematic_break(owner: &'doc ThematicBreak<'doc>) -> Self {
        Self::from_block(None, Some(&owner.title), BlockShape::ThematicBreak(owner))
    }

    pub(super) fn image(owner: &'doc Image<'doc>) -> Self {
        Self::from_block(
            Some(&owner.metadata),
            Some(&owner.title),
            BlockShape::Image(owner),
        )
    }

    pub(super) fn index_term(owner: &'doc IndexTerm<'doc>) -> Self {
        Self {
            owner: Owner::IndexTerm(owner),
        }
    }

    pub(super) fn cross_reference(owner: &'doc CrossReference<'doc>) -> Self {
        Self {
            owner: Owner::CrossReference(owner),
        }
    }

    pub(super) fn link(owner: &'doc Link<'doc>) -> Self {
        Self {
            owner: Owner::Link(owner),
        }
    }

    pub(super) fn url(owner: &'doc UrlMacro<'doc>) -> Self {
        Self {
            owner: Owner::UrlMacro(owner),
        }
    }

    pub(super) fn mailto(owner: &'doc Mailto<'doc>) -> Self {
        Self {
            owner: Owner::Mailto(owner),
        }
    }

    pub(super) fn raw(owner: &'doc Raw<'doc>) -> Self {
        Self {
            owner: Owner::Raw(owner),
        }
    }

    pub(super) fn formatted(owner: &'doc Formatted<'doc>) -> Self {
        Self {
            owner: Owner::Formatted(owner),
        }
    }

    pub(super) fn icon(owner: &'doc Icon<'doc>) -> Self {
        Self {
            owner: Owner::Icon(owner),
        }
    }

    pub(super) fn inline_image(owner: &'doc InlineImage<'doc>) -> Self {
        Self {
            owner: Owner::InlineImage(owner),
        }
    }

    /// Read a value by name. `roles` aliases `role`; `options` aliases `opts`.
    ///
    /// `title` means the tooltip on an image, icon, explicit link, URL, or email
    /// macro, and the title on a block. Xrefs and index terms retain it as a
    /// scalar extension.
    /// Missing values return `None`; empty text/content, false and a
    /// retained valueless attribute remain present.
    #[must_use]
    pub fn get(self, name: &str) -> Option<AttributeValueRef<'doc>> {
        let name = crate::model::canonical_attribute_name(name);
        match self.field(name) {
            Some(field) => self.field_value(field),
            None => self
                .attribute_map()
                .and_then(|attributes| attributes.get(name))
                .map(AttributeValueRef::from),
        }
    }

    /// Whether a named value is present, using the same aliases as [`Self::get`].
    #[must_use]
    pub fn contains(self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Iterate over present values once, using canonical names. Order is unspecified.
    pub fn iter(
        self,
    ) -> impl Iterator<Item = (&'doc str, AttributeValueRef<'doc>)> + Send + Sync + 'doc {
        let fields = self
            .fields()
            .iter()
            .filter_map(move |&field| self.field_value(field).map(|value| (field.name(), value)));
        let map_entries = self
            .attribute_map()
            .into_iter()
            .flat_map(ElementAttributes::iter)
            .filter(move |(name, _)| {
                self.field(crate::model::canonical_attribute_name(name))
                    .is_none()
            })
            .map(|(name, value)| (name.as_ref(), AttributeValueRef::from(value)));
        fields.chain(map_entries)
    }

    /// Whether this inventory has no present values.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.iter().next().is_none()
    }

    fn fields(self) -> &'static [Field] {
        use Field::{Alt, Id, Options, Roles, Title};
        match self.owner {
            Owner::Block(block) => block.fields(),
            Owner::Section(section) => BlockOwner::section(section).fields(),
            Owner::Raw(_) | Owner::Formatted(_) => &[Id, Roles],
            Owner::InlineImage(_) | Owner::Icon(_) => &[Title, Id, Roles, Options, Alt],
            Owner::Link(_) | Owner::UrlMacro(_) | Owner::Mailto(_) => &[Title, Id, Roles, Options],
            Owner::CrossReference(_) => &[Id, Roles, Options, Field::XrefStyle],
            Owner::IndexTerm(_) => &[Id, Roles, Options, Field::Terms, Field::See, Field::SeeAlso],
        }
    }

    fn field(self, name: &str) -> Option<Field> {
        let field = Field::from_name(name)?;
        self.fields().contains(&field).then_some(field)
    }

    fn field_value(self, field: Field) -> Option<AttributeValueRef<'doc>> {
        match field {
            Field::Title => self.title().map(AttributeValueRef::Content),
            Field::Id => self.id().map(|id| AttributeValueRef::Text(id.as_str())),
            Field::Roles => {
                let tokens = self.roles();
                tokens
                    .is_present()
                    .then_some(AttributeValueRef::Tokens(tokens))
            }
            Field::Options => {
                let tokens = self.options();
                tokens
                    .is_present()
                    .then_some(AttributeValueRef::Tokens(tokens))
            }
            Field::Style => self.style().map(AttributeValueRef::Text),
            Field::Alt => self.alt().map(AttributeValueRef::Content),
            Field::Attribution => self
                .metadata()
                .and_then(|metadata| metadata.attribution.as_ref())
                .map(|content| AttributeValueRef::Content(ContentRef::from(content))),
            Field::CiteTitle => self
                .metadata()
                .and_then(|metadata| metadata.citetitle.as_ref())
                .map(|content| AttributeValueRef::Content(ContentRef::from(content))),
            Field::Caption => self
                .metadata()
                .and_then(BlockMetadata::caption_content)
                .map(|content| AttributeValueRef::Content(ContentRef::from(content))),
            Field::Reftext => self
                .metadata()
                .and_then(|metadata| metadata.reftext.as_ref())
                .map(|content| AttributeValueRef::Content(ContentRef::from(content))),
            Field::Substitutions => self
                .metadata()
                .and_then(|metadata| metadata.substitutions.as_ref())
                .map(|spec| AttributeValueRef::Substitutions(SubstitutionSpecRef::from(spec))),
            Field::Terms => {
                if let Owner::IndexTerm(node) = self.owner {
                    Some(AttributeValueRef::ContentList(ContentListRef::index_terms(
                        node,
                    )))
                } else {
                    None
                }
            }
            Field::See | Field::SeeAlso => {
                if let Owner::IndexTerm(node) = self.owner {
                    match (&node.relationship, field) {
                        (Some(IndexTermRelationship::See { target }), Field::See) => Some(
                            AttributeValueRef::Content(ContentRef::new(target.inlines())),
                        ),
                        (Some(IndexTermRelationship::SeeAlso { targets }), Field::SeeAlso) => {
                            Some(AttributeValueRef::ContentList(ContentListRef::new(targets)))
                        }
                        _ => None,
                    }
                } else {
                    None
                }
            }
            Field::XrefStyle => {
                if let Owner::CrossReference(node) = self.owner {
                    node.xrefstyle
                        .attribute_value()
                        .map(AttributeValueRef::Text)
                } else {
                    None
                }
            }
        }
    }

    pub(super) fn metadata(self) -> Option<&'doc BlockMetadata<'doc>> {
        match self.owner {
            Owner::Block(block) => block.metadata,
            Owner::Section(section) => Some(&section.record().metadata),
            Owner::Raw(_)
            | Owner::Formatted(_)
            | Owner::InlineImage(_)
            | Owner::Icon(_)
            | Owner::CrossReference(_)
            | Owner::IndexTerm(_)
            | Owner::Link(_)
            | Owner::UrlMacro(_)
            | Owner::Mailto(_) => None,
        }
    }

    fn attribute_map(self) -> Option<&'doc ElementAttributes<'doc>> {
        if let Owner::IndexTerm(node) = self.owner {
            Some(node.attributes())
        } else if let Owner::CrossReference(node) = self.owner {
            Some(node.attributes())
        } else if let Owner::InlineImage(node) = self.owner {
            Some(node.attributes())
        } else if let Owner::Link(node) = self.owner {
            Some(node.attributes())
        } else if let Owner::UrlMacro(node) = self.owner {
            Some(node.attributes())
        } else if let Owner::Mailto(node) = self.owner {
            Some(node.attributes())
        } else if let Owner::Icon(node) = self.owner {
            Some(node.attributes())
        } else {
            self.metadata().map(|metadata| &metadata.attributes)
        }
    }

    pub(super) fn title(self) -> Option<ContentRef<'doc>> {
        match self.owner {
            Owner::Section(section) => section.title(),
            Owner::Block(block) => block.title.and_then(TitleSlot::content),
            Owner::Raw(_)
            | Owner::Formatted(_)
            | Owner::CrossReference(_)
            | Owner::IndexTerm(_) => None,
            Owner::InlineImage(node) => node.tooltip.as_ref().map(ContentRef::from),
            Owner::Icon(node) => node.tooltip.as_ref().map(ContentRef::from),
            Owner::Link(node) => node.tooltip.as_ref().map(ContentRef::from),
            Owner::UrlMacro(node) => node.tooltip.as_ref().map(ContentRef::from),
            Owner::Mailto(node) => node.tooltip.as_ref().map(ContentRef::from),
        }
    }

    fn alt(self) -> Option<ContentRef<'doc>> {
        if let Owner::Block(BlockOwner {
            shape: BlockShape::Image(node),
            ..
        }) = self.owner
        {
            node.alt.as_ref().map(ContentRef::from)
        } else if let Owner::InlineImage(node) = self.owner {
            node.alt.as_ref().map(ContentRef::from)
        } else if let Owner::Icon(node) = self.owner {
            node.alt.as_ref().map(ContentRef::from)
        } else {
            None
        }
    }

    pub(super) fn id(self) -> Option<ElementIdRef<'doc>> {
        match self.owner {
            Owner::Block(block) => block.id(),
            Owner::Section(section) => {
                let node = section.record();
                node.metadata
                    .heading_anchor()
                    .map(ElementIdRef::from)
                    .or_else(|| {
                        node.id.as_deref().map(|id| {
                            ElementIdRef::without_location(
                                id,
                                if node.id_generated {
                                    IdOrigin::Generated
                                } else {
                                    IdOrigin::Explicit
                                },
                            )
                        })
                    })
            }
            Owner::Raw(node) => node
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.id.as_deref())
                .map(ElementIdRef::from),
            Owner::Formatted(node) => node.id().map(ElementIdRef::from),
            Owner::InlineImage(node) => node.metadata.id.as_deref().map(ElementIdRef::from),
            Owner::Icon(node) => node.metadata.id.as_deref().map(ElementIdRef::from),
            Owner::CrossReference(node) => node.metadata.id.as_deref().map(ElementIdRef::from),
            Owner::IndexTerm(node) => node.metadata.id.as_deref().map(ElementIdRef::from),
            Owner::Link(node) => node.metadata.id.as_deref().map(ElementIdRef::from),
            Owner::UrlMacro(node) => node.metadata.id.as_deref().map(ElementIdRef::from),
            Owner::Mailto(node) => node.metadata.id.as_deref().map(ElementIdRef::from),
        }
    }

    pub(super) fn primary_anchor(self) -> Option<AnchorRef<'doc>> {
        if let Owner::Block(block) = self.owner {
            block.primary_anchor()
        } else if let Owner::Section(section) = self.owner {
            BlockOwner::section(section).primary_anchor()
        } else {
            None
        }
    }

    pub(super) fn anchors(self) -> impl Iterator<Item = AnchorRef<'doc>> + Send + Sync + 'doc {
        let (id, anchors) = if let Owner::Block(BlockOwner {
            shape: BlockShape::ThematicBreak(node),
            ..
        }) = self.owner
        {
            (None, node.anchors.as_slice())
        } else if let Some(metadata) = self.metadata() {
            (metadata.id.as_deref(), metadata.anchors.as_slice())
        } else {
            (None, &[][..])
        };
        id.into_iter().chain(anchors).map(AnchorRef::from)
    }

    pub(super) fn roles(self) -> TokensRef<'doc> {
        match self.owner {
            Owner::Section(section) => TokensRef::new(Some(&section.record().metadata.roles)),
            Owner::Block(block) => TokensRef::new(block.metadata.map(|metadata| &metadata.roles)),
            Owner::Raw(node) => {
                TokensRef::new(node.metadata.as_ref().map(|metadata| &metadata.roles))
            }
            Owner::Formatted(node) => TokensRef::from_text(node.role().map(AsRef::as_ref)),
            Owner::InlineImage(node) => TokensRef::new(Some(&node.metadata.roles)),
            Owner::Icon(node) => TokensRef::new(Some(&node.metadata.roles)),
            Owner::CrossReference(node) => TokensRef::new(Some(&node.metadata.roles)),
            Owner::IndexTerm(node) => TokensRef::new(Some(&node.metadata.roles)),
            Owner::Link(node) => TokensRef::new(Some(&node.metadata.roles)),
            Owner::UrlMacro(node) => TokensRef::new(Some(&node.metadata.roles)),
            Owner::Mailto(node) => TokensRef::new(Some(&node.metadata.roles)),
        }
    }

    pub(super) fn options(self) -> TokensRef<'doc> {
        let options = if let Owner::IndexTerm(node) = self.owner {
            Some(node.options())
        } else if let Owner::CrossReference(node) = self.owner {
            Some(node.options())
        } else if let Owner::InlineImage(node) = self.owner {
            Some(node.options())
        } else if let Owner::Link(node) = self.owner {
            Some(node.options())
        } else if let Owner::UrlMacro(node) = self.owner {
            Some(node.options())
        } else if let Owner::Mailto(node) = self.owner {
            Some(node.options())
        } else if let Owner::Icon(node) = self.owner {
            Some(node.options())
        } else {
            self.metadata().map(|metadata| &metadata.options)
        };
        TokensRef::new(options)
    }

    pub(super) fn style(self) -> Option<&'doc str> {
        self.metadata()
            .and_then(|metadata| metadata.style.as_deref())
    }
}

impl<'doc> BlockOwner<'doc> {
    // Headers and sections expose the same fields and primary anchor.
    fn section(section: super::SectionRef<'doc>) -> Self {
        let record = section.record();
        Self {
            metadata: Some(&record.metadata),
            title: Some(&record.title),
            shape: BlockShape::Header,
        }
    }

    fn fields(self) -> &'static [Field] {
        use Field::{
            Alt, Attribution, Caption, CiteTitle, Id, Options, Reftext, Roles, Style,
            Substitutions, Title,
        };
        match self.shape {
            BlockShape::ThematicBreak(_) => &[Title, Id],
            BlockShape::Image(_) => &[
                Title,
                Id,
                Roles,
                Options,
                Style,
                Alt,
                Attribution,
                CiteTitle,
                Caption,
                Reftext,
                Substitutions,
            ],
            BlockShape::Common | BlockShape::Header | BlockShape::DiscreteHeading(_) => {
                match self.title {
                    Some(_) => &[
                        Title,
                        Id,
                        Roles,
                        Options,
                        Style,
                        Attribution,
                        CiteTitle,
                        Caption,
                        Reftext,
                        Substitutions,
                    ],
                    // Without a title slot, `title` stays an ordinary map entry.
                    None => &[
                        Id,
                        Roles,
                        Options,
                        Style,
                        Attribution,
                        CiteTitle,
                        Caption,
                        Reftext,
                        Substitutions,
                    ],
                }
            }
        }
    }

    fn id(self) -> Option<ElementIdRef<'doc>> {
        match self.shape {
            BlockShape::Common | BlockShape::Image(_) => {
                self.metadata?.id_anchor().map(ElementIdRef::from)
            }
            BlockShape::Header => self.metadata?.heading_anchor().map(ElementIdRef::from),
            BlockShape::DiscreteHeading(node) => node
                .metadata
                .id_anchor()
                .map(ElementIdRef::from)
                .or_else(|| {
                    // The parser assigns only generated IDs to discrete headings.
                    node.id
                        .as_deref()
                        .map(|id| ElementIdRef::without_location(id, IdOrigin::Generated))
                }),
            BlockShape::ThematicBreak(node) => node.primary_anchor().map(ElementIdRef::from),
        }
    }

    fn primary_anchor(self) -> Option<AnchorRef<'doc>> {
        match self.shape {
            BlockShape::ThematicBreak(node) => node.primary_anchor().map(AnchorRef::from),
            BlockShape::Header => self.metadata?.heading_anchor().map(AnchorRef::from),
            BlockShape::Common | BlockShape::Image(_) | BlockShape::DiscreteHeading(_) => {
                self.metadata?.id_anchor().map(AnchorRef::from)
            }
        }
    }
}

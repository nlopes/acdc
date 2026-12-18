use crate::{
    ListItem, ListItemCheckedStatus,
    ast::{AnchorRef, CalloutMarkerRef},
    storage::{Item, RowStore, Rows},
};

use super::{
    BlockRef, Blocks, CalloutListRef, ContentRef, DescriptionListRef, LocationRef, OrderedListRef,
    PackedBlocks, UnorderedListRef,
};

/// An ordered or unordered list item.
#[derive(Clone, Copy, Debug)]
pub struct ListItemRef<'doc> {
    node: ItemSource<'doc>,
}

#[derive(Clone, Copy, Debug)]
enum ItemSource<'doc> {
    Stored(&'doc ListItem<'doc>),
    Packed(&'doc RowStore<'doc>, &'doc Item),
}

#[derive(Clone, Debug)]
pub(in crate::ast) enum Items<'doc> {
    Stored(std::slice::Iter<'doc, ListItem<'doc>>),
    Packed(&'doc RowStore<'doc>, std::slice::Iter<'doc, Item>),
}

impl<'doc> Iterator for Items<'doc> {
    type Item = ListItemRef<'doc>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let node = match self {
            Self::Stored(iter) => ItemSource::Stored(iter.next()?),
            Self::Packed(store, iter) => ItemSource::Packed(store, iter.next()?),
        };
        Some(ListItemRef { node })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Stored(iter) => iter.size_hint(),
            Self::Packed(_, iter) => iter.size_hint(),
        }
    }
}

impl ExactSizeIterator for Items<'_> {}

pub(super) struct StoredItems<'doc>(pub(super) &'doc RowStore<'doc>, pub(super) Rows);

impl serde::Serialize for StoredItems<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let items = self.0.items(self.1);
        serializer.collect_seq(items.iter().map(|item| StoredItem(self.0, item)))
    }
}

struct StoredItem<'doc>(&'doc RowStore<'doc>, &'doc Item);

impl serde::Serialize for StoredItem<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let item = ListItemRef {
            node: ItemSource::Packed(self.0, self.1),
        };
        item.shell().serialize_principal(
            serializer,
            &item.principal(),
            PackedBlocks {
                store: self.0,
                rows: self.1.attached(self.0),
            }
            .nonempty(),
        )
    }
}

node_ref!(
    DescriptionListItemRef<'doc>,
    crate::DescriptionListItem<'doc>,
    "An ordered term group and its optional shared definition."
);
node_ref!(
    DescriptionListTermRef<'doc>,
    crate::DescriptionListTerm<'doc>,
    "One term in a description-list group."
);
node_ref!(
    DescriptionListDefinitionRef<'doc>,
    crate::DescriptionListDefinition<'doc>,
    "The definition shared by a description-list group's terms."
);
node_ref!(
    CalloutListItemRef<'doc>,
    crate::CalloutListItem<'doc>,
    "A callout explanation."
);

macro_rules! list_reads {
    ($($name:ident, $item:ident);+ $(;)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// Items in their retained order.
                /// Clones keep independent positions over the same items.
                pub fn items(self) -> impl Iterator<Item = $item<'doc>> + Clone + Send + Sync + 'doc {
                    self.node.items.iter().map($item::from)
                }
            }
        )+
    };
}

list_reads!(
    DescriptionListRef, DescriptionListItemRef;
    CalloutListRef, CalloutListItemRef;
);

macro_rules! marked_list {
    ($($name:ident, $owner:ident);+ $(;)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// Items in their retained order. Clones have independent positions.
                pub fn items(self) -> impl Iterator<Item=ListItemRef<'doc>> + Clone + Send + Sync + 'doc {
                    self.item_iter()
                }

                pub(in crate::ast) fn item_iter(self) -> Items<'doc> {
                    match self.packed {
                        None => Items::Stored(self.node.items.iter()),
                        Some(p) => Items::Packed(p.store, p.store.items(p.rows).iter()),
                    }
                }

                pub(super) fn model(self) -> crate::$owner<'doc> {
                    let mut list = self.node.clone();
                    if self.packed.is_some() {
                        list.items = self.items().map(|item| {
                            let mut model = item.shell();
                            model.principal = item.principal().into();
                            model.blocks = item.blocks().map(crate::Block::from).collect();
                            model
                        }).collect();
                    }
                    list
                }

                /// The retained list marker, without rendered numbering.
                #[must_use]
                pub fn marker(self) -> &'doc str {
                    &self.node.marker
                }
            }
        )+
    };
}

marked_list!(UnorderedListRef, UnorderedList; OrderedListRef, OrderedList);

macro_rules! principal_item {
    ($($name:ident, $owner:ident);+ $(;)?) => {
        $(
            impl<'doc> $name<'doc> {
                /// Inline content after the marker, excluding attached blocks.
                #[must_use]
                pub fn principal(self) -> ContentRef<'doc> {
                    ContentRef::new(self.node.principal.inlines())
                }

                /// Blocks attached by nesting or continuation, in content order.
                pub fn blocks(self) -> impl Iterator<Item = BlockRef<'doc>> + Send + Sync + 'doc {
                    self.node.blocks.iter().map(BlockRef::from)
                }
            }

            impl<'doc> From<&'doc crate::$owner<'doc>> for $name<'doc> {
                fn from(owner: &'doc crate::$owner<'doc>) -> Self {
                    Self::new(owner)
                }
            }
        )+
    };
}

principal_item!(CalloutListItemRef, CalloutListItem);

impl<'doc> From<&'doc ListItem<'doc>> for ListItemRef<'doc> {
    fn from(item: &'doc ListItem<'doc>) -> Self {
        Self {
            node: ItemSource::Stored(item),
        }
    }
}

impl<'doc> ListItemRef<'doc> {
    fn shell(self) -> ListItem<'doc> {
        ListItem {
            level: self.level(),
            marker: self.marker().into(),
            checked: self.checked(),
            principal: crate::Content::default(),
            blocks: Vec::new(),
            location: self.location().into(),
        }
    }

    /// The source span of this node.
    #[must_use]
    pub fn location(self) -> LocationRef<'doc> {
        match self.node {
            ItemSource::Stored(node) => LocationRef::new(&node.location),
            ItemSource::Packed(store, node) => LocationRef::indexed(&store.lines, node.span),
        }
    }

    /// Inline content after the marker, excluding attached blocks.
    #[must_use]
    #[inline]
    pub fn principal(self) -> ContentRef<'doc> {
        match self.node {
            ItemSource::Stored(node) => ContentRef::new(node.principal.inlines()),
            ItemSource::Packed(store, node) => store.item_tokens(node).map_or_else(
                || ContentRef::packed(store, node.principal(store)),
                ContentRef::short,
            ),
        }
    }

    pub(in crate::ast) fn attached(self) -> Blocks<'doc> {
        match self.node {
            ItemSource::Stored(node) => Blocks::Stored(node.blocks.iter()),
            ItemSource::Packed(store, item) => Blocks::new(
                &[],
                Some(PackedBlocks {
                    store,
                    rows: item.attached(store),
                }),
            ),
        }
    }

    /// Blocks attached by nesting or continuation, in content order.
    pub fn blocks(self) -> impl Iterator<Item = BlockRef<'doc>> + Send + Sync + 'doc {
        self.attached()
    }

    /// The item's retained nesting level.
    #[must_use]
    pub fn level(self) -> u8 {
        match self.node {
            ItemSource::Stored(node) => node.level,
            ItemSource::Packed(_, node) => node.level,
        }
    }

    /// The item's retained marker, without rendered numbering.
    #[must_use]
    pub fn marker(self) -> &'doc str {
        match self.node {
            ItemSource::Stored(node) => &node.marker,
            ItemSource::Packed(store, node) => store.marker(node),
        }
    }

    /// Checklist state; `None` distinguishes an ordinary item from an unchecked one.
    #[must_use]
    pub fn checked(self) -> Option<ListItemCheckedStatus> {
        match self.node {
            ItemSource::Stored(node) => node.checked,
            ItemSource::Packed(_, node) => node.checked,
        }
    }
}

impl<'doc> DescriptionListItemRef<'doc> {
    /// Terms in retained order, each with its own content and identity.
    pub fn terms(
        self,
    ) -> impl DoubleEndedIterator<Item = DescriptionListTermRef<'doc>>
    + ExactSizeIterator
    + Clone
    + Send
    + Sync
    + 'doc {
        self.node.terms.iter().map(DescriptionListTermRef::from)
    }

    /// The shared definition; absence differs from a present empty definition.
    #[must_use]
    pub fn definition(self) -> Option<DescriptionListDefinitionRef<'doc>> {
        self.node
            .definition
            .as_ref()
            .map(DescriptionListDefinitionRef::from)
    }
}

impl<'doc> DescriptionListTermRef<'doc> {
    /// The term's content, excluding its delimiter.
    #[must_use]
    pub fn content(self) -> ContentRef<'doc> {
        ContentRef::new(self.node.content.inlines())
    }

    /// The retained delimiter, such as `::` or `;;`.
    #[must_use]
    pub fn delimiter(self) -> &'doc str {
        &self.node.delimiter
    }

    /// The delimiter's original source span, if retained.
    #[must_use]
    pub fn delimiter_location(self) -> Option<LocationRef<'doc>> {
        self.node.delimiter_location.as_ref().map(LocationRef::from)
    }

    /// Term anchors in their retained order.
    pub fn anchors(self) -> impl Iterator<Item = AnchorRef<'doc>> + Send + Sync + 'doc {
        self.node.anchors.iter().map(AnchorRef::from)
    }
}

impl<'doc> DescriptionListDefinitionRef<'doc> {
    /// The principal, preserving absent versus authored empty content.
    #[must_use]
    pub fn principal(self) -> Option<ContentRef<'doc>> {
        self.node.principal.as_ref().map(ContentRef::from)
    }

    /// Attached definition blocks in content order.
    pub fn blocks(self) -> impl Iterator<Item = BlockRef<'doc>> + Send + Sync + 'doc {
        self.node.blocks.iter().map(BlockRef::from)
    }
}

impl<'doc> From<&'doc crate::DescriptionListItem<'doc>> for DescriptionListItemRef<'doc> {
    fn from(owner: &'doc crate::DescriptionListItem<'doc>) -> Self {
        Self::new(owner)
    }
}

impl<'doc> From<&'doc crate::DescriptionListTerm<'doc>> for DescriptionListTermRef<'doc> {
    fn from(owner: &'doc crate::DescriptionListTerm<'doc>) -> Self {
        Self::new(owner)
    }
}

impl<'doc> From<&'doc crate::DescriptionListDefinition<'doc>>
    for DescriptionListDefinitionRef<'doc>
{
    fn from(owner: &'doc crate::DescriptionListDefinition<'doc>) -> Self {
        Self::new(owner)
    }
}

impl<'doc> CalloutListItemRef<'doc> {
    /// The explanation's callout marker and resolved number.
    #[must_use]
    pub fn callout(self) -> CalloutMarkerRef<'doc> {
        CalloutMarkerRef::from(&self.node.callout)
    }
}

use crate::ast::ContentRef;

use super::{ButtonRef, KeyboardShortcutRef, MenuPathRef};

impl<'doc> ButtonRef<'doc> {
    /// The parsed label, including an empty label.
    #[must_use]
    pub fn label(self) -> ContentRef<'doc> {
        ContentRef::from(&self.node.label)
    }
}

impl<'doc> KeyboardShortcutRef<'doc> {
    /// Key labels in sequence order, including empty labels.
    pub fn keys(self) -> impl Iterator<Item = ContentRef<'doc>> + Send + Sync + 'doc {
        self.node.keys.iter().map(ContentRef::from)
    }
}

impl<'doc> MenuPathRef<'doc> {
    /// The parsed menu name before the item sequence.
    #[must_use]
    pub fn target(self) -> ContentRef<'doc> {
        ContentRef::from(&self.node.target)
    }

    /// Item labels in menu-path order, including empty labels.
    pub fn items(self) -> impl Iterator<Item = ContentRef<'doc>> + Send + Sync + 'doc {
        self.node.items.iter().map(ContentRef::from)
    }
}

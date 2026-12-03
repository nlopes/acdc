use crate::StemNotation;

use super::StemRef;

impl<'doc> StemRef<'doc> {
    /// The protected formula text, without rendering or further substitutions.
    #[must_use]
    pub fn text(self) -> &'doc str {
        &self.node.content
    }

    /// The formula's resolved notation, as for a STEM block.
    #[must_use]
    pub fn notation(self) -> StemNotation {
        self.node.notation
    }
}

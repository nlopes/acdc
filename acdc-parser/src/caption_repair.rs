use std::{borrow::Cow, collections::HashMap, convert::Infallible};

use crate::{
    Anchor, BlockMetadata, Caption, CaptionKind, Content, Document, Header, Location, RebuildError,
    Section, TitleSlot,
    ast::{CaptionRef, DocumentRef, StructuralRef},
    grammar::reference_walk::{self, ReferenceVisitor},
};

#[derive(Default)]
struct Captions<'a> {
    entries: HashMap<Cow<'a, str>, Option<Caption<'a>>>,
}

impl<'a> ReferenceVisitor<'a> for Captions<'a> {
    type Error = Infallible;

    fn header(&mut self, header: &Header<'a>) -> Result<(), Self::Error> {
        if let Some(anchor) = header.metadata.heading_anchor() {
            self.entries.entry(anchor.id.clone()).or_insert(None);
        }
        Ok(())
    }

    fn section(&mut self, section: &mut Section<'a>, _record_toc: bool) -> Result<(), Self::Error> {
        if let Some(id) = Section::explicit_id(&section.metadata).or(section.id.as_ref()) {
            self.entries.entry(id.clone()).or_insert(None);
        }
        Ok(())
    }

    fn anchor(
        &mut self,
        anchor: &Anchor<'a>,
        _label: Option<&Content<'a>>,
        _metadata: Option<&BlockMetadata<'a>>,
        _title: Option<TitleSlot<'a>>,
        caption: Option<Caption<'a>>,
    ) -> Result<(), Self::Error> {
        self.entries.entry(anchor.id.clone()).or_insert(caption);
        Ok(())
    }

    fn untitled(&mut self, id: &Cow<'a, str>, _location: &Location) -> Result<(), Self::Error> {
        self.entries.entry(id.clone()).or_insert(None);
        Ok(())
    }
}

impl Document<'_> {
    /// Check that no stored numbered caption names a category that no longer fits
    /// its block, so [`Self::refresh_captions`] never counts a block under the wrong
    /// counter. A block without a caption is fine: it stays unnumbered.
    pub(crate) fn validate_caption_context(&self) -> Result<(), RebuildError> {
        let read = DocumentRef::from(self);
        for node in read.descendants() {
            let StructuralRef::Block(block) = node else {
                continue;
            };
            let stored = block
                .attributes()
                .and_then(|attributes| CaptionRef::resolve(attributes, read.attributes(), None));
            if let Some(CaptionRef::Numbered { kind, .. }) = stored
                && CaptionKind::for_block(block) != Some(kind)
            {
                return Err(RebuildError::IncompatibleCaption {
                    location: Box::new(Location::from(block.location())),
                });
            }
        }
        Ok(())
    }

    /// Renumber prepared captions and refresh caption snapshots in existing references.
    /// Custom, empty and disabled prefixes keep their declaration-time values, and a
    /// block without a caption stays unnumbered.
    ///
    /// Only caption fields change. A removed target or a block without a caption
    /// leaves no caption snapshot, and aliases receive their canonical target's
    /// caption. Run it after reference repair, once
    /// [`Self::validate_caption_context`] succeeds.
    pub(crate) fn refresh_captions(&mut self) {
        self.renumber_captions();
        let mut captions = Captions::default();
        if let Some(header) = &self.header {
            reference_walk::header(&mut captions, header).unwrap_or_else(|never| match never {});
        }
        reference_walk::blocks(&mut captions, &mut self.blocks, true)
            .unwrap_or_else(|never| match never {});
        for reference in self.references.values_mut() {
            reference.caption = captions.entries.get(&*reference.target).cloned().flatten();
        }
    }
}

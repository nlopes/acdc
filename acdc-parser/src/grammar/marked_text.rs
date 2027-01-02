use crate::{ElementId, Error, InlineNode, Location};

use super::location_mapping::LocationMappingContext;

/// Shared access and source-location mapping for formatted inline nodes.
pub(super) trait MarkedText<'a>: Sized {
    /// The type of content this formatted node contains (typically Vec<`InlineNode`<'a>>)
    type Content: LocationMappable<'a>;

    /// Get the optional cross-reference ID.
    fn id(&self) -> Option<&ElementId<'a>>;

    fn id_mut(&mut self) -> Option<&mut ElementId<'a>>;

    /// Get an immutable reference to the location
    fn location(&self) -> &Location;

    /// The node's inline content.
    fn content(&self) -> &[InlineNode<'a>];

    /// Get a mutable reference to the location
    fn location_mut(&mut self) -> &mut Location;

    /// Get a mutable reference to the content
    fn content_mut(&mut self) -> &mut Self::Content;

    /// Map the node and its content to source coordinates.
    fn map_locations(&mut self, ctx: &LocationMappingContext<'_, 'a>) -> Result<(), Error> {
        // A preceding empty reference has no part in the opening marker.
        let mapped_outer = ctx.map_token_location(self.location())?;
        let extended_location = super::location_mapping::extend_attribute_location_if_needed(
            ctx.state,
            ctx.processed,
            mapped_outer,
        );
        *self.location_mut() = extended_location;

        if let Some(id) = self.id_mut() {
            id.location = ctx.map_location(&id.location)?;
        }
        self.content_mut().map_locations_with(ctx)?;

        Ok(())
    }
}

/// Formatted content whose locations can be mapped back to source.
pub(super) trait LocationMappable<'a> {
    /// Map this content using the source context.
    fn map_locations_with(&mut self, ctx: &LocationMappingContext<'_, 'a>) -> Result<(), Error>;
}

/// Implementation for Vec<`InlineNode`<'a>> - the most common content type
impl<'a> LocationMappable<'a> for Vec<InlineNode<'a>> {
    fn map_locations_with(&mut self, ctx: &LocationMappingContext<'_, 'a>) -> Result<(), Error> {
        *self = super::location_mapping::map_inner_content_locations(std::mem::take(self), ctx)?;
        Ok(())
    }
}

impl<'a> MarkedText<'a> for crate::Formatted<'a> {
    type Content = Vec<InlineNode<'a>>;

    fn id(&self) -> Option<&ElementId<'a>> {
        self.id()
    }

    fn id_mut(&mut self) -> Option<&mut ElementId<'a>> {
        self.id_mut()
    }

    fn location(&self) -> &Location {
        &self.location
    }

    fn content(&self) -> &[InlineNode<'a>] {
        self.content.inlines()
    }

    fn location_mut(&mut self) -> &mut Location {
        &mut self.location
    }

    fn content_mut(&mut self) -> &mut Self::Content {
        self.content.inlines_mut()
    }
}

pub(super) fn map_marked_text_locations<'a>(
    inline: &mut InlineNode<'a>,
    ctx: &LocationMappingContext<'_, 'a>,
) -> Result<(), Error> {
    match inline {
        InlineNode::Formatted(node) => {
            if let Some(role) = node
                .role()
                .and_then(|role| ctx.restore_passthrough_text(role))
            {
                node.replace_role(role);
            }
            if let Some(id) = node.id_mut()
                && let Some(restored) = ctx.restore_passthrough_text(&id.id)
            {
                id.id = restored.into();
            }
            node.map_locations(ctx)
        }
        InlineNode::Autolink(_)
        | InlineNode::Button(_)
        | InlineNode::CrossReference(_)
        | InlineNode::Footnote(_)
        | InlineNode::Icon(_)
        | InlineNode::Image(_)
        | InlineNode::IndexTerm(_)
        | InlineNode::KeyboardShortcut(_)
        | InlineNode::Link(_)
        | InlineNode::Mailto(_)
        | InlineNode::MenuPath(_)
        | InlineNode::Passthrough(_)
        | InlineNode::Stem(_)
        | InlineNode::UrlMacro(_)
        | InlineNode::Raw(_)
        | InlineNode::Extension(_)
        | InlineNode::Plain(_)
        | InlineNode::Verbatim(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Anchor(_)
        | InlineNode::Callout(_)
        | InlineNode::StandaloneCurvedApostrophe(_)
        | InlineNode::Symbol(_)
        | InlineNode::CharacterReference(_) => Ok(()),
    }
}

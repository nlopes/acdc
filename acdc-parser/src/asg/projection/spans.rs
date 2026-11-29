use crate::{FormatKind, Formatted, FormattingForm, InlineNode};

use super::{Error, InlineContext, Node, Profile, node, pointer, project_inlines, unsupported};

pub(super) fn project(
    value: &InlineNode<'_>,
    path: &str,
    settings: InlineContext,
) -> Result<Node, Error> {
    match value {
        InlineNode::Formatted(span) => {
            let (name, quotes) = match span.kind {
                FormatKind::Bold => ("strong", None),
                FormatKind::Italic => ("emphasis", None),
                FormatKind::Monospace => ("code", None),
                FormatKind::Highlight => ("mark", None),
                FormatKind::Subscript => ("subscript", None),
                FormatKind::Superscript => ("superscript", None),
                FormatKind::DoubleQuoted => ("quotation", Some(["“", "”"])),
                FormatKind::SingleQuoted => ("quotation", Some(["‘", "’"])),
            };
            let result = span_node(name, span, path, settings)?;
            Ok(match quotes {
                Some(quotes) => quotation(result, quotes),
                None => result,
            })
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
        | InlineNode::Extension(_)
        | InlineNode::Plain(_)
        | InlineNode::Verbatim(_)
        | InlineNode::Symbol(_)
        | InlineNode::CharacterReference(_)
        | InlineNode::StandaloneCurvedApostrophe(_)
        | InlineNode::Raw(_)
        | InlineNode::LineBreak(_)
        | InlineNode::Anchor(_)
        | InlineNode::Callout(_) => Err(unsupported(path, "expected a supported inline span")),
    }
}

fn quotation(mut result: Node, quotes: [&str; 2]) -> Node {
    result.insert("quotes".into(), serde_json::json!(quotes));
    result
}

fn span_node(
    name: &str,
    span: &Formatted<'_>,
    path: &str,
    settings: InlineContext,
) -> Result<Node, Error> {
    let Formatted {
        kind: _,
        role,
        id,
        form,
        content,
        location: _,
    } = span;
    let id = id.as_ref();
    for (present, property) in [(id.is_some(), "id"), (role.is_some(), "role")] {
        if settings.profile == Profile::Upstream && present {
            return Err(unsupported(
                &pointer(path, property),
                "upstream inline spans have no identity or role fields",
            ));
        }
    }
    let mut result = node("span", "inline");
    let variant = if name == "mark" && (id.is_some() || role.is_some()) {
        "generic"
    } else {
        name
    };
    result.insert("variant".into(), variant.into());
    if let Some(id) = id {
        result.insert("id".into(), id.id.clone().into());
    }
    if let Some(role) = role {
        let roles: Vec<_> = crate::model::split_tokens(role).collect();
        result.insert("metadata".into(), serde_json::json!({"roles": roles}));
    }
    result.insert(
        "form".into(),
        match form {
            FormattingForm::Constrained => "constrained",
            FormattingForm::Unconstrained => "unconstrained",
        }
        .into(),
    );
    result.insert(
        "inlines".into(),
        project_inlines(content.as_inlines(), &pointer(path, "inlines"), settings)?,
    );
    Ok(result)
}

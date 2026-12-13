use crate::{FormatKind, FormattingForm, ast::FormattedRef};

use super::{Error, InlineContext, Node, node, pointer, project_inlines, unsupported};

pub(super) fn project(
    span: FormattedRef<'_>,
    path: &str,
    settings: InlineContext,
) -> Result<Node, Error> {
    let (variant, quotes) = match span.kind() {
        FormatKind::Bold => ("strong", None),
        FormatKind::Italic => ("emphasis", None),
        FormatKind::Monospace => ("code", None),
        FormatKind::Highlight if span.is_marked() => ("mark", None),
        FormatKind::Highlight => ("generic", None),
        _ if settings.profile.is_upstream() => {
            return Err(unsupported(
                path,
                "this inline form has no supported upstream mapping",
            ));
        }
        FormatKind::Subscript => ("subscript", None),
        FormatKind::Superscript => ("superscript", None),
        FormatKind::DoubleQuoted => ("quotation", Some(["“", "”"])),
        FormatKind::SingleQuoted => ("quotation", Some(["‘", "’"])),
    };

    let id = span.id();
    let roles = span.roles();
    for (present, property) in [(id.is_some(), "id"), (roles.is_present(), "role")] {
        if settings.profile.is_upstream() && present {
            return Err(unsupported(
                &pointer(path, property),
                "upstream inline spans have no identity or role fields",
            ));
        }
    }

    let mut result = node("span", "inline");
    result.insert("variant".into(), variant.into());
    if let Some(id) = id {
        result.insert("id".into(), id.as_str().into());
    }
    if roles.is_present() {
        let metadata = Node::from_iter([("roles".into(), roles.iter().collect())]);
        result.insert("metadata".into(), metadata.into());
    }
    result.insert(
        "form".into(),
        match span.form() {
            FormattingForm::Constrained => "constrained",
            FormattingForm::Unconstrained => "unconstrained",
        }
        .into(),
    );
    result.insert(
        "inlines".into(),
        project_inlines(
            &span.content().as_inlines(),
            &pointer(path, "inlines"),
            settings,
        )?,
    );
    if let Some(quotes) = quotes {
        result.insert("quotes".into(), serde_json::json!(quotes));
    }
    Ok(result)
}

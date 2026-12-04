//! Go-to-definition: navigate from xrefs to anchors

use std::collections::HashMap;

use acdc_parser::{
    Location,
    ast::{CrossReferenceRef, DocumentRef, InlineKind},
};
use tower_lsp_server::ls_types::{Position, Uri};

use crate::state::{DocumentState, Workspace, XrefTarget};

/// Index retained IDs for navigation, including IDs outside the reference catalog.
#[must_use]
pub(crate) fn collect_anchors(doc: DocumentRef<'_>) -> HashMap<String, Location> {
    super::identity::occurrences(doc)
        .map(|occurrence| (occurrence.id.to_owned(), occurrence.location))
        .collect()
}

/// Cross-references in retained content, excluding derived catalog copies.
pub(super) fn xref_occurrences(
    doc: DocumentRef<'_>,
) -> impl Iterator<Item = CrossReferenceRef<'_>> {
    doc.content_occurrences()
        .flat_map(|field| field.content().inlines())
        .filter_map(|inline| {
            if let InlineKind::CrossReference(xref) = inline.kind() {
                Some(xref)
            } else {
                None
            }
        })
}

/// Collect cross-reference targets and source spans for the workspace index.
#[must_use]
pub(crate) fn collect_xrefs(doc: DocumentRef<'_>) -> Vec<(String, Location)> {
    xref_occurrences(doc)
        .map(|xref| (xref.target().to_owned(), xref.location().into()))
        .collect()
}

/// Find definition at cursor position, with cross-file resolution
#[must_use]
pub(crate) fn find_definition_at_position(
    doc_state: &DocumentState,
    doc_uri: &Uri,
    workspace: &Workspace,
    position: Position,
) -> Option<(Uri, Location)> {
    let source_position = crate::convert::position_to_scalar_position(doc_state.text(), position)?;
    let ast_guard = doc_state.ast()?;
    let ast = ast_guard.document();
    tracing::info!(
        ?position,
        ?source_position,
        text_len = doc_state.text().len(),
        "find_definition_at_position"
    );

    // Check if cursor is on an xref
    if let Some((target, _)) =
        crate::capabilities::hover::find_xref_at_position(ast, &source_position)
    {
        tracing::info!(target, "found xref at source position");
        return resolve_xref_target(&target, doc_state, doc_uri, workspace);
    }

    // Check if cursor is on a link macro
    if let Some((target, _)) =
        crate::capabilities::hover::find_link_at_position(ast, &source_position)
    {
        return resolve_link_target(&target, doc_uri);
    }

    tracing::info!("no xref or link found at source position");
    None
}

/// Resolve an xref target to a definition location
fn resolve_xref_target(
    target: &str,
    doc_state: &DocumentState,
    doc_uri: &Uri,
    workspace: &Workspace,
) -> Option<(Uri, Location)> {
    let parsed = XrefTarget::parse(target);
    tracing::info!(
        ?target,
        file = ?parsed.file,
        anchor = ?parsed.anchor,
        "resolve_xref_target"
    );

    if let Some(file_path) = &parsed.file {
        // Try direct file + anchor resolution first
        if let Some(target_uri) = crate::convert::resolve_relative_uri(doc_uri, file_path) {
            tracing::info!(target_uri = target_uri.as_str(), "resolved xref file URI");
            if let Some(anchor_id) = &parsed.anchor {
                if let Some(target) = workspace.find_anchor_in_document(&target_uri, anchor_id) {
                    return Some(target);
                }
                tracing::info!(
                    anchor_id,
                    "anchor not found in document, falling through to global"
                );
                // File resolved but anchor not found — fall through to global search
            } else {
                // Cross-file without anchor — jump to file start
                let mut loc = Location::default();
                loc.start.line = 1;
                loc.start.column = 1;
                return Some((target_uri, loc));
            }
        } else {
            tracing::info!(
                doc_uri = doc_uri.as_str(),
                file_path,
                "resolve_relative_uri returned None"
            );
        }

        // Fallback: try global anchor index (handles URI mismatches, file not yet indexed)
        if let Some(anchor_id) = &parsed.anchor {
            let global = workspace.find_anchor_globally(anchor_id);
            tracing::info!(anchor_id, count = global.len(), "global anchor search");
            if let Some((uri, loc)) = global.into_iter().next() {
                return Some((uri, loc));
            }
        }

        return None;
    }

    // Local target
    if let Some(anchor_id) = &parsed.anchor {
        if let Some(loc) = doc_state.anchors.get(anchor_id) {
            return Some((
                crate::convert::source_uri(doc_uri, loc)?,
                loc.location.clone(),
            ));
        }
        let global = workspace.find_anchor_globally(anchor_id);
        if let Some((uri, loc)) = global.into_iter().next() {
            return Some((uri, loc));
        }
    }

    None
}

/// Resolve a link target to a definition location (file paths only)
fn resolve_link_target(target: &str, doc_uri: &Uri) -> Option<(Uri, Location)> {
    // Only resolve file paths, not full URLs
    if target.contains("://") {
        return None;
    }

    // Strip fragment if present
    let file_path = target.split('#').next()?;
    if file_path.is_empty() {
        return None;
    }

    let target_uri = crate::convert::resolve_relative_uri(doc_uri, file_path)?;
    let mut loc = Location::default();
    loc.start.line = 1;
    loc.start.column = 1;
    Some((target_uri, loc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        capabilities::media::collect_media_sources,
        state::{Workspace, document::OwnedSource},
    };
    use acdc_parser::{Error, Options, parse};
    use std::error::Error as StdError;

    #[test]
    fn test_collect_section_anchors() -> Result<(), Error> {
        let content = r"= Document

[[explicit-id]]
== Section With Explicit ID

Some content.

== Section With Generated ID

More content.
";
        let parsed = parse(content, &Options::default())?;
        let anchors = collect_anchors(parsed.document());

        // Should have both explicit and generated IDs
        assert!(anchors.contains_key("explicit-id"));
        assert!(anchors.contains_key("_section_with_generated_id"));
        Ok(())
    }

    #[test]
    fn test_collect_xrefs() -> Result<(), Error> {
        let content = r"= Document

== Section One

See xref:section-two[Section Two].

[[section-two]]
== Section Two

Content.
";
        let parsed = parse(content, &Options::default())?;
        let xrefs = collect_xrefs(parsed.document());

        assert_eq!(xrefs.len(), 1);
        let xref = xrefs.first();
        assert!(xref.is_some(), "expected at least one xref");
        assert_eq!(xref.map(|(t, _)| t.as_str()), Some("section-two"));
        Ok(())
    }

    #[test]
    fn test_cross_file_xref_definition() -> Result<(), Box<dyn StdError>> {
        let workspace = Workspace::new();
        let a_uri = "file:///project/a.adoc".parse::<Uri>()?;
        let file_uri = "file:///project/file.adoc".parse::<Uri>()?;

        // Use same content as real files
        let file_content = "= another doc\n\n== yay\n\nA thing\n";
        workspace.update_document(file_uri.clone(), file_content.to_string(), 1);

        let a_content =
            "= A document\n\n== Capitulo 1\n\nA coisa do xref:file.adoc#_yay[text] e parva.\n";
        workspace.update_document(a_uri.clone(), a_content.to_string(), 1);

        // Verify file.adoc has the _yay anchor
        let file_doc = workspace
            .get_document(&file_uri)
            .ok_or("file.adoc should be indexed")?;
        assert!(
            file_doc.anchors.contains_key("_yay"),
            "file.adoc should have _yay anchor, found: {:?}",
            file_doc.anchors.keys().collect::<Vec<_>>()
        );
        drop(file_doc);

        // Verify xrefs were collected in a.adoc
        let a_doc = workspace
            .get_document(&a_uri)
            .ok_or("a.adoc should be indexed")?;
        assert!(!a_doc.xrefs.is_empty(), "a.adoc should have xrefs");

        // Drop the AST guard before go-to-definition acquires it again.
        {
            let ast_guard = a_doc.ast().ok_or("a.adoc should have AST")?;
            let ast = ast_guard.document();
            let source_position =
                crate::convert::position_to_scalar_position(a_content, Position::new(4, 20))
                    .ok_or("source position")?;
            let found = crate::capabilities::hover::find_xref_at_position(ast, &source_position);
            assert!(
                found.is_some(),
                "xref should be findable at its source position"
            );
        }

        let position = tower_lsp_server::ls_types::Position {
            line: 4,       // 0-indexed: line 5 of the document
            character: 20, // middle of the xref
        };
        let result = find_definition_at_position(&a_doc, &a_uri, &workspace, position);
        let (uri, _loc) = result.ok_or("expected cross-file xref to resolve")?;
        assert_eq!(uri, file_uri);
        Ok(())
    }

    #[test]
    fn xref_macro_does_not_resolve_to_a_matching_local_title() -> Result<(), Box<dyn StdError>> {
        let workspace = Workspace::new();
        let source_uri = "file:///project/source.adoc".parse::<Uri>()?;
        let other_uri = "file:///project/Other.adoc".parse::<Uri>()?;
        workspace.update_document(other_uri.clone(), "= Other\n".to_string(), 1);

        let content = "See xref:Other.adoc[].\n\n== Other.adoc\n";
        workspace.update_document(source_uri.clone(), content.to_string(), 1);
        let doc = workspace
            .get_document(&source_uri)
            .ok_or("source document not found")?;
        let position = Position {
            line: 0,
            character: 10,
        };

        let (uri, location) = find_definition_at_position(&doc, &source_uri, &workspace, position)
            .ok_or("expected cross-file xref to resolve")?;
        assert_eq!(uri, other_uri);
        assert_eq!(location.start.line, 1);
        Ok(())
    }

    #[test]
    fn compat_mode_natural_xref_has_no_definition() -> Result<(), Box<dyn StdError>> {
        let workspace = Workspace::new();
        let uri = "file:///project/source.adoc".parse::<Uri>()?;
        let content = "= Document\n:compat-mode:\n\nNatural: <<Syntax Highlighting>>.\nExplicit: <<_syntax_highlighting>>.\n\n== Syntax Highlighting\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);
        let doc = workspace.get_document(&uri).ok_or("document not found")?;

        let natural = find_definition_at_position(
            &doc,
            &uri,
            &workspace,
            Position {
                line: 3,
                character: 12,
            },
        );
        assert!(
            natural.is_none(),
            "natural reference resolved to {natural:?}"
        );

        let (target_uri, location) = find_definition_at_position(
            &doc,
            &uri,
            &workspace,
            Position {
                line: 4,
                character: 12,
            },
        )
        .ok_or("explicit ID did not resolve")?;
        assert_eq!(target_uri, uri);
        assert_eq!(location.start.line, 7);
        Ok(())
    }

    #[test]
    fn named_section_reftext_controls_xref_definition() -> Result<(), Box<dyn StdError>> {
        let workspace = Workspace::new();
        let uri = "file:///project/source.adoc".parse::<Uri>()?;
        let content = "Named: <<Custom Label>>.\nTitle: <<Actual Title>>.\nExplicit: <<id>>.\n\n[#id,reftext=\"Custom Label\"]\n== Actual Title\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);
        let doc = workspace.get_document(&uri).ok_or("document not found")?;

        let (target_uri, location) = find_definition_at_position(
            &doc,
            &uri,
            &workspace,
            Position {
                line: 0,
                character: 12,
            },
        )
        .ok_or("named reftext did not resolve")?;
        assert_eq!(target_uri, uri);
        assert_eq!(location.start.line, 5);
        assert!(
            find_definition_at_position(
                &doc,
                &uri,
                &workspace,
                Position {
                    line: 1,
                    character: 12,
                },
            )
            .is_none()
        );
        assert!(
            find_definition_at_position(
                &doc,
                &uri,
                &workspace,
                Position {
                    line: 2,
                    character: 12,
                },
            )
            .is_some()
        );
        Ok(())
    }

    // SC-615
    /// A discrete heading before a section with the same title owns `_same`.
    /// Go-to-definition reaches whichever heading the parser registered for it.
    #[test]
    fn xref_definition_reaches_the_heading_registered_for_a_generated_id()
    -> Result<(), Box<dyn StdError>> {
        let workspace = Workspace::new();
        let uri = "file:///project/source.adoc".parse::<Uri>()?;
        let content = "= Document\n\nSee <<_same>>.\n\n[discrete]\n== Same\n\n== Same\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);
        let doc = workspace.get_document(&uri).ok_or("document not found")?;
        let registered = {
            let ast_guard = doc.ast().ok_or("document should have an AST")?;
            let reference = ast_guard
                .document()
                .references()
                .get("_same")
                .ok_or("_same should be registered")?;
            let location = Location::from(reference.location());
            location.start.line..=location.end.line
        };

        let (target_uri, location) = find_definition_at_position(
            &doc,
            &uri,
            &workspace,
            Position {
                line: 2,
                character: 7,
            },
        )
        .ok_or("_same has no definition")?;
        assert_eq!(target_uri, uri);
        assert!(
            registered.contains(&location.start.line),
            "_same resolved to line {}, registered on lines {registered:?}",
            location.start.line
        );
        Ok(())
    }

    #[test]
    fn passthroughs_are_restored_before_natural_xref_definition() -> Result<(), Box<dyn StdError>> {
        let workspace = Workspace::new();
        let uri = "file:///project/source.adoc".parse::<Uri>()?;
        let content = "See <<Pass raw Title>>.\n\n== Pass pass:[raw] Title\n";
        workspace.update_document(uri.clone(), content.to_string(), 1);
        let doc = workspace.get_document(&uri).ok_or("document not found")?;

        let (target_uri, location) = find_definition_at_position(
            &doc,
            &uri,
            &workspace,
            Position {
                line: 0,
                character: 8,
            },
        )
        .ok_or("passthrough title did not resolve")?;
        assert_eq!(target_uri, uri);
        assert_eq!(location.start.line, 3);
        Ok(())
    }

    #[test]
    fn test_collect_media_sources_block_image() -> Result<(), Error> {
        let content = "= Document\n\nimage::photo.png[Alt text]\n";
        let parsed = parse(content, &Options::default())?;
        let sources = collect_media_sources(parsed.document());

        assert_eq!(sources.len(), 1);
        assert!(sources.first().is_some_and(|(s, _)| {
            matches!(s, OwnedSource::Path(p) if p.display().to_string() == "photo.png")
        }));
        Ok(())
    }

    #[test]
    fn test_collect_media_sources_inline_image() -> Result<(), Error> {
        let content = "= Document\n\n== Section\n\nSee image:icon.png[] here.\n";
        let parsed = parse(content, &Options::default())?;
        let sources = collect_media_sources(parsed.document());

        assert_eq!(sources.len(), 1);
        assert!(sources.first().is_some_and(|(s, _)| {
            matches!(s, OwnedSource::Path(p) if p.display().to_string() == "icon.png")
        }));
        Ok(())
    }

    #[test]
    fn content_attributes_participate_in_definition_lookup() -> Result<(), Error> {
        let source = "[alt='image:nested.svg[] <<target>>']\nimage::outer.svg[]\n\nimage:other.svg[title=\"anchor:target[Target]\"]";
        let parsed = parse(source, &Options::default())?;
        let document = parsed.document();
        assert!(collect_anchors(document).contains_key("target"));
        assert_eq!(
            collect_xrefs(document)
                .first()
                .map(|reference| reference.0.as_str()),
            Some("target")
        );
        let sources = collect_media_sources(document);
        assert_eq!(sources.len(), 3);
        assert!(sources.iter().any(|(_, location)| {
            source.get(location.absolute_start..=location.absolute_end)
                == Some("image:nested.svg[]")
        }));
        Ok(())
    }

    #[test]
    fn test_collect_media_sources_multiple() -> Result<(), Error> {
        let content = "= Document\n\nimage::a.png[]\n\n== Section\n\nimage::b.jpg[]\n\nText with image:c.svg[] inline.\n";
        let parsed = parse(content, &Options::default())?;
        let sources = collect_media_sources(parsed.document());

        assert_eq!(sources.len(), 3);
        Ok(())
    }

    #[test]
    fn media_sources_follow_body_events_and_nested_cell_scope() -> Result<(), Error> {
        for (source, expected) in [
            (
                "= T\n\n[NOTE]\n====\n:imagesdir: assets\n\nimage::inside.svg[]\n====\n\nimage::after.svg[]\n",
                ["assets/inside.svg", "assets/after.svg"],
            ),
            (
                "= T\n\n[cols=a]\n|===\n|\n:imagesdir: assets\n\nimage::inside.svg[]\n|===\n\nimage::after.svg[]\n",
                ["assets/inside.svg", "after.svg"],
            ),
        ] {
            let parsed = parse(source, &Options::default())?;
            let actual = collect_media_sources(parsed.document())
                .into_iter()
                .filter_map(|(source, _)| {
                    if let OwnedSource::Path(path) = source {
                        Some(path)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            assert_eq!(actual, expected.map(std::path::PathBuf::from));
        }
        Ok(())
    }
    #[test]
    fn media_sources_preserve_selected_field_order() -> Result<(), Box<dyn StdError>> {
        let source = "[caption='image:caption.svg[]',alt='image:alt.svg[]']\n.Image title image:title.svg[]\nimage::outer.svg[]\n\nimage:host.svg[alt='image:inline-alt.svg[]',title='image:tooltip.svg[]']\n\nfootnote:[image:footnote.svg[]]\n\n\"`image:curved.svg[]`\"\n";
        let parsed = parse(source, &Options::default())?;
        let media = collect_media_sources(parsed.document());
        let paths = media
            .iter()
            .filter_map(|(source, _)| {
                if let OwnedSource::Path(path) = source {
                    Some(path.clone())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(
            paths,
            [
                "caption.svg",
                "alt.svg",
                "outer.svg",
                "inline-alt.svg",
                "tooltip.svg",
                "host.svg"
            ]
            .map(std::path::PathBuf::from)
        );
        for (target, location) in media {
            let spelling = source
                .get(location.absolute_start..=location.absolute_end)
                .ok_or("media span")?;
            if let OwnedSource::Path(path) = target {
                assert!(spelling.contains(&path.display().to_string()), "{spelling}");
            }
        }
        Ok(())
    }

    #[test]
    fn media_sources_keep_cell_assignments_local_and_replay_later_directories() -> Result<(), Error>
    {
        let source = "= Doc\n\n[cols=\"a,a\"]\n|===\n|\n:imagesdir: one\n\nimage::first.svg[]\n|\n:imagesdir: two\n\nimage::second.svg[]\n|===\n\nimage::after.svg[]\n\n:imagesdir: https://cdn.example.org/assets\n\nimage::remote.svg[]\n\n:imagesdir!:\n\nimage::last.svg[]\n";
        let parsed = parse(source, &Options::default())?;
        let sources = collect_media_sources(parsed.document())
            .into_iter()
            .map(|(source, _)| source)
            .collect::<Vec<_>>();
        assert_eq!(
            sources,
            [
                OwnedSource::Path("one/first.svg".into()),
                OwnedSource::Path("two/second.svg".into()),
                OwnedSource::Path("after.svg".into()),
                OwnedSource::Url("https://cdn.example.org/assets/remote.svg".into()),
                OwnedSource::Path("last.svg".into()),
            ]
        );
        Ok(())
    }
}

//! Concrete formatting owners transfer prepared content and retain identity presence.

use std::hint::black_box;

use acdc_parser::{
    FormatKind, FormattingForm, Location, Position,
    ast::{ContentRef, FormattedRef, InlineKind},
    edit::{ElementId, Formatted, InlineNode, Plain},
};
use stats_alloc::Region;

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

const KINDS: [FormatKind; 8] = [
    FormatKind::Bold,
    FormatKind::Italic,
    FormatKind::Monospace,
    FormatKind::Highlight,
    FormatKind::Subscript,
    FormatKind::Superscript,
    FormatKind::DoubleQuoted,
    FormatKind::SingleQuoted,
];

fn plain(text: &str) -> InlineNode<'_> {
    InlineNode::Plain(Plain::new(text, Location::default()).with_escaped(true))
}

fn text(content: ContentRef<'_>) -> Result<&str, Error> {
    let mut inlines = content.inlines();
    let (Some(inline), None) = (inlines.next(), inlines.next()) else {
        return Err("expected one prepared inline".into());
    };
    let InlineKind::Plain(plain) = inline.kind() else {
        return Err("expected protected ordinary text".into());
    };
    assert!(plain.is_escaped());
    Ok(plain.text())
}

fn all_concrete_span_copies_keep_both_forms_and_every_prepared_value() -> Result<(), Error> {
    for kind in KINDS {
        for form in [FormattingForm::Constrained, FormattingForm::Unconstrained] {
            let mut original = Formatted::new(
                kind,
                form.clone(),
                vec![plain("λ *prepared*")],
                Location::default(),
            );
            original.replace_role("one  two one");
            original.set_id(Some(ElementId::new(
                "span",
                Location::point(Position::new(3, 4)),
            )));
            let copy = Formatted::from(FormattedRef::from(&original));
            assert_eq!(copy, original);
            assert_eq!(FormattedRef::from(&copy).form(), form);
            assert_eq!(text(FormattedRef::from(&copy).content())?, "λ *prepared*");
            assert_eq!(
                FormattedRef::from(&copy).roles().iter().collect::<Vec<_>>(),
                ["one", "two", "one"]
            );
            assert_eq!(
                FormattedRef::from(&copy)
                    .id()
                    .map(acdc_parser::ast::ElementIdRef::as_str),
                Some("span")
            );
        }
    }
    Ok(())
}

fn span_content_transfers_keep_buffers_and_original_source_lifetimes() {
    let source = String::from("*original*");
    let replacement = String::from("footnote:[unregistered]");
    for kind in KINDS {
        let initial = vec![plain(&source)];
        let initial_pointer = initial.as_ptr();
        let new = vec![plain(&replacement)];
        let replacement_pointer = new.as_ptr();
        let (old, transferred) = {
            let mut span = Formatted::new(
                kind,
                FormattingForm::Constrained,
                initial,
                Location::default(),
            );
            let old = std::mem::replace(span.content_mut(), new.into());
            let transferred = std::mem::take(span.content_mut());
            assert!(FormattedRef::from(&span).content().is_empty());
            (old.into_inlines(), transferred.into_inlines())
        };
        assert_eq!(old.as_ptr(), initial_pointer);
        assert_eq!(transferred.as_ptr(), replacement_pointer);
        assert_eq!(old, [plain(&source)]);
        assert_eq!(transferred, [plain(&replacement)]);
    }
}

fn span_role_transfers_keep_whitespace_duplicates_and_empty_presence() {
    let source = String::from("\tone\u{2003}two one\n");
    for kind in KINDS {
        let old = {
            let mut span = Formatted::new(
                kind,
                FormattingForm::Constrained,
                Vec::new(),
                Location::default(),
            );
            assert_eq!(span.replace_role(source.as_str()), None);
            assert_eq!(
                FormattedRef::from(&span).roles().iter().collect::<Vec<_>>(),
                ["one\u{2003}two", "one"]
            );
            let old = span.replace_role("");
            assert!(FormattedRef::from(&span).roles().is_present());
            assert!(FormattedRef::from(&span).roles().is_empty());
            assert_eq!(span.take_role(), Some("".into()));
            assert!(!FormattedRef::from(&span).roles().is_present());
            old
        };
        assert_eq!(old, Some(source.as_str().into()));
    }
}

fn span_id_transfers_keep_their_own_locations_and_source_lifetimes() {
    let source = String::from("λ-span");
    let span_location = Location::point(Position::new(3, 4));
    let id_location = Location::point(Position::new(2, 2));
    for kind in KINDS {
        let id = {
            let mut span = Formatted::new(
                kind,
                FormattingForm::Constrained,
                Vec::new(),
                Location::default(),
            );
            span.set_id(Some(ElementId::new(source.as_str(), id_location.clone())));
            span.set_location(span_location.clone());
            let read = FormattedRef::from(&span);
            assert_eq!(Location::from(read.location()), span_location);
            assert_eq!(
                read.id()
                    .and_then(acdc_parser::ast::ElementIdRef::location)
                    .map(Location::from),
                Some(id_location.clone())
            );
            let id = span.take_id();
            assert!(FormattedRef::from(&span).id().is_none());
            id
        };
        assert_eq!(
            id,
            Some(ElementId::new(source.as_str(), id_location.clone()))
        );
    }
}

fn span_copy_edits_do_not_change_original_children_identity_or_form() -> Result<(), Error> {
    for kind in KINDS {
        let mut original = Formatted::new(
            kind,
            FormattingForm::Constrained,
            vec![plain("original")],
            Location::default(),
        );
        original.replace_role("source");
        original.set_id(Some(ElementId::new("original", Location::default())));
        let mut copy = Formatted::from(FormattedRef::from(&original));
        copy.set_form(FormattingForm::Unconstrained);
        copy.replace_role("copy");
        copy.take_id();
        std::mem::take(copy.content_mut());
        copy.content_mut().inlines_mut().push(plain("copy"));
        assert_eq!(text(FormattedRef::from(&original).content())?, "original");
        assert_eq!(
            FormattedRef::from(&original)
                .roles()
                .iter()
                .collect::<Vec<_>>(),
            ["source"]
        );
        assert_eq!(
            FormattedRef::from(&original).form(),
            FormattingForm::Constrained
        );
        assert_eq!(
            FormattedRef::from(&original)
                .id()
                .map(acdc_parser::ast::ElementIdRef::as_str),
            Some("original")
        );
        assert_eq!(text(FormattedRef::from(&copy).content())?, "copy");
        assert_eq!(
            FormattedRef::from(&copy).form(),
            FormattingForm::Unconstrained
        );
    }
    Ok(())
}

fn highlight_marking_depends_on_identity_presence_even_when_empty() {
    let mut span = Formatted::new(
        FormatKind::Highlight,
        FormattingForm::Constrained,
        Vec::new(),
        Location::default(),
    );
    assert!(FormattedRef::from(&span).is_marked());
    span.replace_role("");
    assert!(!FormattedRef::from(&span).is_marked());
    span.take_role();
    assert!(FormattedRef::from(&span).is_marked());
    span.set_id(Some(ElementId::new("", Location::default())));
    assert!(!FormattedRef::from(&span).is_marked());
    span.take_id();
    assert!(FormattedRef::from(&span).is_marked());
}

fn empty_span_copies_do_not_allocate() {
    for kind in KINDS {
        let original = Formatted::new(
            kind,
            FormattingForm::Unconstrained,
            Vec::new(),
            Location::default(),
        );
        let region = Region::new(ALLOCATOR);
        let copy = black_box(Formatted::from(FormattedRef::from(&original)));
        let stats = region.change();
        assert_eq!(stats.allocations, 0);
        assert_eq!(stats.reallocations, 0);
        assert_eq!(copy, original);
    }
}

fn selected_span_copies_keep_native_json() -> Result<(), Error> {
    for kind in KINDS {
        let mut original = Formatted::new(
            kind,
            FormattingForm::Unconstrained,
            vec![plain("λ *prepared*")],
            Location::default(),
        );
        original.replace_role("");
        original.set_id(Some(ElementId::new("span", Location::default())));
        let copy = Formatted::from(FormattedRef::from(&original));
        assert_eq!(
            serde_json::to_value(InlineNode::Formatted(copy))?,
            serde_json::to_value(InlineNode::Formatted(original))?
        );
    }
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [all_concrete_span_copies_keep_both_forms_and_every_prepared_value, span_content_transfers_keep_buffers_and_original_source_lifetimes, span_role_transfers_keep_whitespace_duplicates_and_empty_presence, span_id_transfers_keep_their_own_locations_and_source_lifetimes, span_copy_edits_do_not_change_original_children_identity_or_form, highlight_marking_depends_on_identity_presence_even_when_empty, empty_span_copies_do_not_allocate, selected_span_copies_keep_native_json],
    }
}

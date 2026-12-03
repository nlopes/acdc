use std::{hint::black_box, num::NonZeroU32, ptr};

use acdc_parser::{
    CaptionKind, CompatibilityMode, Options,
    ast::{CaptionRef, ReferenceTargetRef},
    edit::{Caption, Content, ReferenceTarget},
    parse,
};
use stats_alloc::Region;

use super::ALLOCATOR;

type Error = Box<dyn std::error::Error>;

const SOURCE: &str = "= Doc\n:listing-caption: Listing\n\n\
    [#figure]\n.Figure title\nimage::figure.svg[]\n\n\
    [#table]\n.Table title\n|===\n|Cell\n|===\n\n\
    [#example]\n.Example title\n====\nBody.\n====\n\n\
    [#listing]\n.Listing title\n----\ncode\n----\n\n\
    [#plain]\nPlain paragraph.\n\n\
    :caption: Global:\n\n[#global]\n.Global title\nimage::global.svg[]\n\n\
    :caption!:\n\n[#rich]\n.Rich title\n[caption='*Préfixe*: ']\nimage::rich.svg[]\n\n\
    [#empty]\n.Empty title\n[caption='']\nimage::empty.svg[]\n\n\
    :figure-caption!:\n\n[#disabled]\n.Disabled title\nimage::disabled.svg[]\n";

fn highest_caption_numbers_use_stored_tree_values_without_allocating(
    mode: CompatibilityMode,
) -> Result<(), Error> {
    let parsed = parse(
        SOURCE,
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let empty = parse(
        "",
        &Options::builder().with_compatibility_mode(mode).build()?,
    )?;
    let before = serde_json::to_value(parsed.document())?;
    let region = Region::new(ALLOCATOR);
    let handle = parsed.document();
    let numbers = black_box([
        handle.highest_caption_number(CaptionKind::Example),
        handle.highest_caption_number(CaptionKind::Table),
        handle.highest_caption_number(CaptionKind::Figure),
        handle.highest_caption_number(CaptionKind::Listing),
    ]);
    let stats = region.change();
    assert_eq!(numbers, [1, 1, 1, 1]);
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    assert_eq!(serde_json::to_value(parsed.document())?, before);
    for kind in [
        CaptionKind::Example,
        CaptionKind::Table,
        CaptionKind::Figure,
        CaptionKind::Listing,
    ] {
        assert_eq!(empty.document().highest_caption_number(kind), 0);
    }
    Ok(())
}

fn constructed_caption_states_do_not_gain_content_or_ordinals() -> Result<(), Error> {
    let parsed = parse(SOURCE, &Options::default())?;
    let mut reference = ReferenceTarget::from(
        parsed
            .document()
            .references()
            .get("figure")
            .ok_or("figure")?,
    );
    reference.set_caption(None);
    assert!(ReferenceTargetRef::from(&reference).caption().is_none());
    reference.set_caption(Some(Caption::Custom("".into())));
    assert_eq!(
        ReferenceTargetRef::from(&reference).caption(),
        Some(CaptionRef::Custom(""))
    );
    reference.set_caption(Some(Caption::CustomContent(Content::default())));
    assert!(
        matches!(ReferenceTargetRef::from(&reference).caption(), Some(CaptionRef::CustomContent(content)) if content.is_empty())
    );
    reference.set_caption(Some(Caption::Unnumbered));
    assert_eq!(
        ReferenceTargetRef::from(&reference).caption(),
        Some(CaptionRef::Unnumbered)
    );
    for number in [None, NonZeroU32::new(7)] {
        let caption = Caption::Numbered {
            kind: CaptionKind::Figure,
            label: "".into(),
            number,
        };
        assert_eq!(
            CaptionRef::from(&caption),
            CaptionRef::Numbered {
                kind: CaptionKind::Figure,
                label: "",
                number
            }
        );
    }
    let custom = Caption::Custom(String::from("Owned prefix. ").into());
    let CaptionRef::Custom(label) = CaptionRef::from(&custom) else {
        return Err("scalar custom caption".into());
    };
    let Caption::Custom(original) = &custom else {
        return Err("owner custom caption".into());
    };
    assert!(ptr::eq(label, original.as_ref()));
    Ok(())
}

fn caption_reads_are_shared_and_allocate_nothing() -> Result<(), Error> {
    fn shared<T: Copy + Send + Sync>() {}
    shared::<CaptionRef<'_>>();
    let parsed = parse(SOURCE, &Options::default())?;
    let references = parsed.document().references();
    let region = Region::new(ALLOCATOR);
    for (_, reference) in references.iter() {
        if let Some(caption) = reference.caption() {
            black_box(caption);
            if let CaptionRef::CustomContent(content) = caption {
                black_box(content.inlines().count());
            }
        }
    }
    for block in parsed.document().blocks() {
        black_box(CaptionKind::for_block(block));
        if let Some(attributes) = block.attributes() {
            black_box(CaptionRef::resolve(
                attributes,
                parsed.document().attributes(),
                Some(CaptionKind::Figure),
            ));
        }
    }
    let stats = region.change();
    assert_eq!(stats.allocations, 0);
    assert_eq!(stats.reallocations, 0);
    Ok(())
}

pub(super) fn trials() -> Vec<libtest_mimic::Trial> {
    trials! {
        tests: [constructed_caption_states_do_not_gain_content_or_ordinals, caption_reads_are_shared_and_allocate_nothing],
        modes: [highest_caption_numbers_use_stored_tree_values_without_allocating],
    }
}

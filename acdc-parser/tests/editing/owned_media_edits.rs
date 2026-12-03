//! Media metadata replacement rejects reserved attributes atomically.

use acdc_parser::edit::{Audio, BlockMetadata, Image, ReservedAttribute, Video};

type Error = Box<dyn std::error::Error>;

/// Attaches media metadata. Audio and video edit it in place; an image checks
/// its dedicated `alt` attribute when metadata is attached.
trait MediaMetadata<'a> {
    fn put(&mut self, metadata: BlockMetadata<'a>) -> Result<(), ReservedAttribute>;
}

impl<'a> MediaMetadata<'a> for Image<'a> {
    fn put(&mut self, metadata: BlockMetadata<'a>) -> Result<(), ReservedAttribute> {
        self.set_metadata(metadata)
    }
}

macro_rules! in_place_media_metadata {
    ($($owner:ident),+) => {$(
        impl<'a> MediaMetadata<'a> for $owner<'a> {
            fn put(&mut self, metadata: BlockMetadata<'a>) -> Result<(), ReservedAttribute> {
                *self.metadata_mut() = metadata;
                Ok(())
            }
        }
    )+};
}

in_place_media_metadata!(Audio, Video);

macro_rules! media_contract {
    ($module:ident, $owner:ident, $read:ident, $source:literal, $alt_reserved:literal) => {
        mod $module {
            use super::{Error, MediaMetadata};
            use acdc_parser::{
                CompatibilityMode, Options, ParseResult,
                ast::{AttributeValueRef, $read},
                edit::{Block, $owner},
                parse,
            };

            fn owner(parsed: &ParseResult) -> Result<$owner<'_>, Error> {
                let block = parsed.document().blocks().next().ok_or("media")?;
                let Block::$owner(owner) = Block::from(block) else {
                    return Err("media kind".into());
                };
                Ok(owner)
            }

            #[rstest::rstest]
            fn rejected_metadata_is_atomic_and_alt_reservation_is_contextual(
                #[values(CompatibilityMode::Asciidoctor, CompatibilityMode::Draft)]
                mode: CompatibilityMode,
            ) -> Result<(), Error> {
                let parsed = parse(
                    $source,
                    &Options::builder().with_compatibility_mode(mode).build()?,
                )?;
                let mut edited = owner(&parsed)?;
                let original = edited.clone();
                for name in [
                    "title",
                    "id",
                    "roles",
                    "opts",
                    "style",
                    "caption",
                    "reftext",
                    "subs",
                    "attribution",
                    "citetitle",
                ] {
                    let mut metadata = edited.metadata().clone();
                    assert!(
                        metadata
                            .set_attribute(name.into(), "shadow".into())
                            .is_err(),
                        "{name}"
                    );
                    assert_eq!(&metadata, original.metadata(), "{name}");
                }
                let mut metadata = edited.metadata().clone();
                metadata.set_attribute("alt".into(), "extension".into())?;
                if $alt_reserved {
                    assert!(edited.put(metadata).is_err());
                    assert_eq!(edited, original);
                } else {
                    edited.put(metadata)?;
                    assert_eq!(
                        $read::from(&edited).attributes().get("alt"),
                        Some(AttributeValueRef::Text("extension"))
                    );
                }
                Ok(())
            }
        }
    };
}

media_contract!(
    image,
    Image,
    ImageRef,
    "[#media.note]\n.A *title*\nimage::bird.svg[alt='*Bird*',width=120]\n",
    true
);
media_contract!(
    audio,
    Audio,
    AudioRef,
    "[#media.note]\n.A *title*\naudio::https://example.org/Voice.ogg[opts=loop]\n",
    false
);
media_contract!(
    video,
    Video,
    VideoRef,
    "[#media.note]\n.A *title*\nvideo::RvRhUHTV_8k,_SvwdK_HibQ,SGqg_ZzThDU[youtube,width=120]\n",
    false
);

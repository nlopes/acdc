# Bundled fonts

The IBM Plex font files are licensed under SIL OFL 1.1; see [OFL.txt](OFL.txt).
They retain that license separately from acdc's MIT OR Apache-2.0 code.
The emoji font has its own [license notice](LICENSE-NotoColorEmoji.txt).
Keep these notices with distributions containing the fonts, including binaries.

## IBM Plex bold italic faces

These files are unmodified upstream fonts from IBM/plex revision
`763c36ef9117782905ae010056dfbe8fd2653a25`:

- [IBMPlexSerif-BoldItalic.ttf](https://github.com/IBM/plex/blob/763c36ef9117782905ae010056dfbe8fd2653a25/packages/plex-serif/fonts/complete/ttf/IBMPlexSerif-BoldItalic.ttf),
  version 3.006. Embedded copyright: `Copyright 2020 IBM Corp. All rights reserved.`
  SHA-256: `e33c9d0a692bb26c9c1ece4a35fd2a351317f5a60009d0e9945ae30d0297bf42`.
- [IBMPlexSans-BoldItalic.ttf](https://github.com/IBM/plex/blob/763c36ef9117782905ae010056dfbe8fd2653a25/packages/plex-sans/fonts/complete/ttf/IBMPlexSans-BoldItalic.ttf),
  version 3.005. Embedded copyright: `Copyright 2018 IBM Corp. All rights reserved.`
  SHA-256: `0e3142ba2ef31fe5c02f0c6c36424f251609cd6b73880076e21c2e81931ba2b9`.

## IBM Plex Math

`IBMPlexMath-Regular.ttf` is an unmodified upstream font, version 1.000.
Its embedded copyright is `Copyright 2020 IBM Corp. All rights reserved.`
The upstream project reserves the font name `Plex`.

- Source: [IBM/plex, revision 763c36ef9117782905ae010056dfbe8fd2653a25](https://github.com/IBM/plex/blob/763c36ef9117782905ae010056dfbe8fd2653a25/packages/plex-math/fonts/complete/ttf/IBMPlexMath-Regular.ttf).
- SHA-256: `10d07a23cb322725f83ca51748a4c7a61cf14caf2c4d880d793c65d3a1402533`.

## Noto Color Emoji

`Noto-COLRv1.ttf` is an unmodified upstream font, version 2.051, family
`Noto Color Emoji`. It has vector COLRv1 glyphs only. Typst draws COLR glyphs
before SVG ones, so don't replace it with a build that also has an SVG table:
that adds about 19 MB to every binary and changes nothing in the PDF.

- Source: [googlefonts/noto-emoji, tag v2.051](https://github.com/googlefonts/noto-emoji/blob/v2.051/fonts/Noto-COLRv1.ttf).
- SHA-256: `0ae57fe58645638523ba35f388d93739d292539a9acb84df5700c81b1e1a28d2`.

OFL permits embedding and subsetting the font in generated PDFs, including
commercial documents, without changing the document's license. See the
[official FAQ, sections 1.12 and 1.13](https://openfontlicense.org/ofl-faq/).

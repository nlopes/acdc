//! Kitty graphics protocol commands for virtual placements and the Unicode
//! placeholders that display them.
//!
//! See <https://sw.kovidgoyal.net/kitty/graphics-protocol/#unicode-placeholders>.

use base64::{Engine as _, engine::general_purpose::STANDARD};

/// The character a terminal replaces with one cell of a virtual placement.
pub(super) const PLACEHOLDER: char = '\u{10EEEE}';

/// The largest row or column index a placeholder can name.
pub(super) const MAX_CELLS: u32 = 297;

/// Base64 bytes per command. The protocol accepts at most 4096.
const CHUNK_SIZE: usize = 4096;

/// Combining marks that name a placeholder's row and column. A mark's index in
/// this table is the value it encodes. Kitty publishes the table as
/// `rowcolumn-diacritics.txt`; Ghostty uses the same values.
const DIACRITICS: [char; MAX_CELLS as usize] = [
    '\u{0305}',
    '\u{030D}',
    '\u{030E}',
    '\u{0310}',
    '\u{0312}',
    '\u{033D}',
    '\u{033E}',
    '\u{033F}',
    '\u{0346}',
    '\u{034A}',
    '\u{034B}',
    '\u{034C}',
    '\u{0350}',
    '\u{0351}',
    '\u{0352}',
    '\u{0357}',
    '\u{035B}',
    '\u{0363}',
    '\u{0364}',
    '\u{0365}',
    '\u{0366}',
    '\u{0367}',
    '\u{0368}',
    '\u{0369}',
    '\u{036A}',
    '\u{036B}',
    '\u{036C}',
    '\u{036D}',
    '\u{036E}',
    '\u{036F}',
    '\u{0483}',
    '\u{0484}',
    '\u{0485}',
    '\u{0486}',
    '\u{0487}',
    '\u{0592}',
    '\u{0593}',
    '\u{0594}',
    '\u{0595}',
    '\u{0597}',
    '\u{0598}',
    '\u{0599}',
    '\u{059C}',
    '\u{059D}',
    '\u{059E}',
    '\u{059F}',
    '\u{05A0}',
    '\u{05A1}',
    '\u{05A8}',
    '\u{05A9}',
    '\u{05AB}',
    '\u{05AC}',
    '\u{05AF}',
    '\u{05C4}',
    '\u{0610}',
    '\u{0611}',
    '\u{0612}',
    '\u{0613}',
    '\u{0614}',
    '\u{0615}',
    '\u{0616}',
    '\u{0617}',
    '\u{0657}',
    '\u{0658}',
    '\u{0659}',
    '\u{065A}',
    '\u{065B}',
    '\u{065D}',
    '\u{065E}',
    '\u{06D6}',
    '\u{06D7}',
    '\u{06D8}',
    '\u{06D9}',
    '\u{06DA}',
    '\u{06DB}',
    '\u{06DC}',
    '\u{06DF}',
    '\u{06E0}',
    '\u{06E1}',
    '\u{06E2}',
    '\u{06E4}',
    '\u{06E7}',
    '\u{06E8}',
    '\u{06EB}',
    '\u{06EC}',
    '\u{0730}',
    '\u{0732}',
    '\u{0733}',
    '\u{0735}',
    '\u{0736}',
    '\u{073A}',
    '\u{073D}',
    '\u{073F}',
    '\u{0740}',
    '\u{0741}',
    '\u{0743}',
    '\u{0745}',
    '\u{0747}',
    '\u{0749}',
    '\u{074A}',
    '\u{07EB}',
    '\u{07EC}',
    '\u{07ED}',
    '\u{07EE}',
    '\u{07EF}',
    '\u{07F0}',
    '\u{07F1}',
    '\u{07F3}',
    '\u{0816}',
    '\u{0817}',
    '\u{0818}',
    '\u{0819}',
    '\u{081B}',
    '\u{081C}',
    '\u{081D}',
    '\u{081E}',
    '\u{081F}',
    '\u{0820}',
    '\u{0821}',
    '\u{0822}',
    '\u{0823}',
    '\u{0825}',
    '\u{0826}',
    '\u{0827}',
    '\u{0829}',
    '\u{082A}',
    '\u{082B}',
    '\u{082C}',
    '\u{082D}',
    '\u{0951}',
    '\u{0953}',
    '\u{0954}',
    '\u{0F82}',
    '\u{0F83}',
    '\u{0F86}',
    '\u{0F87}',
    '\u{135D}',
    '\u{135E}',
    '\u{135F}',
    '\u{17DD}',
    '\u{193A}',
    '\u{1A17}',
    '\u{1A75}',
    '\u{1A76}',
    '\u{1A77}',
    '\u{1A78}',
    '\u{1A79}',
    '\u{1A7A}',
    '\u{1A7B}',
    '\u{1A7C}',
    '\u{1B6B}',
    '\u{1B6D}',
    '\u{1B6E}',
    '\u{1B6F}',
    '\u{1B70}',
    '\u{1B71}',
    '\u{1B72}',
    '\u{1B73}',
    '\u{1CD0}',
    '\u{1CD1}',
    '\u{1CD2}',
    '\u{1CDA}',
    '\u{1CDB}',
    '\u{1CE0}',
    '\u{1DC0}',
    '\u{1DC1}',
    '\u{1DC3}',
    '\u{1DC4}',
    '\u{1DC5}',
    '\u{1DC6}',
    '\u{1DC7}',
    '\u{1DC8}',
    '\u{1DC9}',
    '\u{1DCB}',
    '\u{1DCC}',
    '\u{1DD1}',
    '\u{1DD2}',
    '\u{1DD3}',
    '\u{1DD4}',
    '\u{1DD5}',
    '\u{1DD6}',
    '\u{1DD7}',
    '\u{1DD8}',
    '\u{1DD9}',
    '\u{1DDA}',
    '\u{1DDB}',
    '\u{1DDC}',
    '\u{1DDD}',
    '\u{1DDE}',
    '\u{1DDF}',
    '\u{1DE0}',
    '\u{1DE1}',
    '\u{1DE2}',
    '\u{1DE3}',
    '\u{1DE4}',
    '\u{1DE5}',
    '\u{1DE6}',
    '\u{1DFE}',
    '\u{20D0}',
    '\u{20D1}',
    '\u{20D4}',
    '\u{20D5}',
    '\u{20D6}',
    '\u{20D7}',
    '\u{20DB}',
    '\u{20DC}',
    '\u{20E1}',
    '\u{20E7}',
    '\u{20E9}',
    '\u{20F0}',
    '\u{2CEF}',
    '\u{2CF0}',
    '\u{2CF1}',
    '\u{2DE0}',
    '\u{2DE1}',
    '\u{2DE2}',
    '\u{2DE3}',
    '\u{2DE4}',
    '\u{2DE5}',
    '\u{2DE6}',
    '\u{2DE7}',
    '\u{2DE8}',
    '\u{2DE9}',
    '\u{2DEA}',
    '\u{2DEB}',
    '\u{2DEC}',
    '\u{2DED}',
    '\u{2DEE}',
    '\u{2DEF}',
    '\u{2DF0}',
    '\u{2DF1}',
    '\u{2DF2}',
    '\u{2DF3}',
    '\u{2DF4}',
    '\u{2DF5}',
    '\u{2DF6}',
    '\u{2DF7}',
    '\u{2DF8}',
    '\u{2DF9}',
    '\u{2DFA}',
    '\u{2DFB}',
    '\u{2DFC}',
    '\u{2DFD}',
    '\u{2DFE}',
    '\u{2DFF}',
    '\u{A66F}',
    '\u{A67C}',
    '\u{A67D}',
    '\u{A6F0}',
    '\u{A6F1}',
    '\u{A8E0}',
    '\u{A8E1}',
    '\u{A8E2}',
    '\u{A8E3}',
    '\u{A8E4}',
    '\u{A8E5}',
    '\u{A8E6}',
    '\u{A8E7}',
    '\u{A8E8}',
    '\u{A8E9}',
    '\u{A8EA}',
    '\u{A8EB}',
    '\u{A8EC}',
    '\u{A8ED}',
    '\u{A8EE}',
    '\u{A8EF}',
    '\u{A8F0}',
    '\u{A8F1}',
    '\u{AAB0}',
    '\u{AAB2}',
    '\u{AAB3}',
    '\u{AAB7}',
    '\u{AAB8}',
    '\u{AABE}',
    '\u{AABF}',
    '\u{AAC1}',
    '\u{FE20}',
    '\u{FE21}',
    '\u{FE22}',
    '\u{FE23}',
    '\u{FE24}',
    '\u{FE25}',
    '\u{FE26}',
    '\u{10A0F}',
    '\u{10A38}',
    '\u{1D185}',
    '\u{1D186}',
    '\u{1D187}',
    '\u{1D188}',
    '\u{1D189}',
    '\u{1D1AA}',
    '\u{1D1AB}',
    '\u{1D1AC}',
    '\u{1D1AD}',
    '\u{1D242}',
    '\u{1D243}',
    '\u{1D244}',
];

/// Encode the commands that store a PNG as image `id` and give it a virtual
/// placement of `cols` × `rows` cells.
///
/// The terminal sends no replies (`q=2`), so nothing reaches the reader's input.
pub(super) fn transmit(id: u32, png: &[u8], cols: u32, rows: u32) -> Vec<u8> {
    let encoded = STANDARD.encode(png);
    let mut chunks = encoded.as_bytes().chunks(CHUNK_SIZE).peekable();
    let mut commands = Vec::with_capacity(encoded.len() + 64);
    let mut first = true;
    while let Some(chunk) = chunks.next() {
        let more = u8::from(chunks.peek().is_some());
        let keys = if first {
            format!("a=T,U=1,f=100,t=d,i={id},c={cols},r={rows},q=2,m={more}")
        } else {
            format!("m={more},q=2")
        };
        first = false;
        commands.extend_from_slice(b"\x1b_G");
        commands.extend_from_slice(keys.as_bytes());
        commands.push(b';');
        commands.extend_from_slice(chunk);
        commands.extend_from_slice(b"\x1b\\");
    }
    commands
}

/// Placeholder text for one row of image `id`'s placement.
///
/// Every cell names its row and column, so a row stays correct when a pager
/// redraws or scrolls it on its own. The foreground color carries the image id
/// and is reset afterwards.
pub(super) fn placeholder_row(id: u32, row: u32, cols: u32) -> String {
    let [_, red, green, blue] = id.to_be_bytes();
    let row_mark = diacritic(row);
    let mut text = format!("\x1b[38;2;{red};{green};{blue}m");
    for col in 0..cols {
        text.push(PLACEHOLDER);
        text.push(row_mark);
        text.push(diacritic(col));
    }
    text.push_str("\x1b[39m");
    text
}

/// A stable, nonzero 24-bit image id for the PNG shown at `cols` × `rows`.
///
/// The same picture at the same size always gets the same id, so showing it
/// again replaces the stored image with identical content and earlier output
/// stays intact. A different picture or size gets a different id.
pub(super) fn image_id(png: &[u8], cols: u32, rows: u32) -> u32 {
    // 32-bit FNV-1a, folded to the 24 bits a truecolor foreground can carry.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in png
        .iter()
        .chain(&cols.to_le_bytes())
        .chain(&rows.to_le_bytes())
    {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    ((hash ^ (hash >> 24)) & 0x00ff_ffff).max(1)
}

fn diacritic(index: u32) -> char {
    usize::try_from(index)
        .ok()
        .and_then(|index| DIACRITICS.get(index))
        .copied()
        .unwrap_or('\u{0305}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diacritics_are_distinct_combining_marks() {
        let mut sorted = DIACRITICS;
        sorted.sort_unstable();
        assert_eq!(sorted, DIACRITICS, "the table must stay in protocol order");
        let mut distinct = DIACRITICS.to_vec();
        distinct.dedup();
        assert_eq!(distinct.len(), DIACRITICS.len());
        assert!(
            DIACRITICS
                .iter()
                .all(|mark| { unicode_width::UnicodeWidthChar::width(*mark) == Some(0) })
        );
    }

    #[test]
    fn small_image_is_one_command() {
        let commands = String::from_utf8(transmit(42, b"png", 3, 1)).unwrap_or_default();
        assert_eq!(
            commands,
            "\x1b_Ga=T,U=1,f=100,t=d,i=42,c=3,r=1,q=2,m=0;cG5n\x1b\\"
        );
    }

    #[test]
    fn large_image_is_chunked() {
        let png = vec![0_u8; CHUNK_SIZE];
        let commands = String::from_utf8(transmit(7, &png, 2, 2)).unwrap_or_default();
        let parts: Vec<&str> = commands
            .split("\x1b\\")
            .filter(|part| !part.is_empty())
            .collect();
        let [first, last] = parts.as_slice() else {
            return assert_eq!(parts.len(), 2);
        };
        assert!(first.starts_with("\x1b_Ga=T,U=1,f=100,t=d,i=7,c=2,r=2,q=2,m=1;"));
        assert!(last.starts_with("\x1b_Gm=0,q=2;"));
        assert!(parts.iter().all(|part| {
            part.split_once(';')
                .is_some_and(|(_, data)| data.len() <= CHUNK_SIZE && data.len() % 4 == 0)
        }));
    }

    #[test]
    fn placeholder_row_names_every_cell() {
        let row = placeholder_row(0x0012_3456, 1, 3);
        let p = PLACEHOLDER;
        let expected = format!(
            "\x1b[38;2;18;52;86m{p}\u{030D}\u{0305}{p}\u{030D}\u{030D}{p}\u{030D}\u{030E}\x1b[39m"
        );
        assert_eq!(row, expected);
    }

    #[test]
    fn image_ids_are_stable_nonzero_and_size_specific() {
        let id = image_id(b"picture", 4, 1);
        assert_eq!(id, image_id(b"picture", 4, 1));
        assert_ne!(id, image_id(b"picture", 5, 1));
        assert_ne!(id, image_id(b"other", 4, 1));
        assert!((1..=0x00ff_ffff).contains(&id));
    }
}

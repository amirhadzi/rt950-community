//! An optional, validated 240 x 320 RGB565 indexed image supplied by the operator.

use crate::panel::{Panel, H, W};

/// The operator palette and packed run bytes, read once per boot from slow flash.
#[cfg_attr(target_os = "none", link_section = ".slow_rodata")]
static PIC: [u8; include_bytes!(concat!(env!("OUT_DIR"), "/operator.idx")).len()] = *include_bytes!(concat!(env!("OUT_DIR"), "/operator.idx"));

// Palette, eight-byte format marker, two little-endian lengths, and encoding byte.
const ENCODING: usize = 48;
const BODY: usize = ENCODING + 1;
const WIDTHS: usize = 16;
const SYMBOLS: usize = BODY + 2 * WIDTHS;
const STREAM: usize = SYMBOLS + 256;
/// The first of the flat rows the boot screen writes its text on.
pub const TEXT_Y: i32 = 294;

/// Colour `c` of the palette as the current theme shows it.
fn colour(c: u8) -> u16 {
    let i = 2 * (c & 15) as usize;
    let raw = u16::from_le_bytes([PIC[i], PIC[i + 1]]);
    if crate::theme::get() == crate::theme::NIGHT_RED {
        crate::theme::graded(raw)
    } else {
        raw
    }
}

/// The colour of the picture's last rows, as stored: the ground of the text drawn over them (a theme maps it as
/// it maps the picture). The script puts it first in the palette.
pub fn ground() -> u16 {
    u16::from_le_bytes([PIC[0], PIC[1]])
}

/// Reads one original RLE byte. The canonical codebook stays in flash.
fn next_run_byte(cursor: &mut usize) -> Option<u8> {
    if PIC[ENCODING] == 0 {
        let value = PIC.get(BODY + *cursor).copied()?;
        *cursor += 1;
        return Some(value);
    }
    let (mut code, mut first, mut offset) = (0usize, 0usize, 0usize);
    for width in 0..WIDTHS {
        let byte = *PIC.get(STREAM + *cursor / 8)?;
        code = (code << 1) | usize::from((byte >> (7 - *cursor % 8)) & 1);
        *cursor += 1;
        let i = BODY + 2 * width;
        let count = usize::from(u16::from_le_bytes([PIC[i], PIC[i + 1]]));
        if code < first + count {
            return PIC.get(SYMBOLS + offset + code - first).copied();
        }
        first = (first + count) << 1;
        offset += count;
    }
    None
}

/// Draws the whole picture, top to bottom. Its pixels go to the panel as they are (no theme's tokens in them).
pub fn draw(lcd: &mut impl Panel) {
    lcd.window(0, 0, W - 1, H - 1);
    let mut left = (W * H) as u32;
    let mut cursor = 0;
    while left > 0 {
        let Some(c) = next_run_byte(&mut cursor) else { break };
        let mut n = u32::from(c >> 4);
        if n == 0 {
            // a damaged file ends here: the rest is filled below
            let Some(more) = next_run_byte(&mut cursor) else { break };
            n = u32::from(more) + 16;
        }
        let n = n.min(left);
        lcd.push(colour(c), n);
        left -= n;
    }
    if left > 0 {
        lcd.push(0, left);
    }
}


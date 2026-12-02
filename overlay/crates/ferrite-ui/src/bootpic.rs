//! An optional, validated 240 x 320 RGB565 indexed image supplied by the operator.

use crate::panel::{Panel, H, W};

/// About 24 KB, read once per boot by the UI task: in the slow flash, as the fonts are.
#[cfg_attr(target_os = "none", link_section = ".slow_rodata")]
static PIC: [u8; include_bytes!(concat!(env!("OUT_DIR"), "/operator.idx")).len()] = *include_bytes!(concat!(env!("OUT_DIR"), "/operator.idx"));

/// The palette's bytes.
const PALETTE: usize = 32;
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

/// Draws the whole picture, top to bottom. Its pixels go to the panel as they are (no theme's tokens in them).
pub fn draw(lcd: &mut impl Panel) {
    lcd.window(0, 0, W - 1, H - 1);
    let mut left = (W * H) as u32;
    let mut i = PALETTE;
    while left > 0 && i < PIC.len() {
        let (mut n, c) = ((PIC[i] >> 4) as u32, PIC[i]);
        i += 1;
        if n == 0 {
            // a damaged file ends here: the rest is filled below
            let Some(&more) = PIC.get(i) else { break };
            n = more as u32 + 16;
            i += 1;
        }
        let n = n.min(left);
        lcd.push(colour(c), n);
        left -= n;
    }
    if left > 0 {
        lcd.push(0, left);
    }
}


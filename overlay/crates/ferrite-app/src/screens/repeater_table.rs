//! Lossless build-time repeater dictionaries, read directly from slow flash.
//!
//! RPD1: marker, u16 row count, u8 mode, reserved zero, eight u16 offsets.
//! Mode 0 stores original 26-byte rows after the header, with zero offsets.
//! Mode 1 stores seven dictionaries (the original numeric fields and two call
//! halves), followed by seven one-byte indices per row. The eighth offset marks
//! that index array. Dictionary order and row order are deterministic; all
//! integer bytes and callsign padding are preserved without interpretation.

pub const ROW_SIZE: usize = 26;
pub const HEADER: usize = 24;
pub const WIDTHS: [usize; 7] = [4, 4, 4, 4, 2, 4, 4];

#[derive(Clone, Copy)]
pub struct Table<'a> {
    data: &'a [u8],
}

fn word(data: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([data[at], data[at + 1]]))
}

impl<'a> Table<'a> {
    /// Only for immutable bytes validated by the build-time packer.
    pub const fn trusted(data: &'a [u8]) -> Self { Self { data } }

    pub fn len(self) -> usize { word(self.data, 4) }

    pub fn is_empty(self) -> bool { self.len() == 0 }

    /// Reconstruct one exact original row; no heap, cache or whole-table buffer.
    pub fn row(self, index: usize) -> [u8; ROW_SIZE] {
        assert!(index < self.len());
        let mut row = [0; ROW_SIZE];
        if self.data[6] == 0 {
            let at = HEADER + index * ROW_SIZE;
            row.copy_from_slice(&self.data[at..at + ROW_SIZE]);
        } else {
            let indices = word(self.data, 22) + index * WIDTHS.len();
            let mut to = 0;
            for (column, width) in WIDTHS.iter().copied().enumerate() {
                let at = word(self.data, 8 + 2 * column) + usize::from(self.data[indices + column]) * width;
                row[to..to + width].copy_from_slice(&self.data[at..at + width]);
                to += width;
            }
        }
        row
    }
}

/// Validate all offsets and dictionary indices before a pack can be embedded.
/// The firmware uses the build-validated immutable table without rescanning it.
#[allow(dead_code)]
pub fn checked(data: &[u8]) -> Option<Table<'_>> {
    if data.len() < HEADER || &data[..4] != b"RPD1" || data[7] != 0 { return None; }
    let table = Table::trusted(data);
    let count = table.len();
    if count > 1024 { return None; }
    match data[6] {
        0 => {
            if data[8..HEADER].iter().any(|&b| b != 0) || data.len() != HEADER + count * ROW_SIZE { return None; }
        }
        1 => {
            if count == 0 || word(data, 8) != HEADER { return None; }
            let indices = word(data, 22);
            if data.len() != indices + count * WIDTHS.len() { return None; }
            for (column, width) in WIDTHS.iter().copied().enumerate() {
                let start = word(data, 8 + 2 * column);
                let end = word(data, 10 + 2 * column);
                let bytes = end.checked_sub(start)?;
                if bytes % width != 0 || !(1..=256).contains(&(bytes / width)) || end > indices { return None; }
                for row in 0..count {
                    if usize::from(data[indices + row * WIDTHS.len() + column]) >= bytes / width { return None; }
                }
            }
        }
        _ => return None,
    }
    Some(table)
}

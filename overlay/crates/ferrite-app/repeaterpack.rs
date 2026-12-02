//! Build-time dictionary packing. The operator's RPT1 input remains unchanged.
use super::repeater_table::{checked, HEADER, ROW_SIZE, WIDTHS};
use std::vec::Vec;

pub fn pack(rows: &[u8]) -> Vec<u8> {
    assert!(rows.len() % ROW_SIZE == 0 && rows.len() <= 1024 * ROW_SIZE);
    let mut raw = std::vec![0; HEADER];
    raw[..4].copy_from_slice(b"RPD1");
    raw[4..6].copy_from_slice(&((rows.len() / ROW_SIZE) as u16).to_le_bytes());
    raw.extend_from_slice(rows);
    if rows.is_empty() { return raw; }
    let mut packed = raw[..HEADER].to_vec();
    packed[6] = 1;
    let mut codes = std::vec![0; rows.len() / ROW_SIZE * WIDTHS.len()];
    let mut from = 0;
    for (column, width) in WIDTHS.iter().copied().enumerate() {
        let begin = packed.len();
        packed[8 + column * 2..10 + column * 2].copy_from_slice(&(begin as u16).to_le_bytes());
        for (index, row) in rows.chunks_exact(ROW_SIZE).enumerate() {
            let value = &row[from..from + width];
            let code = match packed[begin..].chunks_exact(width).position(|old| old == value) {
                Some(code) => code,
                None => {
                    let code = (packed.len() - begin) / width;
                    if code == 256 { return raw; }
                    packed.extend_from_slice(value);
                    code
                }
            };
            codes[index * WIDTHS.len() + column] = code as u8;
        }
        from += width;
    }
    let begin = packed.len();
    packed[22..24].copy_from_slice(&(begin as u16).to_le_bytes());
    packed.extend_from_slice(&codes);
    let result = if packed.len() < raw.len() { packed } else { raw };
    let decoded = checked(&result).expect("valid packed repeater table");
    for (index, row) in rows.chunks_exact(ROW_SIZE).enumerate() {
        assert_eq!(decoded.row(index).as_slice(), row, "repeater packing must be lossless");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(count: usize, unique: bool) -> Vec<u8> {
        let mut out = Vec::new();
        for i in 0..count {
            let mut row = [0; ROW_SIZE];
            row[..4].copy_from_slice(&(if unique { i as u32 } else { (i % 5) as u32 }).to_le_bytes());
            row[4..8].copy_from_slice(&(-1_799_000_000i32 + (i % 3) as i32).to_le_bytes());
            row[8..12].copy_from_slice(&(14_500_000u32 + (i % 7) as u32).to_le_bytes());
            row[12..16].copy_from_slice(&(43_500_000u32 + (i % 11) as u32).to_le_bytes());
            row[16..18].copy_from_slice(&(if i % 2 == 0 { 885u16 } else { 0x8042 }).to_le_bytes());
            row[18..26].copy_from_slice(if i % 2 == 0 { b"TEST\0ABC" } else { b"N0CALL01" });
            out.extend_from_slice(&row);
        }
        out
    }

    #[test]
    fn every_original_byte_and_row_order_survives() {
        for (count, unique, mode) in [(0, false, 0), (1, false, 0), (256, true, 1), (257, true, 0), (704, false, 1), (1024, false, 1)] {
            let original = rows(count, unique);
            let packed = pack(&original);
            assert_eq!(packed[6], mode);
            let table = checked(&packed).unwrap();
            assert_eq!(table.len(), count);
            assert_eq!(table.is_empty(), count == 0);
            for (i, row) in original.chunks_exact(ROW_SIZE).enumerate() { assert_eq!(table.row(i).as_slice(), row); }
            assert_eq!(pack(&original), packed, "deterministic output");
        }
    }

    #[test]
    fn malformed_offsets_counts_and_indices_are_rejected() {
        let original = rows(30, false);
        let packed = pack(&original);
        for end in 0..packed.len() { assert!(checked(&packed[..end]).is_none()); }
        for (at, value) in [(0, b'X'), (6, 2), (7, 1), (8, 0), (10, 0), (22, 0)] {
            let mut bad = packed.clone();
            bad[at] = value;
            assert!(checked(&bad).is_none(), "accepted corrupt header at {at}");
        }
        let mut bad = packed.clone();
        bad[4..6].copy_from_slice(&1025u16.to_le_bytes());
        assert!(checked(&bad).is_none());
        let indices = usize::from(u16::from_le_bytes([packed[22], packed[23]]));
        for column in 0..WIDTHS.len() {
            let mut bad = packed.clone();
            bad[indices + column] = 255;
            assert!(checked(&bad).is_none());
        }
        let mut extra = packed;
        extra.push(0);
        assert!(checked(&extra).is_none());
        let mut raw = pack(&rows(1, false));
        raw[8] = 1;
        assert!(checked(&raw).is_none());
    }
}

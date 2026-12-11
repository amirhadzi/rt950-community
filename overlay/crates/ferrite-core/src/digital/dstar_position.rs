//! Small, bounded position readers. No station records are created from unchecked text.
//! D-PRS: JARL STD6.0a 6.8 and AE5PL's D-PRS white paper, page 6 (CRC includes CR).
//! NMEA: u-blox M9 ADR 5.15 Interface Description, RMC/GGA field definitions.

fn hex(byte: u8) -> Option<u8> {
    match byte { b'0'..=b'9' => Some(byte - b'0'), b'A'..=b'F' => Some(byte - b'A' + 10),
        b'a'..=b'f' => Some(byte - b'a' + 10), _ => None }
}

fn number(bytes: &[u8]) -> Option<i32> {
    if bytes.is_empty() || bytes.len() > 7 { return None; }
    bytes.iter().try_fold(0i32, |v, &b| b.is_ascii_digit().then(|| v * 10 + i32::from(b - b'0')))
}

/// Exact degree/minute fields, rejecting ambiguous APRS spaces and out-of-range minutes.
fn coordinate(bytes: &[u8], degrees: usize, hemisphere: u8) -> Option<i32> {
    if bytes.len() < degrees + 4 || bytes.get(degrees + 2) != Some(&b'.') { return None; }
    let deg = number(&bytes[..degrees])?;
    let minutes = number(&bytes[degrees..degrees + 2])?;
    let fraction = &bytes[degrees + 3..];
    if fraction.is_empty() || fraction.len() > 6 { return None; }
    let frac = number(fraction)?;
    let limit = if degrees == 2 { 90 } else { 180 };
    if deg > limit || minutes >= 60 || (deg == limit && (minutes != 0 || frac != 0)) { return None; }
    let negative = match (degrees, hemisphere) {
        (2, b'N') | (3, b'E') => false, (2, b'S') | (3, b'W') => true, _ => return None,
    };
    let scale = 10i64.pow(fraction.len() as u32);
    let millionths = i64::from(deg) * 1_000_000
        + ((i64::from(minutes) * scale + i64::from(frac)) * 1_000_000 + 30 * scale) / (60 * scale);
    Some(if negative { -(millionths as i32) } else { millionths as i32 })
}

fn clock(time: &[u8]) -> bool {
    if time.len() < 6 { return false; }
    if time.len() > 6 && (time[6] != b'.' || number(&time[7..]).is_none()) { return false; }
    matches!(number(&time[..2]), Some(0..=23)) && matches!(number(&time[2..4]), Some(0..=59))
        && matches!(number(&time[4..6]), Some(0..=60))
}

fn nmea_body(line: &[u8]) -> Option<&[u8]> {
    let line = line.strip_suffix(b"\r")?;
    let end = line.len().checked_sub(3)?;
    if line.first() != Some(&b'$') || line.get(end) != Some(&b'*') { return None; }
    let expected = hex(line[end + 1])? * 16 + hex(line[end + 2])?;
    if line[1..end].iter().fold(0, |v, b| v ^ b) != expected { return None; }
    Some(&line[1..end])
}

/// An explicitly invalid fix withdraws an earlier position. Corrupt checksums do not.
pub(super) fn nmea_no_fix(line: &[u8]) -> bool {
    let Some(body) = nmea_body(line) else { return false; };
    let field = |at| body.split(|&b| b == b',').nth(at);
    match field(0) {
        Some(b"GPRMC" | b"GNRMC") => field(2) == Some(b"V".as_slice())
            || field(12) == Some(b"N".as_slice()) || field(13) == Some(b"V".as_slice()),
        Some(b"GPGGA" | b"GNGGA") => field(6) == Some(b"0".as_slice()),
        _ => false,
    }
}

pub(super) fn nmea(line: &[u8]) -> Option<(i32, i32)> {
    let body = nmea_body(line)?;
    let field = |at| body.split(|&b| b == b',').nth(at);
    let kind = field(0)?;
    // GP is the D-STAR GPS form; GN is the same NMEA layout from a multi-GNSS receiver.
    if kind.len() != 5 || !matches!(&kind[..2], b"GP" | b"GN") || !clock(field(1)?) { return None; }
    let (lat, ns, lon, ew) = match &kind[2..] {
        b"RMC" => {
            if field(2)? != b"A" || field(11).is_none() { return None; }
            let date = field(9)?;
            if date.len() != 6 || !matches!(number(&date[..2]), Some(1..=31))
                || !matches!(number(&date[2..4]), Some(1..=12)) || number(&date[4..]).is_none() { return None; }
            // N means invalid even when a sender leaves the earlier status field at A.
            if let Some(mode) = field(12) {
                if !matches!(mode, b"" | b"A" | b"D" | b"E" | b"F" | b"M" | b"R") { return None; }
            }
            if field(13) == Some(b"V".as_slice()) { return None; }
            (field(3)?, field(4)?, field(5)?, field(6)?)
        }
        b"GGA" => {
            if !matches!(field(6)?, [b'1'..=b'8']) || field(14).is_none() { return None; }
            (field(2)?, field(3)?, field(4)?, field(5)?)
        }
        _ => return None,
    };
    if ns.len() != 1 || ew.len() != 1 { return None; }
    Some((coordinate(lat, 2, ns[0])?, coordinate(lon, 3, ew[0])?))
}

/// CRC-16/X.25: reflected polynomial, initial and final all-ones.
pub(super) fn crc(bytes: &[u8]) -> u16 {
    let mut value = 0xffffu16;
    for &byte in bytes {
        value ^= u16::from(byte);
        for _ in 0..8 { value = (value >> 1) ^ if value & 1 != 0 { 0x8408 } else { 0 }; }
    }
    !value
}

pub(super) fn dprs(line: &[u8], source: Option<&[u8; 8]>) -> Option<(i32, i32)> {
    if line.len() < 12 || !line.starts_with(b"$$CRC") || line[9] != b',' || line.last() != Some(&b'\r') { return None; }
    // Hex is accepted in either case; only the APRS body, including its terminal CR, enters the CRC.
    let mut expected = 0u16;
    for &b in &line[5..9] { expected = (expected << 4) | u16::from(hex(b)?); }
    let body = &line[10..];
    if crc(body) != expected || !body[..body.len() - 1].iter().all(|b| matches!(b, 0x20..=0x7e)) { return None; }
    let arrow = body.iter().position(|&b| b == b'>')?;
    let sender = &body[..arrow];
    if sender.len() < 3 || sender.len() > 10 { return None; }
    let mut parts = sender.split(|&b| b == b'-');
    let base = parts.next()?;
    if base.len() < 3 || base.len() > 8 || !base.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) { return None; }
    let ssid = parts.next();
    if let Some(ssid) = ssid {
        if parts.next().is_some() || !(matches!(ssid, [b'A'..=b'Z']) || matches!(number(ssid), Some(1..=15))) { return None; }
    }
    if let Some(source) = source {
        let end = source[..7].iter().position(|&b| b == b' ').unwrap_or(7);
        if source[7] != b' ' && source[7] != 0 {
            // AE5PL D-PRS white paper: the eighth D-STAR character maps to a
            // hyphen suffix, except a seven-character base appends it directly.
            if end == 7 {
                if sender != source { return None; }
            } else if base != &source[..end] || ssid != Some(&source[7..]) { return None; }
        // JARL 6.8 also allows numeric operation IDs 1-15. They do not infer a
        // D-STAR module when the checked RF header's eighth character is blank.
        } else if base != &source[..end] || ssid.is_some_and(|s| !matches!(number(s), Some(1..=15))) {
            return None;
        }
    }
    let colon = body.iter().position(|&b| b == b':')?;
    if colon <= arrow + 1 { return None; }
    let info = &body[colon + 1..body.len() - 1];
    let at = match info.first()? {
        b'!' | b'=' => 1,
        b'/' | b'@' => {
            let stamp = info.get(1..8)?;
            if !matches!(stamp[6], b'z' | b'h') || !stamp[..6].iter().all(|b| b.is_ascii_digit() || *b == b'_') { return None; }
            8
        }
        _ => return None,
    };
    let position = info.get(at..at + 19)?;
    Some((coordinate(&position[..7], 2, position[7])?, coordinate(&position[9..17], 3, position[17])?))
}

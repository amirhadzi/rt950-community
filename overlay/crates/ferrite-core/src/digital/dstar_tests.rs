use super::*;
use std::{vec::Vec, format};

// Independent JARL test encoder and provisional analog model, shared with the modem's
// tests only. This file is never compiled into firmware.
#[path = "../../../../digimodes/udstar/tests/support/mod.rs"]
mod air_fixture;

fn header(source: [u8; 8]) -> Header {
    Header { flags: [0; 3], rpt2: *b"TEST   G", rpt1: *b"TEST   B", destination: *b"CQCQCQ  ",
        source, suffix: *b"DEMO", corrected_bits: 0, inverted: false }
}

fn block(g: &mut Gathered, mini: u8, bytes: &[u8]) -> bool {
    let mut data = [b'f'; 5];
    data[..bytes.len()].copy_from_slice(bytes);
    g.take(Event::Block(Block { mini, bytes: data }))
}

fn text(g: &mut Gathered, message: &[u8; 20]) -> usize {
    message.chunks(5).enumerate().filter(|(i, part)| block(g, 0x40 + *i as u8, part)).count()
}

fn line(g: &mut Gathered, bytes: &[u8]) -> usize {
    bytes.chunks(5).filter(|part| block(g, 0x30 + part.len() as u8, part)).count()
}

// A bit-at-a-time, forward 0x1021 reference keeps test checks independent of the
// production reflected loop. Reverse input/output, then complement the output.
fn test_crc(bytes: &[u8]) -> u16 {
    let mut value = 0xffffu16;
    for &byte in bytes {
        for bit in 0..8 {
            let high = (value >> 15) ^ u16::from((byte >> bit) & 1);
            value <<= 1;
            if high != 0 { value ^= 0x1021; }
        }
    }
    !value.reverse_bits()
}

fn raw_header(h: Header) -> [u8; 41] {
    let mut bytes = [0; 41];
    let mut at = 0;
    for field in [&h.flags[..], &h.rpt2, &h.rpt1, &h.destination, &h.source, &h.suffix] {
        bytes[at..at + field.len()].copy_from_slice(field);
        at += field.len();
    }
    let crc = test_crc(&bytes[..39]);
    bytes[39..].copy_from_slice(&crc.to_le_bytes());
    bytes
}

fn repeated(g: &mut Gathered, bytes: &[u8; 41]) -> usize {
    bytes.chunks(5).filter(|part| block(g, 0x50 + part.len() as u8, part)).count()
}

fn nmea(body: &[u8]) -> Vec<u8> {
    let check = body.iter().fold(0u8, |v, &b| v ^ b);
    let mut line = Vec::from(b"$".as_slice());
    line.extend_from_slice(body);
    line.extend_from_slice(format!("*{check:02X}\r").as_bytes());
    line
}

fn dprs(body: &[u8]) -> Vec<u8> {
    let mut line = format!("$$CRC{:04X},", test_crc(body)).into_bytes();
    line.extend_from_slice(body);
    line
}

const RMC: &[u8] = b"GPRMC,120000.00,A,5124.0000,N,00012.0000,W,0.0,0.0,111226,,,A";
const GGA: &[u8] = b"GPGGA,120000.00,5124.0000,N,00012.0000,W,1,08,1.0,0.0,M,0.0,M,,";
const POSITION: (i32, i32) = (51_400_000, -200_000);
const MESSAGE: &[u8; 20] = b"SYNTHETIC TEST ONLY ";

#[test]
fn ordered_text_and_header_refresh_preserve_complete_fields() {
    let mut g = Gathered::new();
    let h = header(*b"N0TEST  ");
    assert!(g.take(Event::Header(h)));
    assert_eq!(text(&mut g, MESSAGE), 1);
    assert_eq!(line(&mut g, &nmea(RMC)), 1);
    assert_eq!(g.call.message, *MESSAGE);
    assert_eq!(g.call.position, Some(POSITION));
    assert_eq!(repeated(&mut g, &raw_header(h)), 1);
    assert_eq!(g.call.message, *MESSAGE);
    assert_eq!(g.call.position, Some(POSITION));
    // Every complete repetition refreshes the UI after a possible dropped queue record.
    assert_eq!(text(&mut g, MESSAGE), 1);
}

#[test]
fn message_loss_reorder_duplicates_and_interleaving_cannot_splice() {
    for sequence in [&[0, 2, 3][..], &[1, 2, 3], &[0, 1, 1, 2, 3], &[3, 2, 1, 0]] {
        let mut g = Gathered::new();
        for &part in sequence { assert!(!block(&mut g, 0x40 + part, b"WRONG")); }
        assert_eq!(g.call.message, [0; 20]);
        assert_eq!(text(&mut g, MESSAGE), 1);
        assert_eq!(g.call.message, *MESSAGE);
    }
    let mut g = Gathered::new();
    block(&mut g, 0x40, b"FIRST");
    block(&mut g, 0x66, b"fffff");
    for part in 1..4 { assert!(!block(&mut g, 0x40 + part, b"WRONG")); }
    assert_eq!(g.call.message, [0; 20]);
}

#[test]
fn gap_end_header_and_full_identity_changes_drop_old_data() {
    for boundary in [Event::Gap, Event::End, Event::Header(header(*b"N1TEST  "))] {
        let mut g = Gathered::new();
        g.take(Event::Header(header(*b"N0TEST  ")));
        text(&mut g, MESSAGE);
        line(&mut g, &nmea(RMC));
        block(&mut g, 0x40, b"FIRST");
        line(&mut g, b"$GPRMC,");
        block(&mut g, 0x55, &[0; 5]);
        g.take(boundary);
        assert_eq!(g.call.message, [0; 20]);
        assert_eq!(g.call.position, None);
        assert_eq!((g.line_len, g.header_len, g.next_message), (0, 0, 0));
        for part in 1..4 { assert!(!block(&mut g, 0x40 + part, b"WRONG")); }
        text(&mut g, MESSAGE);
        if !matches!(boundary, Event::Header(_)) { assert_eq!(g.call.source, [0; 8]); }
    }
    let mut g = Gathered::new();
    let mut h = header(*b"N0TEST  ");
    g.take(Event::Header(h));
    text(&mut g, MESSAGE);
    h.suffix = *b"NEW ";
    assert_eq!(repeated(&mut g, &raw_header(h)), 1);
    assert_eq!(g.call.message, [0; 20]);
}

#[test]
fn repeated_header_crc_truncation_and_wrong_length_are_rejected() {
    let valid = raw_header(header(*b"N0TEST  "));
    for at in 0..41 {
        let mut bad = valid;
        bad[at] ^= 1;
        let mut g = Gathered::new();
        assert_eq!(repeated(&mut g, &bad), 0);
        assert_eq!(g.call, DstarCall::NONE);
        assert_eq!(repeated(&mut g, &valid), 1);
    }
    for length in 0..41 {
        let mut g = Gathered::new();
        for part in valid[..length].chunks(5) { assert!(!block(&mut g, 0x50 + part.len() as u8, part)); }
        g.take(Event::Gap);
        assert_eq!(repeated(&mut g, &valid), 1);
    }
    let mut g = Gathered::new();
    for _ in 0..9 { assert!(!block(&mut g, 0x55, &[0; 5])); }
    assert_eq!(g.call, DstarCall::NONE);
}

#[test]
fn nmea_checks_checksum_fix_ranges_and_hemispheres() {
    assert_eq!(position::nmea(&nmea(RMC)), Some(POSITION));
    assert_eq!(position::nmea(&nmea(GGA)), Some(POSITION));
    for body in [
        b"GPRMC,120000,A,5124.00,N,00012.00,W,0,0,111226,,,N".as_slice(),
        b"GPRMC,120000,V,5124.00,N,00012.00,W,0,0,111226,,,A",
        b"GPGGA,120000,5124.00,N,00012.00,W,0,08,1,0,M,0,M,,",
        b"GPGGA,120000,5160.00,N,00012.00,W,1,08,1,0,M,0,M,,",
        b"GPGGA,120000,9124.00,N,00012.00,W,1,08,1,0,M,0,M,,",
        b"GPGGA,120000,9000.01,N,00012.00,W,1,08,1,0,M,0,M,,",
        b"GPGGA,120000,5124.00,E,00012.00,W,1,08,1,0,M,0,M,,",
        b"GPGGA,120000,5124.00,N,18000.01,E,1,08,1,0,M,0,M,,",
        b"GPGGA,250000,5124.00,N,00012.00,W,1,08,1,0,M,0,M,,",
        b"GPGGA,120000,5124.00,N,00012.00,W,1",
    ] { assert_eq!(position::nmea(&nmea(body)), None, "{body:?}"); }
    let valid = nmea(RMC);
    for end in 0..valid.len() { assert_eq!(position::nmea(&valid[..end]), None); }
    let mut bad = valid.clone(); bad[10] ^= 1;
    assert_eq!(position::nmea(&bad), None);
    let southern = nmea(b"GNGGA,120000,9000.000000,S,18000.000000,E,1,08,1,0,M,0,M,,");
    assert_eq!(position::nmea(&southern), Some((-90_000_000, 180_000_000)));
}

#[test]
fn checked_no_fix_clears_previous_position_but_corruption_does_not() {
    let mut g = Gathered::new();
    line(&mut g, &nmea(RMC));
    let mut bad = nmea(GGA); bad[12] ^= 1;
    assert_eq!(line(&mut g, &bad), 0);
    assert_eq!(g.call.position, Some(POSITION));
    let no_fix = nmea(b"GPRMC,120000,V,,,,,,,111226,,,N");
    assert_eq!(line(&mut g, &no_fix), 1);
    assert_eq!(g.call.position, None);
    line(&mut g, &nmea(GGA));
    let no_fix = nmea(b"GPGGA,120000,,,,,0,00,,,,,,,");
    assert_eq!(line(&mut g, &no_fix), 1);
    assert_eq!(g.call.position, None);
}

#[test]
fn dprs_crc_includes_cr_and_matches_the_station() {
    assert_eq!(position::crc(b"123456789"), 0x906e);
    assert_eq!(test_crc(b"123456789"), 0x906e);
    let body = b"N0TEST-A>APTEST,DSTAR*:!5124.00N/00012.00W>TEST\r";
    let valid = dprs(body);
    assert_eq!(position::dprs(&valid, Some(b"N0TEST A")), Some(POSITION));
    assert_eq!(position::dprs(&valid, Some(b"N1TEST  ")), None);
    assert_eq!(position::dprs(&valid, Some(b"N0TEST B")), None);
    assert_eq!(position::dprs(&valid, Some(b"N0TEST  ")), None);
    assert_eq!(position::dprs(&valid, None), Some(POSITION));
    let mut lower = valid.clone(); lower[5..9].make_ascii_lowercase();
    assert_eq!(position::dprs(&lower, None), Some(POSITION));
    for end in 0..valid.len() { assert_eq!(position::dprs(&valid[..end], None), None); }
    let mut bad = valid.clone(); bad[11] ^= 1;
    assert_eq!(position::dprs(&bad, None), None);
    let mut newline = valid.clone(); newline.push(b'\n');
    assert_eq!(position::dprs(&newline, None), None);
    let mut wrong = dprs(&body[..body.len() - 1]); wrong.push(b'\r');
    assert_eq!(position::dprs(&wrong, None), None);
    assert_eq!(position::dprs(&dprs(b"N0TEST>APTEST,DSTAR*:/111200z5124.00N/00012.00W>\r"), None), Some(POSITION));
    assert_eq!(position::dprs(&dprs(b"N0TEST>APTEST,DSTAR*:!51 4.00N/00012.00W>\r"), None), None);
    let long = dprs(b"N0TESTXA>APTEST,DSTAR*:!5124.00N/00012.00W>\r");
    assert_eq!(position::dprs(&long, Some(b"N0TESTXA")), Some(POSITION));
    assert_eq!(position::dprs(&long, Some(b"N0TESTXB")), None);
    let numeric = dprs(b"N0TEST-12>APTEST,DSTAR*:!5124.00N/00012.00W>\r");
    assert_eq!(position::dprs(&numeric, Some(b"N0TEST  ")), Some(POSITION));
    let dollar = dprs(b"N0TEST>APTEST,DSTAR*:!5124.00N/00012.00W>Cost $0\r");
    let mut g = Gathered::new();
    assert_eq!(line(&mut g, &dollar), 1);
}

#[test]
fn line_overflow_packet_loss_and_idle_expiry_recover_only_at_a_new_start() {
    let mut g = Gathered::new();
    line(&mut g, b"$");
    line(&mut g, &[b'A'; 250]);
    assert_eq!(g.line_len, 0);
    assert_eq!(line(&mut g, &nmea(RMC)), 1);
    g.clear();
    let sentence = nmea(RMC);
    line(&mut g, &sentence[..15]);
    line(&mut g, &[0x80]); // JARL packet-loss replacement cannot be joined into a sentence.
    assert_eq!(line(&mut g, &sentence[15..]), 0);
    assert_eq!(g.call.position, None);
    line(&mut g, &sentence[..15]);
    for _ in 0..65 { block(&mut g, 0x66, b"fffff"); }
    assert_eq!(line(&mut g, &sentence[15..]), 0);
    assert_eq!(line(&mut g, &sentence), 1);
    // A CRLF transport tail does not pollute the next sentence.
    line(&mut g, b"\n");
    assert_eq!(line(&mut g, &sentence), 1);
}

#[test]
fn gatherer_is_bounded_and_decoder_silence_is_empty() {
    std::eprintln!("DstarCall={} Gathered={} Receiver={} Decoder={} Event={}",
        core::mem::size_of::<DstarCall>(), core::mem::size_of::<Gathered>(),
        core::mem::size_of::<Receiver>(), core::mem::size_of::<crate::decoders::Decoder>(),
        core::mem::size_of::<crate::digital::Event>());
    assert_eq!(core::mem::size_of::<DstarCall>(), 48);
    assert!(core::mem::size_of::<Gathered>() <= 384);
    let mut receiver = Receiver::new();
    for _ in 0..200 { receiver.push(&[0; 192], |_| panic!("silent data")); }
    receiver.reset();
    receiver.push(&[0; 192], |_| panic!("stale data"));
}

fn slow_air(blocks: &[[u8; 6]]) -> Vec<u8> {
    let mut bits = Vec::new();
    let mut data = blocks.iter().flat_map(|b| [[b[0], b[1], b[2]], [b[3], b[4], b[5]]]);
    let frames = blocks.len().div_ceil(10) * 21 + 1;
    let mut seed = 0x3579_acdfu32;
    for frame in 0..frames {
        for _ in 0..72 {
            seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
            bits.push((seed >> 7) as u8 & 1);
        }
        if frame % 21 == 0 {
            bits.extend(b"101010101011010001101000".iter().map(|b| b - b'0'));
        } else {
            let bytes = data.next().unwrap_or([0x66; 3]);
            let mut half: Vec<u8> = bytes.iter().flat_map(|b| (0..8).map(move |i| (b >> i) & 1)).collect();
            air_fixture::scramble(&mut half);
            bits.extend(half);
        }
    }
    bits.extend([0; 72]);
    bits.extend((0..32).map(|i| 1 - (i & 1)));
    bits.extend(b"0001001101011110".iter().map(|b| b - b'0'));
    bits
}

fn wire_block(mini: u8, bytes: &[u8]) -> [u8; 6] {
    let mut out = [0x66; 6]; out[0] = mini; out[1..1 + bytes.len()].copy_from_slice(bytes); out
}

#[test]
fn handset_model_pcm_to_callsign_text_and_gps_and_coalesced_snapshot() {
    let h = raw_header(header(*b"N0TEST  "));
    let mut blocks = Vec::new();
    // No-data breaks an unfinished message in the real modem stream too.
    blocks.push(wire_block(0x40, b"WRONG"));
    blocks.push([0x66; 6]);
    for i in 1..4 { blocks.push(wire_block(0x40 + i, b"WRONG")); }
    blocks.extend([[0x66; 6]; 5]);
    for (i, part) in MESSAGE.chunks(5).enumerate() { blocks.push(wire_block(0x40 + i as u8, part)); }
    blocks.extend([[0x66; 6]; 6]);
    for part in h.chunks(5) { blocks.push(wire_block(0x50 + part.len() as u8, part)); }
    blocks.push([0x66; 6]);
    let gps = dprs(b"N0TEST>APTEST,DSTAR*:!5124.00N/00012.00W>MODEL ONLY\r");
    for part in gps.chunks(5) { blocks.push(wire_block(0x30 + part.len() as u8, part)); }
    let mut air = air_fixture::frame(&h);
    air.extend(slow_air(&blocks));
    let pcm = air_fixture::radtel_audio(&air, 0, 500.0, 2.0, 0.0, false, [1.0; 3]);
    let mut receiver = Receiver::new();
    let mut calls = Vec::new();
    for chunk in pcm.chunks(173) { receiver.push(chunk, |call| calls.push(call)); }
    assert!(calls.iter().all(|call| call.message == [0; 20] || call.message == *MESSAGE));
    let expected = DstarCall { source: *b"N0TEST  ", destination: *b"CQCQCQ  ", message: *MESSAGE, position: Some(POSITION) };
    assert_eq!(calls.last(), Some(&expected));
    receiver.reset();
    calls.clear();
    receiver.push(&pcm, |call| calls.push(call));
    assert_eq!(calls, [expected], "one final snapshot per input block");
}

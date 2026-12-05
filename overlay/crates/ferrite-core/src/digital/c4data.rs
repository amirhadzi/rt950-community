//! C4FM callsigns and position, receive only: what a Fusion transmission says about itself beside the voice.
//!
//! On the adaptive receiver the speech build uses. The plain slicer gives no frame at all through this radio's
//! audio path (the PC model of it, at any level); the adaptive one gives every frame's data unit there.

use uc4fm::{AdaptiveReceiver, Header, Scratch, Unit};

/// One station's transmission as far as it has been received. A field is zero until then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct C4fmCall {
    /// The last frame's data type: 0 V/D type 1, 1 data, 2 V/D type 2 (DN), 3 voice full rate (VW).
    pub data_type: u8,
    pub source: [u8; 10],
    /// A callsign or group; in radio ID mode the destination's ID and then the source's, five bytes each.
    pub destination: [u8; 10],
    /// The repeater or node the signal came down from: spaces on a direct signal.
    pub downlink: [u8; 10],
    /// Latitude and longitude in millionths of a degree, north and east positive.
    pub position: Option<(i32, i32)>,
}

impl C4fmCall {
    pub const NONE: Self = Self { data_type: 0, source: [0; 10], destination: [0; 10], downlink: [0; 10], position: None };
}

/// The receiver and what it has gathered of the transmission in progress.
pub struct Receiver {
    modem: AdaptiveReceiver,
    scratch: Scratch,
    gathered: Gathered,
}

struct Gathered {
    call: C4fmCall,
    /// DT1 and DT2 of V/D type 2 (Table 4-4), and which of them this pass of the frame numbers has brought.
    dt: [u8; 20],
    have: u8,
}

impl Receiver {
    pub const fn new() -> Self {
        Self { modem: AdaptiveReceiver::new(), scratch: Scratch::new(), gathered: Gathered { call: C4fmCall::NONE, dt: [0; 20], have: 0 } }
    }

    /// After a retune or a gap in the samples: the modem in place, and nothing kept of the last station.
    pub fn reset(&mut self) {
        self.modem.reset();
        self.gathered = Gathered { call: C4fmCall::NONE, dt: [0; 20], have: 0 };
    }

    /// 24 kHz discriminator samples. `found` gets the transmission whenever a frame adds to it, and once every
    /// pass of the frame numbers besides, so that a reader who lost one hears it again within a second.
    pub fn push(&mut self, pcm: &[i16], mut found: impl FnMut(C4fmCall)) {
        let Self { modem, scratch, gathered } = self;
        modem.push_frames(pcm, |frame| {
            let unit = frame.data(scratch, false);
            if gathered.take(&frame.header, unit.as_ref()) {
                found(gathered.call);
            }
        });
    }
}

impl Gathered {
    /// One frame's CRC-checked FICH and its first data unit, if that passed its own CRC. True when the
    /// transmission is worth showing again.
    fn take(&mut self, header: &Header, unit: Option<&Unit>) -> bool {
        if header.frame_type == 3 {
            return false; // the test channel carries no station
        }
        let before = self.call;
        self.call.data_type = header.data_type;
        let rolling = header.frame_type == 1 && header.data_type == 2;
        if rolling && header.frame_number == 0 {
            self.have = 0;
        }
        if let Some(unit) = unit {
            let ten = |at: usize| {
                let mut field = [0; 10];
                field.copy_from_slice(&unit.bytes[at..at + 10]);
                field
            };
            if rolling {
                // Table 4-4: destination, source, downlink, uplink, the remarks, DT1, DT2.
                match header.frame_number {
                    0 => self.call.destination = ten(0),
                    1 => self.source(ten(0)),
                    2 => self.call.downlink = ten(0),
                    6 | 7 => {
                        let half = usize::from(header.frame_number - 6);
                        self.dt[10 * half..10 * half + 10].copy_from_slice(&unit.bytes[..10]);
                        self.have |= 1 << half;
                        if self.have == 3 {
                            if let Some(place) = position(&self.dt) {
                                self.call.position = Some(place);
                            }
                        }
                    }
                    _ => {}
                }
            } else if header.frame_type != 1 || header.frame_number == 0 {
                // CSD1, destination then source: every header and terminator, and the first frame of V/D
                // type 1 and of Data FR (Tables 4-3 and 4-5). Voice FR frames gave no unit.
                self.source(ten(10));
                self.call.destination = ten(0);
            }
        }
        self.call != before || (header.frame_type == 1 && header.frame_number == header.frame_total)
    }

    /// Another station: nothing of the last one is left beside its callsign. A destination that arrived before
    /// the first source (V/D type 2 sends it a frame earlier) is this station's and stays.
    fn source(&mut self, source: [u8; 10]) {
        if self.call.source != source {
            let destination = if self.call.source == [0; 10] { self.call.destination } else { [0; 10] };
            self.call = C4fmCall { data_type: self.call.data_type, source, destination, ..C4fmCall::NONE };
            self.have = 0;
        }
    }
}

/// The position in DT1 and DT2 of a V/D type 2 transmission, as (latitude, longitude) in millionths of a degree.
///
/// Yaesu's specification leaves the DT bytes to the radio. This is what a public recording of a Yaesu mobile
/// carries (its position decodes to a plausible place for its callsign): APRS Mic-E's six latitude characters at
/// bytes 5 to 10 (digits, with 'P' to 'Y' for a digit whose flag is set: north, longitude offset, west), then
/// Mic-E's longitude degrees, minutes and hundredths, each plus 28. Anything that is not exactly that is no
/// position: a radio without a fix, another maker's layout, or the block of another kind of data.
pub fn position(dt: &[u8; 20]) -> Option<(i32, i32)> {
    let mut digit = [0i32; 6];
    let mut flag = [false; 6];
    for (i, &byte) in dt[5..11].iter().enumerate() {
        if !matches!(byte >> 4, 3 | 5) || byte & 15 > 9 {
            return None;
        }
        digit[i] = i32::from(byte & 15);
        flag[i] = byte >> 4 == 5;
    }
    let [degrees, minutes, hundredths] = [0, 2, 4].map(|i| digit[i] * 10 + digit[i + 1]);
    if degrees > 89 || minutes > 59 {
        return None;
    }
    let mut latitude = degrees * 1_000_000 + (minutes * 100 + hundredths) * 500 / 3;
    if !flag[3] {
        latitude = -latitude;
    }
    let [d, m, h] = [11, 12, 13].map(|i| i32::from(dt[i]) - 28);
    if d < 0 || m < 0 || h < 0 || d > 99 || m > 99 || h > 99 {
        return None;
    }
    // APRS 1.0.1 chapter 10: the offset adds 100 degrees, 180 to 189 mean 100 to 109 and 190 to 199 mean 0 to 9;
    // minutes of 60 and up mean 0 to 9.
    let degrees = match d + if flag[4] { 100 } else { 0 } {
        d @ 180..=189 => d - 80,
        d @ 190..=199 => d - 190,
        d => d,
    };
    let minutes = if m >= 60 { m - 60 } else { m };
    if degrees > 179 || minutes > 59 {
        return None;
    }
    let mut longitude = degrees * 1_000_000 + (minutes * 100 + h) * 500 / 3;
    if flag[5] {
        longitude = -longitude;
    }
    // All zeros is a receiver without a fix, not a station in the Gulf of Guinea.
    (latitude != 0 || longitude != 0).then_some((latitude, longitude))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(frame_type: u8, data_type: u8, frame_number: u8, frame_total: u8) -> Header {
        Header {
            raw: [0; 4], frame_type, data_type, frame_number, frame_total, block_number: 0, block_total: 0,
            callsign_type: 2, call_mode: 0, narrow: false, routing: 0, internet: false, squelch_enabled: false,
            squelch_code: 0, inverted: false, sync_errors: 0, convolution_cost: 0, golay_corrected: 0,
        }
    }

    fn unit(bytes: &[u8]) -> Unit {
        let mut unit = Unit { bytes: [0; 20], len: bytes.len() as u8, corrected: 0 };
        unit.bytes[..bytes.len()].copy_from_slice(bytes);
        unit
    }

    fn fresh() -> Gathered {
        Gathered { call: C4fmCall::NONE, dt: [0; 20], have: 0 }
    }

    /// APRS 1.0.1 chapter 10, the transmit side: degrees and hundredths of minutes in, the nine bytes out.
    fn mic_e(lat: (u8, u8, u8, bool), lon: (u8, u8, u8, bool)) -> [u8; 9] {
        let digits = [lat.0 / 10, lat.0 % 10, lat.1 / 10, lat.1 % 10, lat.2 / 10, lat.2 % 10];
        let offset = lon.0 < 10 || lon.0 >= 100;
        let set = [false, false, false, lat.3, offset, lon.3];
        let mut out = [0; 9];
        for i in 0..6 {
            out[i] = if set[i] { b'P' + digits[i] } else { b'0' + digits[i] };
        }
        out[6] = 28 + match lon.0 {
            0..=9 => lon.0 + 90,
            10..=99 => lon.0,
            100..=109 => lon.0 - 20,
            _ => lon.0 - 100,
        };
        out[7] = 28 + if lon.1 < 10 { lon.1 + 60 } else { lon.1 };
        out[8] = 28 + lon.2;
        out
    }

    fn block(place: [u8; 9]) -> [u8; 20] {
        let mut dt = [0x20; 20];
        dt[5..14].copy_from_slice(&place);
        dt
    }

    #[test]
    fn positions_decode_in_every_longitude_band_and_hemisphere() {
        for (lat, lon, expected) in [
            ((12, 34, 56, true), (0, 7, 50, false), (12_576_000, 125_000)),
            ((12, 34, 56, false), (9, 59, 99, true), (-12_576_000, -9_999_833)),
            ((0, 0, 1, true), (10, 0, 0, false), (166, 10_000_000)),
            ((45, 0, 0, true), (99, 30, 0, true), (45_000_000, -99_500_000)),
            ((89, 59, 99, false), (100, 9, 0, false), (-89_999_833, 100_150_000)),
            ((33, 51, 36, false), (109, 10, 25, false), (-33_856_000, 109_170_833)),
            ((35, 40, 0, true), (139, 45, 0, false), (35_666_666, 139_750_000)),
            ((0, 0, 0, true), (179, 59, 99, true), (0, -179_999_833)),
        ] {
            assert_eq!(position(&block(mic_e(lat, lon))), Some(expected), "{lat:?} {lon:?}");
        }
    }

    #[test]
    fn anything_else_in_the_block_is_no_position() {
        let good = block(mic_e((12, 34, 56, true), (123, 45, 67, false)));
        assert!(position(&good).is_some());
        // every latitude character: a control byte, punctuation, a letter outside 'P' to 'Y', the next column
        for at in 5..11 {
            for bad in [0x00, 0x20, 0x2f, 0x3a, 0x41, 0x4c, 0x5a, 0x60, 0x7f, 0xb5] {
                let mut dt = good;
                dt[at] = bad;
                assert_eq!(position(&dt), None, "byte {at} = {bad:#x}");
            }
        }
        for at in 11..14 {
            for bad in [0, 27, 128, 255] {
                let mut dt = good;
                dt[at] = bad;
                assert_eq!(position(&dt), None, "byte {at} = {bad}");
            }
        }
        // 90 degrees and up, 60 minutes and up
        let mut dt = good;
        dt[5] = b'9';
        assert_eq!(position(&dt), None);
        dt = good;
        dt[7] = b'6';
        assert_eq!(position(&dt), None);
        // no fix, and the blocks other data would leave
        assert_eq!(position(&block(mic_e((0, 0, 0, false), (0, 0, 0, false)))), None);
        for fill in [0x00, 0x20, 0x2a, 0xff] {
            assert_eq!(position(&[fill; 20]), None);
        }
    }

    #[test]
    fn a_dn_transmission_gathers_field_by_field() {
        let mut g = fresh();
        let place = mic_e((12, 34, 56, true), (123, 45, 67, false));
        let mut dt = [0x20; 20];
        dt[5..14].copy_from_slice(&place);
        // joined in the middle of a pass: the fields come as their frames do
        assert!(g.take(&header(1, 2, 4, 7), Some(&unit(b"          "))));
        assert_eq!(g.call, C4fmCall { data_type: 2, ..C4fmCall::NONE });
        assert!(!g.take(&header(1, 2, 5, 7), Some(&unit(b"          "))));
        // half a position from a pass whose first half was missed is not a position
        assert!(!g.take(&header(1, 2, 6, 7), None));
        assert!(g.take(&header(1, 2, 7, 7), Some(&unit(&dt[10..]))));
        assert_eq!(g.call.position, None);
        assert!(g.take(&header(1, 2, 0, 7), Some(&unit(b"ALL       "))));
        assert!(g.take(&header(1, 2, 1, 7), Some(&unit(b"N0TEST    "))));
        assert_eq!((g.call.source, g.call.destination), (*b"N0TEST    ", *b"ALL       "));
        assert!(g.take(&header(1, 2, 2, 7), Some(&unit(b"N0RPT     "))));
        assert!(!g.take(&header(1, 2, 3, 7), Some(&unit(b"N0RPT     "))));
        assert!(!g.take(&header(1, 2, 6, 7), Some(&unit(&dt[..10]))));
        assert!(g.take(&header(1, 2, 7, 7), Some(&unit(&dt[10..]))));
        let whole = C4fmCall { data_type: 2, source: *b"N0TEST    ", destination: *b"ALL       ", downlink: *b"N0RPT     ",
            position: Some((12_576_000, 123_761_166)) };
        assert_eq!(g.call, whole);
        // a pass that adds nothing is shown once, at its last frame; a frame whose unit failed changes nothing
        for number in 0..7 {
            assert!(!g.take(&header(1, 2, number, 7), None), "frame {number}");
        }
        assert!(g.take(&header(1, 2, 7, 7), None));
        assert_eq!(g.call, whole);
        // the terminator repeats CSD1
        assert!(!g.take(&header(2, 2, 0, 7), Some(&unit(b"ALL       N0TEST    "))));
        assert_eq!(g.call, whole);
    }

    #[test]
    fn another_station_keeps_nothing_of_the_last() {
        let mut g = fresh();
        assert!(g.take(&header(0, 2, 0, 7), Some(&unit(b"ALL       N0TEST    "))));
        assert!(g.take(&header(1, 2, 2, 7), Some(&unit(b"N0RPT     "))));
        g.call.position = Some((1, 2));
        // its header was missed: the source in frame 1 is the first sign of it
        assert!(g.take(&header(1, 2, 0, 6), Some(&unit(b"N0OTHER   "))));
        assert!(g.take(&header(1, 2, 1, 6), Some(&unit(b"N0CALL    "))));
        assert_eq!(g.call, C4fmCall { data_type: 2, source: *b"N0CALL    ", ..C4fmCall::NONE });
        // a voice full rate transmission has callsigns in its header alone
        assert!(g.take(&header(0, 3, 0, 0), Some(&unit(b"CQCQCQ    N0WIDE    "))));
        assert_eq!(g.call, C4fmCall { data_type: 3, source: *b"N0WIDE    ", destination: *b"CQCQCQ    ", ..C4fmCall::NONE });
        assert!(!g.take(&header(1, 3, 1, 0), None));
        // V/D type 1 and Data FR: CSD1 in the first frame, other things after it
        assert!(g.take(&header(1, 0, 0, 2), Some(&unit(b"CQCQCQ    N0TYPE1   "))));
        assert!(!g.take(&header(1, 0, 1, 2), Some(&unit(b"N0DOWN    N0UP      "))));
        assert_eq!(g.call.source, *b"N0TYPE1   ");
        assert!(g.take(&header(1, 1, 0, 1), Some(&unit(b"N0TEST    N0DATA    "))));
        assert_eq!((g.call.source, g.call.destination, g.call.data_type), (*b"N0DATA    ", *b"N0TEST    ", 1));
        // the test channel is nobody
        assert!(!g.take(&header(3, 2, 1, 7), Some(&unit(b"N0BODY    "))));
        assert_eq!(g.call.source, *b"N0DATA    ");
    }

    /// A private recording through the whole chain: C4FM_SAMPLE names 24 kHz mono signed 16-bit samples. Counts
    /// only, unless C4FM_SHOW is set (the callsign and position are the station's: keep them off shared logs).
    #[test]
    #[ignore = "needs a recording"]
    fn recording() {
        let path = std::env::var("C4FM_SAMPLE").expect("C4FM_SAMPLE");
        let bytes = std::fs::read(path).unwrap();
        let pcm: std::vec::Vec<i16> = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let mut receiver = std::boxed::Box::new(Receiver::new());
        let (mut events, mut last) = (0, C4fmCall::NONE);
        for block in pcm.chunks(192) {
            receiver.push(block, |call| {
                events += 1;
                last = call;
            });
        }
        let known = |field: &[u8; 10]| field.iter().any(|&b| b != 0 && b != b' ');
        std::println!("events={events} data_type={} source={} destination={} downlink={} position={}", last.data_type,
            known(&last.source), known(&last.destination), known(&last.downlink), last.position.is_some());
        if std::env::var("C4FM_SHOW").is_ok() {
            let text = |field: &[u8; 10]| std::string::String::from_utf8_lossy(field).into_owned();
            std::println!("{} > {} via {} at {:?}", text(&last.source), text(&last.destination), text(&last.downlink), last.position);
        }
        assert!(events > 0);
    }
}

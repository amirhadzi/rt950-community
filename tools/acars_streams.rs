//! Deterministic paired MSK streams for acars_replay.py, with one receiver per stream.
#![allow(dead_code)]
extern crate self as udsp;
mod freq { pub type Freq10 = u32; }
mod frontend;
mod trig;
mod acars;
mod direct;
mod soft;

use std::f64::consts::TAU;

// Each row is one numbered downlink. Last row exceeds JOIN_MAX but not the log pool.
const LENGTHS: [&[usize]; 4] = [&[24, 28], &[90, 106, 68], &[210, 190], &[180, 180, 180]];
const STARTS: [usize; 4] = [0, 2, 5, 7];
const BLOCKS: usize = 10;
const HZ: u32 = 24_000;
const FREQ: u32 = 13_155_000; // Synthetic log metadata only.

struct Rand(u32);
impl Rand {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        self.0
    }
    fn sample(&mut self) -> f64 {
        self.next() as f64 / 2147483648.0 - 1.0
    }
}

struct Block {
    body: Vec<u8>,
    frame: Vec<u8>,
}

fn messages(seed: u32) -> Vec<Block> {
    let mut rng = Rand(seed.wrapping_mul(0x9e3779b9));
    let mut blocks = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (g, lengths) in LENGTHS.iter().enumerate() {
        assert_eq!(blocks.len(), STARTS[g]);
        for (i, &len) in lengths.iter().enumerate() {
            // Use a unique, deterministic CRC for every block of this stream.
            loop {
                let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 -/.\r\n";
                let mut body = b"#M1B".to_vec();
                body.extend((4..len).map(|_| alphabet[(rng.next() >> 16) as usize % alphabet.len()]));
                let mut buf = [0; soft::FRAME_MAX + 1];
                let n = acars::encode(&acars::Fields {
                    mode:b'2', reg:b".TEST01", ack:acars::NAK, label:*b"H1",
                    block:b'0'+blocks.len() as u8, msgno:&[b'M', b'1', b'0'+g as u8, b'A'+i as u8],
                    flight:b"ZZ0001", text:&body, more:i+1 < lengths.len(),
                }, &mut buf);
                assert!(n > 0);
                let frame = buf[..n-1].to_vec(); // The decoder excludes DEL.
                let parsed = acars::parse(&frame).unwrap();
                assert!(parsed.crc_ok && parsed.parity == 0 && parsed.text() == body);
                if seen.insert(parsed.crc) {
                    blocks.push(Block {body,frame});
                    break;
                }
            }
        }
    }
    assert_eq!(blocks.len(), BLOCKS);
    blocks
}

fn tones(frame: &[u8]) -> Vec<f64> {
    let mut bytes = vec![0xff; 16];
    bytes.extend([acars::with_parity(b'+'),acars::with_parity(b'*'),acars::SYN,acars::SYN,acars::SOH]);
    bytes.extend_from_slice(frame);
    bytes.push(acars::DEL);
    let mut prev = 1;
    let mut result = Vec::new();
    for b in bytes {
        for i in 0..8 {
            let bit = (b >> i) & 1;
            result.push(if bit != prev { 1200.0 } else { 2400.0 });
            prev = bit;
        }
    }
    result
}

fn audio(seed: u32, profile: &str, blocks: &[Block]) -> Vec<i16> {
    let (noise, interference, filter) = match profile {
        "clean" => (0., 0., false),
        "noise" => (18_000., 0., false),
        "filtered" => (14_000., 0., true),
        "tone" => (12_000., 3_000., true),
        "drift" => (12_000., 0., true),
        _ => unreachable!(),
    };
    let mut rng = Rand(seed ^ 0xa509e341);
    let rate = frontend::ADC_HZ as f64;
    let mut dec = frontend::Decim::new();
    let mut out = Vec::new();
    let mut tone_phase = rng.sample()*TAU;
    let tone_step = TAU*(1800.+rng.sample()*450.)/rate;
    let (mut dc,mut lp) = (0.,0.);
    let mut samples = 0;
    for (k, b) in blocks.iter().enumerate() {
        let bits = tones(&b.frame);
        // Alternate direct adjacency and short gaps. Noise and the interferer never stop.
        let pad = if k == 0 { 2400 } else if k%2 == 1 { 0 } else { 301 + rng.next()%1300 };
        // Allow a reader still following a truncated frame to exhaust FRAME_MAX.
        let tail = if k+1 == BLOCKS { 43_200 } else { 0 };
        let mut phase = rng.sample()*TAU;
        let mut pos = 0.;
        let mut left = tail;
        for i in 0.. {
            let x = if i < pad {
                0.
            } else if (pos as usize) < bits.len() {
                // A slowly varying sample-clock error affects bit timing and tone pitch together.
                let skew = if profile == "drift" {
                    let sign = if seed%2 == 0 { 1. } else { -1. };
                    1. + sign*(200.+100.*(TAU*samples as f64/(rate*5.)).sin())*1e-6
                } else { 1. };
                phase += TAU*bits[pos as usize]*skew/rate;
                pos += 2400.*skew/rate;
                12000.*phase.sin()
            } else if left > 0 {
                left -= 1;
                0.
            } else { break };
            dc += 0.04*(x-dc);
            lp += 0.31*(x-dc-lp);
            tone_phase += tone_step;
            let y = (if filter { lp } else { x }) + noise*rng.sample() + interference*tone_phase.sin();
            let adc = ((y.round() as i32 >> 4)+2048).clamp(0,4095) as u16;
            dec.push(adc, |v| out.push(v));
            samples += 1;
        }
    }
    out
}

#[derive(Default)]
struct Score {
    exact: u16,
    repaired: u16,
    reports: u16,
}

fn decode(samples: &[i16], blocks: &[Block], recover: bool) -> Score {
    let mut plain = direct::Demod::new(HZ);
    let mut aided = soft::Demod::new(HZ);
    let mut log = acars::Log::<16, 1536>::new();
    let mut score = Score::default();
    for (i, chunk) in samples.chunks(frontend::BLOCK_OUT).enumerate() {
        let now = 10 + (i * frontend::BLOCK_OUT) as u32 / HZ;
        let mut found = |raw: &[u8], repaired: bool| {
            let f = acars::parse(raw).expect("Malformed receiver output");
            assert!(!repaired || recover && f.crc_ok);
            if f.crc_ok {
                let k = blocks.iter().position(|b| b.frame == raw).expect("Incorrect CRC-valid frame");
                assert_eq!(score.exact & (1 << k), 0, "Duplicate valid frame");
                score.exact |= 1 << k;
                if repaired { score.repaired |= 1 << k; }
            }
            let version = log.version;
            log.push_marked(&f, FREQ, now, repaired);
            if version == log.version { return; }
            let (m, text) = log.get(0).unwrap();
            if m.flags & (acars::CRC_BAD | acars::GAP | acars::CUT | acars::NO_START | acars::UP) != 0 {
                return;
            }
            // Only the first three messages fit a single complete log entry.
            let g = (0..3).find(|&g| m.msgno == [b'M', b'1', b'0'+g as u8, b'A'])
                .expect("Unexpected completed group");
            let start = STARTS[g];
            let end = STARTS[g+1];
            assert_eq!(m.blocks as usize, end-start);
            assert!(blocks[start..end].iter().flat_map(|b| &b.body).eq(text), "Incorrect joined text");
            let mask = (1 << end) - (1 << start);
            assert_eq!(m.flags & acars::RECOVERED != 0, score.repaired & mask != 0);
            score.reports |= 1 << g;
        };
        if recover { aided.feed_marked(chunk, &mut found); }
        else { plain.feed_marked(chunk, &mut found); }
    }
    score
}

fn main() {
    let mut args = std::env::args().skip(1).map(|s| s.parse::<u32>().unwrap());
    let (first, count) = (args.next().unwrap(), args.next().unwrap());
    assert_eq!((frontend::ADC_HZ, frontend::BLOCK_OUT), (48_000, 192));
    assert_eq!(acars::crc16(b"123456789"), 0x2189);
    println!("Seeds {first} through {}", first+count-1);
    println!("profile  blocks  direct    soft  gained    lost  marked  reports     off      on");
    let mut total = [0u64; 9];
    for profile in ["clean", "noise", "filtered", "tone", "drift", "total"] {
        let mut row = [0u64; 9];
        if profile == "total" { row = total; }
        else {
            for seed in first..first+count {
                let blocks = messages(seed);
                let samples = audio(seed, profile, &blocks);
                let a = decode(&samples, &blocks, false);
                let b = decode(&samples, &blocks, true);
                if profile == "clean" {
                    assert_eq!((a.exact, b.exact), (1023, 1023));
                    assert_eq!((a.reports, b.reports), (7, 7));
                }
                let values = [10, a.exact.count_ones(), b.exact.count_ones(),
                    (b.exact & !a.exact).count_ones(), (a.exact & !b.exact).count_ones(),
                    b.repaired.count_ones(), 3, a.reports.count_ones(), b.reports.count_ones()];
                for (i, v) in values.iter().enumerate() {
                    row[i] += *v as u64;
                    total[i] += *v as u64;
                }
            }
        }
        print!("{profile:<8}");
        for n in row { print!("{n:8}"); }
        println!();
    }
    println!("Zero incorrect CRC-valid blocks, duplicate valid blocks or incorrect completed reports.");
}

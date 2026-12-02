//! Measurement on real recordings, beside multimon-ng's decodes. Needs the test data's `flex/` (found by
//! `ferrite_fuzzkit::testdata_dir`'s rule: the Signal Identification Wiki's FLEX samples as 22050 and 48000 S/s
//! WAVs with multimon-ng's output, made by a `fetch/flex-sigidwiki.sh` beside the test data's other fetch
//! scripts); a recording that is missing is skipped.
//!
//! `cargo test --release -p uflex --test report -- --ignored --nocapture`
//!
//! The recordings are live traffic, so nothing a page says is printed: counts, and with `UFLEX_SHOW` set each
//! page's address, kind, length and check. Two measures need no other decoder. Frames are numbered, so a run of
//! them in order was read right; and each message carries its own check sum, so a page whose check holds was
//! decoded as it was sent.

mod common;
use common::*;
use ferrite_fuzzkit::testdata_file;
use std::collections::HashMap;
use std::path::Path;
use uflex::{Kind, PhaseState};

const FILES: [&str; 7] = ["sigid_1600", "sigid_3200", "sigid_6400", "sigid_flex", "sigid_152592", "sigid_152600", "sigid_929942"];

fn read_wav(path: &Path) -> (Vec<i16>, u32) {
    let d = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut i = 12;
    let (mut rate, mut data) = (0, Vec::new());
    while i + 8 <= d.len() {
        let len = u32::from_le_bytes(d[i + 4..i + 8].try_into().unwrap()) as usize;
        let body = &d[i + 8..(i + 8 + len).min(d.len())];
        match &d[i..i + 4] {
            b"fmt " => rate = u32::from_le_bytes(body[4..8].try_into().unwrap()),
            b"data" => data = body.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect(),
            _ => {}
        }
        i += 8 + len + (len & 1);
    }
    (data, rate)
}

/// A page as something to compare: its capcode, its kind as multimon-ng names it, and its text with only what
/// both decoders show alike (printable characters; a numeric page's digits without its spaces).
fn key(capcode: u64, kind: &str, text: &str) -> (u64, String, String) {
    let numeric = kind == "NUM";
    let text: String = text.chars().filter(|c| c.is_ascii_graphic() || (*c == ' ' && !numeric)).collect();
    (capcode, kind.into(), text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// multimon-ng's lines, in either of the two shapes its FLEX decoder prints:
/// `FLEX|time|mode|cycle.frame|capcode|type|text` and `FLEX: date time mode cycle.frame [capcode] type text`.
fn reference(text: &str) -> Vec<(u64, String, String)> {
    text.lines()
        .filter_map(|l| {
            if let Some(rest) = l.strip_prefix("FLEX|") {
                let f: Vec<&str> = rest.splitn(6, '|').collect();
                (f.len() >= 5).then(|| key(f[3].trim().parse().unwrap_or(0), f[4], f.get(5).unwrap_or(&"")))
            } else {
                let rest = l.strip_prefix("FLEX: ")?;
                let f: Vec<&str> = rest.splitn(7, ' ').collect();
                (f.len() >= 6).then(|| key(f[4].trim_matches(|c| c == '[' || c == ']').parse().unwrap_or(0), f[5], f.get(6).unwrap_or(&"")))
            }
        })
        .collect()
}

fn ours(p: &Got) -> (u64, String, String) {
    let kind = match p.kind {
        Kind::Alpha => "ALN",
        Kind::Numeric => "NUM",
        Kind::Tone => "TON",
        Kind::Binary => "BIN",
        _ => "UNK",
    };
    key(p.capcode.unwrap_or(0), kind, &p.text)
}

/// The alphanumeric pages' texts alone, for a reference decoder whose addresses can't be trusted (multimon-ng
/// 1.1.9 prints long addresses wrongly): the ones long enough not to be alike by chance.
fn texts(pages: &[(u64, String, String)]) -> Vec<String> {
    pages.iter().filter(|p| p.1 == "ALN" && p.2.len() >= 8).map(|p| p.2.clone()).collect()
}

/// How many of `a` are the same as one of `b`, or hold one, or are held by one: a looser match, for a reference
/// that starts or ends a message a character or two off.
fn alike(a: &[String], b: &[String]) -> usize {
    a.iter().filter(|x| b.iter().any(|y| x.contains(y.as_str()) || y.contains(x.as_str()))).count()
}

fn common_count<T: std::hash::Hash + Eq>(a: &[T], b: &[T]) -> usize {
    let mut left: HashMap<&T, usize> = HashMap::new();
    for x in b {
        *left.entry(x).or_default() += 1;
    }
    a.iter().filter(|x| left.get_mut(x).is_some_and(|n| *n > 0 && { *n -= 1; true })).count()
}

#[test]
#[ignore]
fn recordings() {
    let show = std::env::var("UFLEX_SHOW").is_ok();
    println!("\nframes: heard (of them in the order sent); words: of the phases read, not correctable / all;");
    println!("pages: all (message check held / failed / no message or a bad word);");
    println!("multimon: its lines (ours with the same address and text / our alphanumeric pages of 8 characters up whose");
    println!("text is one of its lines', or holds one, or is held by one)\n");
    println!("{:<14} {:>6} {:>12} {:>9} {:>12} {:>18} {:>14}", "recording", "S/s", "mode", "frames", "words", "pages", "multimon");
    let only = std::env::var("UFLEX_ONLY").ok();
    for name in FILES.into_iter().filter(|n| only.as_deref().is_none_or(|o| o == *n)) {
        let Some(reference_path) = testdata_file(&format!("flex/{name}.multimon.txt")) else { continue };
        let refs = reference(&std::fs::read_to_string(&reference_path).unwrap());
        for rate in [22050, 48000] {
            let Some(wav) = testdata_file(&format!("flex/{name}.{rate}.wav")) else { continue };
            let (samples, r) = read_wav(&wav);
            assert_eq!(r, rate);
            let h = hear_audio(rate, &samples);
            // frames in order: each one after the one before it (127 is followed by 0 of the next cycle)
            let next = |f: &uflex::FrameInfo| ((f.cycle as u32 * 128 + f.frame as u32 + 1) % (15 * 128)) as u16;
            let at = |f: &uflex::FrameInfo| f.cycle as u16 * 128 + f.frame as u16;
            let in_order = h.frames.windows(2).filter(|w| next(&w[0]) == at(&w[1])).count() + h.frames.len().min(1);
            let mut modes: Vec<String> = h.frames.iter().map(|f| format!("{}/{}", f.mode.bps(), f.mode.levels())).collect();
            modes.dedup();
            let read: Vec<_> = h.phases.iter().filter(|s| s.state == PhaseState::Read).collect();
            let bad: u32 = read.iter().map(|s| s.bad_words as u32).sum();
            let (held, failed) = (h.pages.iter().filter(|p| p.checked == Some(true)).count(), h.pages.iter().filter(|p| p.checked == Some(false)).count());
            let got: Vec<_> = h.pages.iter().map(ours).collect();
            println!(
                "{name:<14} {rate:>6} {:>12} {:>9} {:>12} {:>18} {:>14}",
                modes.join(","),
                format!("{} ({})", h.frames.len(), in_order),
                format!("{bad} / {}", read.len() * 88),
                format!("{} ({held} / {failed} / {})", h.pages.len(), h.pages.len() - held - failed),
                format!("{} ({} / {})", refs.len(), common_count(&got, &refs), alike(&texts(&got), &texts(&refs))),
            );
            println!("RESULT flex.{name}.{rate}.frames {}", h.frames.len());
            println!("RESULT flex.{name}.{rate}.pages {}", h.pages.len());
            println!("RESULT flex.{name}.{rate}.checked {held}");
            println!("RESULT flex.{name}.{rate}.check_failed {failed}");
            if show {
                for r in &refs {
                    eprintln!("  multimon {:>10} {} {:>3} chars{}", r.0, r.1, r.2.len(), if got.contains(r) { ", as ours" } else { "" });
                }
                for f in &h.frames {
                    eprintln!("  frame {:02}.{:03} {}/{}{}, {} bits fixed", f.cycle, f.frame, f.mode.bps(), f.mode.levels(), if f.inverted { " inverted" } else { "" }, f.corrected);
                }
                for s in &h.phases {
                    eprintln!("  phase {} {:?}: {} pages, {} lost, {} bad words, {} bits fixed", s.phase.letter(), s.state, s.pages, s.lost, s.bad_words, s.corrected);
                }
                for (p, k) in h.pages.iter().zip(&got) {
                    eprintln!(
                        "  page {} {:>10} {} {:>3} chars, check {:?}, {} bad{}{}",
                        p.phase,
                        k.0,
                        k.1,
                        p.text.len(),
                        p.checked,
                        p.errors,
                        p.fragment.map_or(String::new(), |f| format!(", fragment {} more {} of message {}", f.0, f.1, f.2)),
                        if refs.contains(k) { ", as multimon" } else { "" }
                    );
                }
            }
        }
    }
    println!();
}

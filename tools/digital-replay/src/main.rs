//! Offline receive experiments. Input is discriminator PCM, never RF I/Q.
use std::{env, fs, process};

fn pcm(bytes: &[u8]) -> Result<Vec<i16>, &'static str> {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err("expected RIFF/WAVE");
    }
    let length = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let end = length.checked_add(8).ok_or("invalid RIFF size")?;
    if end != bytes.len() { return Err("truncated or trailing RIFF data"); }
    let mut at = 12usize;
    let (mut format, mut data) = (None, None);
    while at < end {
        let head = bytes.get(at..at + 8).ok_or("truncated chunk header")?;
        let len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
        at += 8;
        let next = at.checked_add(len).ok_or("invalid chunk size")?;
        let body = bytes.get(at..next).ok_or("truncated chunk")?;
        match &head[..4] {
            b"fmt " => {
                if format.is_some() || body.len() < 16 { return Err("invalid format chunk"); }
                let u16_at = |i| u16::from_le_bytes([body[i], body[i + 1]]);
                let rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
                let byte_rate = u32::from_le_bytes(body[8..12].try_into().unwrap());
                if u16_at(0) != 1 || u16_at(2) != 1 || rate != 24_000 || byte_rate != 48_000
                    || u16_at(12) != 2 || u16_at(14) != 16 {
                    return Err("requires 24000 Hz mono signed 16-bit PCM WAV");
                }
                format = Some(());
            }
            b"data" => {
                if data.is_some() || len % 2 != 0 { return Err("invalid data chunk"); }
                data = Some(body);
            }
            _ => {}
        }
        at = next.checked_add(len % 2).ok_or("invalid chunk padding")?;
        if at > end { return Err("missing chunk padding"); }
    }
    format.ok_or("missing format")?;
    Ok(data.ok_or("missing samples")?.chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 3 || !matches!(args[1].as_str(), "dstar" | "c4fm" | "c4fm-vd2") {
        return Err("usage: rt950-digital-replay dstar|c4fm|c4fm-vd2 INPUT.wav (24 kHz mono PCM)".into());
    }
    let samples = pcm(&fs::read(&args[2])?)?;
    let mut frames = 0u64;
    // Match the firmware's small streaming blocks. The reported sample is the
    // end of the block that completed a header, not its RF transmission start.
    if args[1] == "dstar" {
        let mut rx = udstar::Receiver::new();
        for (block, audio) in samples.chunks(48).enumerate() {
            rx.push(audio, |h| {
                frames += 1;
                println!("{{\"protocol\":\"dstar\",\"crc_valid\":true,\"block_end_sample\":{},\"source_hex\":\"{}\",\"destination_hex\":\"{}\",\"rpt1_hex\":\"{}\",\"rpt2_hex\":\"{}\"}}",
                    block * 48 + audio.len(), hex(&h.source), hex(&h.destination), hex(&h.rpt1), hex(&h.rpt2));
            });
        }
        eprintln!("D-STAR receiver: {:?}", rx.stats());
    } else if args[1] == "c4fm-vd2" {
        let mut rx = uc4fm::Receiver::new();
        let mut voice_units = 0u64;
        for (block, audio) in samples.chunks(48).enumerate() {
            rx.push_frames(audio, |frame| {
                frames += 1;
                for index in 0..5 {
                    if let Some(voice) = frame.vd2_voice(index) {
                        let bits: String = voice.bits.iter().map(|b| char::from(b'0' + *b)).collect();
                        voice_units += 1;
                        println!("{{\"protocol\":\"c4fm-vd2\",\"crc_valid_fich\":true,\"frame_end_sample\":{},\"unit\":{},\"bits\":\"{}\",\"corrected\":{},\"padding_ok\":{}}}",
                            block * 48 + audio.len(), index, bits, voice.corrected, voice.pad_ok);
                    }
                }
            });
        }
        eprintln!("C4FM receiver: {:?}; {voice_units} V/D2 voice units (codec not included)", rx.stats());
    } else {
        let mut rx = uc4fm::Receiver::new();
        for (block, audio) in samples.chunks(48).enumerate() {
            rx.push(audio, |h| {
                frames += 1;
                println!("{{\"protocol\":\"c4fm\",\"crc_valid\":true,\"block_end_sample\":{},\"fich_hex\":\"{}\"}}",
                    block * 48 + audio.len(), hex(&h.raw));
            });
        }
        eprintln!("C4FM receiver: {:?}", rx.stats());
    }
    eprintln!("{} samples, {} validated records; speech synthesis is a separate step", samples.len(), frames);
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wav() -> Vec<u8> {
        let mut b = b"RIFF".to_vec();
        b.extend(40u32.to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(24_000u32.to_le_bytes());
        b.extend(48_000u32.to_le_bytes());
        b.extend(2u16.to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend(4u32.to_le_bytes());
        b.extend((-123i16).to_le_bytes());
        b.extend(456i16.to_le_bytes());
        b
    }
    #[test]
    fn reads_pcm_and_rejects_wrong_rate_and_truncation() {
        let b = wav();
        assert_eq!(pcm(&b).unwrap(), [-123, 456]);
        for end in 0..b.len() { assert!(pcm(&b[..end]).is_err()); }
        let mut wrong = b.clone();
        wrong[24..28].copy_from_slice(&12_000u32.to_le_bytes());
        assert!(pcm(&wrong).is_err());
    }
    #[test]
    fn accepts_unknown_padded_chunk_without_misreading_audio() {
        let mut b = wav();
        let junk = [b'J', b'U', b'N', b'K', 1, 0, 0, 0, 42, 0];
        b.splice(12..12, junk);
        let size = (b.len() - 8) as u32;
        b[4..8].copy_from_slice(&size.to_le_bytes());
        assert_eq!(pcm(&b).unwrap(), [-123, 456]);
    }
}

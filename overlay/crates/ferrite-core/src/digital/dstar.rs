//! Receive-only D-STAR slow data, following JARL STD6.0a sections 6.1-6.8.
//! Message blocks have no checksum. Radio headers, D-PRS and NMEA must pass theirs.
//! No voice, networking or transmit path is present here.

use udstar::{Block, Event, Header};

#[path = "dstar_position.rs"]
mod position;

/// Latest complete fields of one transmission. Zero bytes mean not yet received.
/// Text and callsigns are untrusted display bytes, not UTF-8 or markup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DstarCall {
    pub source: [u8; 8],
    pub destination: [u8; 8],
    pub message: [u8; 20],
    /// Latitude/longitude in millionths of a degree; north/east positive.
    pub position: Option<(i32, i32)>,
}

impl DstarCall {
    pub const NONE: Self = Self { source: [0; 8], destination: [0; 8], message: [0; 20], position: None };
}

pub struct Receiver {
    modem: udstar::Receiver,
    gathered: Gathered,
}

impl Receiver {
    pub const fn new() -> Self {
        Self { modem: udstar::Receiver::with_audio_path(udstar::AudioPath::Radtel), gathered: Gathered::new() }
    }

    pub fn reset(&mut self) {
        self.modem.reset();
        self.gathered.clear();
    }

    /// 24 kHz discriminator audio. Coalesce updates from a released slow-data cycle:
    /// the small UI queue receives one complete snapshot per audio block, never ten fragments.
    pub fn push(&mut self, pcm: &[i16], mut found: impl FnMut(DstarCall)) {
        let Self { modem, gathered } = self;
        let mut latest = None;
        modem.push_events(pcm, |event| {
            if gathered.take(event) { latest = Some(gathered.call); }
        });
        if let Some(call) = latest { found(call); }
    }
}

struct Gathered {
    call: DstarCall,
    // All routing fields, flags and suffix matter when separating successive stations.
    identity: Option<Header>,
    message: [u8; 20],
    next_message: u8,
    header: [u8; 41],
    header_len: u8,
    line: [u8; 192],
    line_len: u8,
    line_age: u8,
}

impl Gathered {
    const fn new() -> Self {
        Self { call: DstarCall::NONE, identity: None, message: [0; 20], next_message: 0,
            header: [0; 41], header_len: 0, line: [0; 192], line_len: 0, line_age: 0 }
    }

    fn clear(&mut self) {
        self.call = DstarCall::NONE;
        self.identity = None;
        self.partials();
    }

    fn partials(&mut self) {
        self.next_message = 0;
        self.header_len = 0;
        self.line_len = 0;
        self.line_age = 0;
    }

    fn take(&mut self, event: Event) -> bool {
        match event {
            Event::Header(header) => {
                self.clear();
                self.accept_header(header);
                true
            }
            // The UI retains its last complete snapshot. Internally even the identity is
            // discarded, so a reacquired partial transmission cannot inherit an old station.
            Event::Gap | Event::End => { self.clear(); false }
            Event::Block(block) => self.block(block),
        }
    }

    fn accept_header(&mut self, mut header: Header) {
        header.corrected_bits = 0;
        header.inverted = false;
        if self.identity != Some(header) {
            self.call = DstarCall { source: header.source, destination: header.destination, ..DstarCall::NONE };
            self.partials();
        }
        self.identity = Some(header);
    }

    fn block(&mut self, block: Block) -> bool {
        self.line_age = self.line_age.saturating_add(1);
        if self.line_age > 64 { self.line_len = 0; }
        if block.mini < 0x40 || block.mini > 0x43 { self.next_message = 0; }
        if block.mini < 0x51 || block.mini > 0x55 { self.header_len = 0; }
        match block.mini {
            0x40..=0x43 => {
                let part = block.mini - 0x40;
                if part == 0 { self.next_message = 0; }
                if part != self.next_message { self.next_message = 0; return false; }
                let at = usize::from(part) * 5;
                self.message[at..at + 5].copy_from_slice(&block.bytes);
                self.next_message += 1;
                if self.next_message != 4 { return false; }
                self.next_message = 0;
                self.call.message = self.message;
                true
            }
            0x51..=0x55 => {
                // 6.4: eight five-byte blocks and a one-byte tail. A short block ends
                // the assembly even if malformed, allowing the following header to start cleanly.
                let count = usize::from(block.mini & 15);
                let start = usize::from(self.header_len);
                if start + count > self.header.len() { self.header_len = 0; return false; }
                self.header[start..start + count].copy_from_slice(&block.bytes[..count]);
                self.header_len += count as u8;
                if count == 5 && self.header_len < 41 { return false; }
                let complete = self.header_len == 41;
                self.header_len = 0;
                if !complete { return false; }
                let Some(header) = Header::from_bytes(&self.header) else { return false; };
                self.accept_header(header);
                true
            }
            0x31..=0x35 => {
                let mut changed = false;
                for &byte in &block.bytes[..usize::from(block.mini & 15)] {
                    changed |= self.character(byte);
                }
                changed
            }
            _ => false,
        }
    }

    fn character(&mut self, byte: u8) -> bool {
        // A '$' inside a D-PRS comment is data. Otherwise it is an unambiguous
        // NMEA start, except for the second '$' in the D-PRS prefix.
        let dprs = self.line_len >= 5 && self.line[..5] == *b"$$CRC";
        if byte == b'$' && !dprs && !(self.line_len == 1 && self.line[0] == b'$') {
            self.line_len = 0;
        }
        if self.line_len == 0 && byte != b'$' { return false; }
        if !matches!(byte, 0x20..=0x7e | b'\r') || usize::from(self.line_len) == self.line.len() {
            self.line_len = 0;
            return false;
        }
        self.line[usize::from(self.line_len)] = byte;
        self.line_len += 1;
        self.line_age = 0;
        if byte != b'\r' { return false; }
        let line = &self.line[..usize::from(self.line_len)];
        self.line_len = 0;
        if position::nmea_no_fix(line) {
            return self.call.position.take().is_some();
        }
        let place = if line.starts_with(b"$$CRC") {
            position::dprs(line, self.identity.as_ref().map(|h| &h.source))
        } else {
            position::nmea(line)
        };
        if let Some(place) = place { self.call.position = Some(place); true } else { false }
    }
}

#[cfg(test)]
#[path = "dstar_tests.rs"]
mod tests;

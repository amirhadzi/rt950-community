//! Receive-only D-STAR and C4FM metadata. No transmit path.
//! With `c4fm-data`, C4FM's callsigns and position in place of its FICH (`c4data`).
//! With `dstar-data`, D-STAR callsigns, message and checked GPS/D-PRS position (`dstar`).

use crate::audioout::{slot_source, text_block, TextBlock};
use crate::decoders::HfDigital;
use crate::freq::Freq10;

#[cfg(all(feature = "c4fm-speech", feature = "rx-audio-probe"))]
pub mod af;
#[cfg(feature = "c4fm-data")]
pub mod c4data;
#[cfg(feature = "c4fm-data")]
pub use c4data::C4fmCall;

pub use uc4fm::Header as C4fmHeader;
pub use udstar::Header as DstarHeader;
#[cfg(feature = "dstar-data")]
pub mod dstar;
#[cfg(feature = "dstar-data")]
pub use dstar::DstarCall;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metadata {
    Dstar(DstarHeader),
    #[cfg(feature = "dstar-data")]
    DstarCall(DstarCall),
    C4fm(C4fmHeader),
    #[cfg(feature = "c4fm-data")]
    C4fmCall(C4fmCall),
}

impl Metadata {
    pub const fn mode(self) -> HfDigital {
        match self {
            Self::Dstar(_) => HfDigital::Dstar,
            #[cfg(feature = "dstar-data")]
            Self::DstarCall(_) => HfDigital::Dstar,
            Self::C4fm(_) => HfDigital::C4fm,
            #[cfg(feature = "c4fm-data")]
            Self::C4fmCall(_) => HfDigital::C4fm,
        }
    }
}

/// The AF DAC level (REG_48 bits 3:0) for C4FM's flat receive. Measured on the radio (2026-12-05): about 1000 ADC
/// counts peak to peak at 3, the ADC clipping from 6 up. The adaptive receiver took live signals at 3 and at 2,
/// so the build that reads the payload with it (`c4fm-data`) uses 3. The FICH-only build keeps the 12 it was
/// tried at; a speech build with the probe has its own setting (`af`).
pub const C4FM_AF_LEVEL: u16 = if cfg!(feature = "c4fm-data") { 3 } else { 12 };

/// Initial D-STAR flat RX level. Three avoided clipping in C4FM tests on this board;
/// D-STAR sensitivity and optimum gain still need a known live signal.
pub const DSTAR_AF_LEVEL: u16 = if cfg!(feature = "dstar-data") { 3 } else { 15 };
const _: () = assert!(DSTAR_AF_LEVEL <= 15);

// The firmware channel stores two Events. Keep snapshots within the existing 64-byte budget.
const _: () = assert!(core::mem::size_of::<Event>() <= 64);

/// Never transfer a partial header between the DSP and UI tasks.
#[derive(Clone, Copy)]
pub struct Event {
    pub run: u16,
    pub generation: u32,
    pub metadata: Metadata,
}

impl Event {
    pub fn belongs_to(&self, run: u16, generation: u32, mode: HfDigital) -> bool {
        self.run == run && self.generation == generation && self.metadata.mode() == mode
    }
}

/// Explicit analogue receive recipe; source IDs retain their full slot/frequency identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RxMode { Dstar, C4fm }

impl RxMode {
    pub fn from_decoder(mode: HfDigital) -> Option<Self> {
        match mode { HfDigital::Dstar => Some(Self::Dstar), HfDigital::C4fm => Some(Self::C4fm), _ => None }
    }
}

/// A frequency change or another slot can never inherit the discriminator route.
pub fn flat_receive(requested: u32, slot: u8, freq: Freq10, am: bool) -> bool {
    requested != 0 && slot < crate::msg::SLOTS as u8 && !am && requested == slot_source(slot, freq)
}

/// The first half after a route change or an ADC overrun may contain discontinuous audio.
pub fn audio_block(previous: &mut Option<(u32, u32)>, want: u32, actual: u32, generation: u32, lost: u32) -> TextBlock {
    let mut route = previous.filter(|&(_, n)| n == lost).map(|(g, _)| g);
    let result = text_block(&mut route, want, actual, generation);
    *previous = route.map(|g| (g, lost));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoders::{Claim, Decoder, BUDGET};
    use crate::freq::mhz;
    use crate::msg::DecoderKind;

    #[test]
    fn digital_metadata_size_and_claims() {
        assert!(core::mem::size_of::<Decoder>() <= BUDGET);
        assert!(core::mem::size_of::<Event>() <= 64);
        let mut decoder = Decoder::Off;
        for claim in [Claim::Dstar(7), Claim::C4fm(8)] {
            decoder.set(claim, DecoderKind::Off);
            assert_eq!(decoder.claim(), claim);
            decoder.push(&[0; 192], |_| panic!("silence is not a checked header"));
        }
        decoder.set(Claim::None, DecoderKind::Off);
        assert_eq!(decoder.claim(), Claim::None);
    }

    #[test]
    fn digital_route_restores_and_rejects_changed_tuning() {
        let requested = slot_source(1, mhz(145));
        assert!(flat_receive(requested, 1, mhz(145), false));
        for (request, slot, freq, am) in [(0, 1, mhz(145), false), (requested, 0, mhz(145), false),
            (requested, 1, mhz(146), false), (requested, 1, mhz(145), true), (requested, 3, mhz(145), false)] {
            assert!(!flat_receive(request, slot, freq, am));
        }
    }

    #[test]
    fn digital_audio_discards_route_changes_and_lost_halves() {
        let source = slot_source(0, mhz(145));
        let mut previous = None;
        assert_eq!(audio_block(&mut previous, source, source, 1, 0), TextBlock::Restart);
        assert_eq!(audio_block(&mut previous, source, source, 1, 0), TextBlock::Feed);
        assert_eq!(audio_block(&mut previous, source, source, 1, 1), TextBlock::Restart);
        assert_eq!(audio_block(&mut previous, source, source, 1, 1), TextBlock::Feed);
        assert_eq!(audio_block(&mut previous, source, 0, 2, 1), TextBlock::Skip);
        assert_eq!(audio_block(&mut previous, source, source, 3, 1), TextBlock::Restart);
    }

    #[test]
    fn digital_event_rejects_stale_sessions_routes_and_modes() {
        let header = DstarHeader { flags: [0; 3], source: *b"N0TEST  ", destination: *b"CQCQCQ  ",
            rpt1: *b"TEST   B", rpt2: *b"TEST   G", suffix: *b"DEMO", corrected_bits: 0, inverted: false };
        let event = Event { run: 7, generation: 9, metadata: Metadata::Dstar(header) };
        assert!(event.belongs_to(7, 9, HfDigital::Dstar));
        assert!(!event.belongs_to(8, 9, HfDigital::Dstar));
        assert!(!event.belongs_to(7, 10, HfDigital::Dstar));
        assert!(!event.belongs_to(7, 9, HfDigital::C4fm));
    }
}

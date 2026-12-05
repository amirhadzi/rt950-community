//! Standalone, bounded-history sequence detector for a four-symbol channel.
//!
//! This component does not acquire sync, fit a channel, decode FICH, or connect
//! to [`crate::Receiver`]. The caller supplies a fixed channel model and the
//! state formed by the last two known symbols. Symbol indices are opaque 0..4
//! values; the model defines their levels and polarity.
//!
//! A late input error invalidates the **whole frame**, including symbols already
//! emitted by [`Decoder::push`]. Callers must retain provisional symbols until
//! successful completion and apply their own frame integrity checks.

/// Fractional bits in observations and complete channel predictions.
pub const FRACTION_BITS: u32 = 12;
/// Largest accepted observation magnitude, representing a normalized value 16.
pub const INPUT_LIMIT: i32 = 16 << FRACTION_BITS;
/// Packed predecessor columns retained by the detector.
pub const HISTORY: usize = 64;
/// Largest supported frame; reaching this length is valid, exceeding it is not.
pub const MAX_SYMBOLS: usize = u16::MAX as usize;

const INF: u32 = u32::MAX;
// Any signed i16 prediction is accepted, including -32768. Widen before
// squaring. After two transitions every state is reachable from every state,
// so a normalized metric is <= 2B and the next candidate is <= 3B.
const MAX_RESIDUAL: u64 = INPUT_LIMIT as u64 + 32768;
const BRANCH_BOUND: u64 = (MAX_RESIDUAL * MAX_RESIDUAL) >> 3;
const _: () = assert!(3 * BRANCH_BOUND < INF as u64);

/// Decoder input errors cancel a frame until an explicit reset. Refusing model
/// replacement with [`Error::Active`] leaves the active frame unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidState,
    ZeroDenominator,
    OutOfRange,
    TooLong,
    Inactive,
    /// Replacing a model requires finishing or explicitly cancelling its frame.
    Active,
}

/// Round an exact signed ratio to nearest-even Q12 without floating point.
///
/// Range is checked on the original ratio, before rounding. This matters for a
/// value just beyond 16 that would otherwise round down to the accepted bound.
/// A zero denominator and magnitudes greater than 16 are rejected. The widened
/// operations also handle `i32::MIN` without an overflowing absolute value.
pub fn quantize_ratio(numerator: i32, denominator: u32) -> Result<i32, Error> {
    quantize_ratio_wide(i64::from(numerator), denominator)
}

/// Wide-numerator form of [`quantize_ratio`], with identical rounding and range.
///
/// Reject before scaling: an accepted magnitude is at most `16 * u32::MAX`,
/// so its Q12 product fits u64. Even `i64::MIN` is handled without signed abs
/// overflow or u128 division. This is useful for exact fitted DC subtraction.
pub fn quantize_ratio_wide(numerator: i64, denominator: u32) -> Result<i32, Error> {
    if denominator == 0 {
        return Err(Error::ZeroDenominator);
    }
    let magnitude = numerator.unsigned_abs();
    let divisor = denominator as u64;
    if magnitude > 16 * divisor {
        return Err(Error::OutOfRange);
    }
    let scaled = magnitude << FRACTION_BITS;
    let mut rounded = scaled / divisor;
    let remainder = scaled % divisor;
    if 2 * remainder > divisor || (2 * remainder == divisor && rounded & 1 != 0) {
        rounded += 1;
    }
    let signed = rounded as i32;
    Ok(if numerator < 0 { -signed } else { signed })
}

/// Immutable complete predictions for all current/previous-two combinations.
///
/// Index is `current * 16 + previous1 * 4 + previous2`. Quantize the **complete
/// prediction** to nearest-even Q12. Quantizing coefficients before summing is
/// a different model and requires separate validation. All signed i16 values
/// are supported by the metric overflow bound; no measured channel is built in.
pub struct Model {
    predictions: [i16; 64],
}

impl Model {
    pub const fn new(predictions: [i16; 64]) -> Self {
        Self { predictions }
    }
}

/// Allocation-free 16-state detector with a 64-symbol traceback history.
///
/// History and two metric arrays use 384 bytes, plus a model reference and
/// progress fields. The separately owned model uses 128 bytes. `finish` uses a
/// 63-byte local tail buffer. There is no target timing claim or universal
/// equivalence guarantee between bounded and unlimited traceback in noise.
pub struct Decoder<'a> {
    model: &'a Model,
    trellis: Trellis,
}

impl<'a> Decoder<'a> {
    /// `initial_state = previous1 * 4 + previous2`, both symbol indices 0..4.
    pub fn new(model: &'a Model, initial_state: u8) -> Result<Self, Error> {
        let mut decoder = Self {
            model,
            trellis: const { Trellis::new() },
        };
        decoder.reset(initial_state)?;
        Ok(decoder)
    }

    /// Cancel prior working/output state and start a new frame using this model.
    pub fn reset(&mut self, initial_state: u8) -> Result<(), Error> {
        self.trellis.reset(initial_state)
    }

    /// Process one Q12 observation, returning at most one provisional symbol.
    /// The first output follows the 64th observation. Ties select the lowest
    /// predecessor/state index. Errors cancel the entire frame, including its
    /// earlier output; reset before supplying more input.
    pub fn push(&mut self, observation: i32) -> Result<Option<u8>, Error> {
        self.trellis.push(self.model, observation)
    }

    /// Flush at most 63 observed tail symbols chronologically, then become inactive.
    /// An empty frame emits nothing. Repeated finish or push after finish fails.
    /// No imaginary future samples are added to settle the last decisions.
    pub fn finish(&mut self, emit: impl FnMut(u8)) -> Result<usize, Error> {
        self.trellis.finish(emit)
    }
}

/// A movable model and detector in one allocation-free value, with no self-reference.
///
/// Construct the inactive value in final storage, then call [`Self::begin`] to
/// copy a model into it. Model replacement during an active frame is refused
/// without changing any state. Finish or explicitly [`Self::cancel`] first.
/// [`Self::reset`] restarts the retained model and discards prior output. Until
/// the first successful begin, the retained model contains only zero predictions.
pub struct OwnedDecoder {
    model: Model,
    trellis: Trellis,
}

impl OwnedDecoder {
    #[inline]
    pub const fn new() -> Self {
        // The typed inactive value is all zero. Evaluating the whole aggregate
        // here lets runtime construction clear final storage directly, without
        // a large stack temporary or a nonzero ROM initializer to copy.
        const {
            Self {
                model: Model::new([0; 64]),
                trellis: Trellis::new(),
            }
        }
    }

    /// Copy a new immutable model only when no frame is active.
    /// An invalid initial state leaves the retained model unchanged.
    pub fn begin(&mut self, model: &Model, initial_state: u8) -> Result<(), Error> {
        if self.trellis.active {
            return Err(Error::Active);
        }
        if initial_state >= 16 {
            return Err(Error::InvalidState);
        }
        self.model.predictions.copy_from_slice(&model.predictions);
        self.trellis.reset(initial_state)
    }

    /// Explicitly discard the entire frame, including earlier provisional output.
    pub fn cancel(&mut self) {
        self.trellis.active = false;
        self.trellis.count = 0;
    }

    /// Cancel any frame and restart the retained model, as for [`Decoder::reset`].
    pub fn reset(&mut self, initial_state: u8) -> Result<(), Error> {
        self.trellis.reset(initial_state)
    }

    /// Identical symbol decisions, errors and publication timing to [`Decoder::push`].
    pub fn push(&mut self, observation: i32) -> Result<Option<u8>, Error> {
        self.trellis.push(&self.model, observation)
    }

    /// Identical observed-tail flushing and lifecycle to [`Decoder::finish`].
    pub fn finish(&mut self, emit: impl FnMut(u8)) -> Result<usize, Error> {
        self.trellis.finish(emit)
    }
}

impl Default for OwnedDecoder {
    fn default() -> Self {
        Self::new()
    }
}

// Shared state has no model pointer. Each operation borrows the immutable
// model from its wrapper; safe Rust cannot change it while that borrow exists.
struct Trellis {
    history: [u32; HISTORY],
    costs: [u32; 16],
    next: [u32; 16],
    count: u16,
    active: bool,
}

impl Trellis {
    const fn new() -> Self {
        Self {
            history: [0; HISTORY],
            // No metrics are read while inactive. Reset establishes every cost
            // before enabling push; push replaces every next entry before use.
            costs: [0; 16],
            next: [0; 16],
            count: 0,
            active: false,
        }
    }

    /// Cancel prior working/output state and start a new frame using this model.
    fn reset(&mut self, initial_state: u8) -> Result<(), Error> {
        self.active = false;
        self.count = 0;
        if initial_state >= 16 {
            return Err(Error::InvalidState);
        }
        self.costs.fill(INF);
        self.costs[initial_state as usize] = 0;
        // Old history/next entries are never read before being replaced.
        self.active = true;
        Ok(())
    }

    /// Process one Q12 observation, returning at most one provisional symbol.
    ///
    /// The first output follows the 64th observation. Ties consistently select
    /// the lowest predecessor/state index. Errors cancel the current frame;
    /// discard all its earlier outputs, then reset before supplying more input.
    #[cfg_attr(feature = "adaptive", optimize(speed))]
    fn push(&mut self, model: &Model, observation: i32) -> Result<Option<u8>, Error> {
        if !self.active {
            return Err(Error::Inactive);
        }
        if !(-INPUT_LIMIT..=INPUT_LIMIT).contains(&observation) {
            self.active = false;
            return Err(Error::OutOfRange);
        }
        if self.count as usize == MAX_SYMBOLS {
            self.active = false;
            return Err(Error::TooLong);
        }

        let mut packed = 0u32;
        let mut minimum = INF;
        let mut best_state = 0;
        // Four explicit predecessors keep the hot ARM path free of the inner
        // iterator/index loop. Visit them in original index order and use strict
        // comparisons so equal metrics retain the same predecessor.
        for (destination, predictions) in model.predictions.as_chunks::<4>().0.iter().enumerate() {
            let previous = (destination & 3) * 4;
            let mut best = Self::candidate(observation, predictions[0], self.costs[previous]);
            let mut predecessor = 0;
            let candidate = Self::candidate(observation, predictions[1], self.costs[previous + 1]);
            if candidate < best {
                best = candidate;
                predecessor = 1;
            }
            let candidate = Self::candidate(observation, predictions[2], self.costs[previous + 2]);
            if candidate < best {
                best = candidate;
                predecessor = 2;
            }
            let candidate = Self::candidate(observation, predictions[3], self.costs[previous + 3]);
            if candidate < best {
                best = candidate;
                predecessor = 3;
            }
            self.next[destination] = best;
            // Subtracting the common minimum cannot change the best state.
            // Remember its first index now instead of scanning all costs again.
            if best < minimum {
                minimum = best;
                best_state = destination as u8;
            }
            packed |= predecessor << (2 * destination);
        }
        for state in 0..16 {
            let cost = self.next[state];
            self.costs[state] = if cost == INF { INF } else { cost - minimum };
        }
        let position = self.count as usize;
        self.history[position % HISTORY] = packed;
        self.count += 1;
        if self.count as usize >= HISTORY {
            let mut state = best_state;
            for back in 0..HISTORY - 1 {
                state = self.parent(state, position - back);
            }
            Ok(Some(state >> 2))
        } else {
            Ok(None)
        }
    }

    /// Finish a frame using only its observed symbols, then become inactive.
    ///
    /// Flushes at most 63 pending symbols in chronological order. An empty
    /// frame emits nothing. Repeated finish, or push after finish, is an error.
    /// No imaginary future samples are added to settle the last decisions.
    fn finish(&mut self, mut emit: impl FnMut(u8)) -> Result<usize, Error> {
        if !self.active {
            return Err(Error::Inactive);
        }
        self.active = false;
        let pending = (self.count as usize).min(HISTORY - 1);
        let mut tail = [0u8; HISTORY - 1];
        let mut state = self.best_state();
        for (back, output) in tail.iter_mut().take(pending).enumerate() {
            *output = state >> 2;
            state = self.parent(state, self.count as usize - 1 - back);
        }
        for symbol in tail[..pending].iter().rev() {
            emit(*symbol);
        }
        Ok(pending)
    }

    #[inline(always)]
    fn candidate(observation: i32, prediction: i16, cost: u32) -> u32 {
        if cost == INF {
            return INF;
        }
        // Only push calls this, after validating observation. The i16 model
        // bounds the subtraction to -98303..=98304; widen before squaring.
        // The unchanged 3B bound keeps reachable sums below the INF sentinel.
        let residual = i64::from(observation - i32::from(prediction));
        cost + (((residual * residual) as u64 >> 3) as u32)
    }

    fn best_state(&self) -> u8 {
        let mut best = 0;
        for state in 1..16 {
            if self.costs[state] < self.costs[best] {
                best = state;
            }
        }
        best as u8
    }

    fn parent(&self, state: u8, position: usize) -> u8 {
        let previous2 = (self.history[position % HISTORY] >> (2 * state)) & 3;
        (state & 3) * 4 + previous2 as u8
    }
}

const _: () = assert!(core::mem::size_of::<Decoder<'static>>() <= 400);
const _: () = assert!(core::mem::size_of::<Trellis>() == 388);
const _: () = assert!(core::mem::size_of::<OwnedDecoder>() == 516);

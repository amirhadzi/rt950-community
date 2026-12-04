#![cfg(feature = "mlse")]

use uc4fm::mlse::{
    quantize_ratio, quantize_ratio_wide, Decoder, Error, Model, OwnedDecoder, HISTORY, INPUT_LIMIT,
    MAX_SYMBOLS,
};

const LEVELS: [i32; 4] = [1, 3, -1, -3];

fn channel() -> [i16; 64] {
    core::array::from_fn(|index| {
        (4096 * LEVELS[index / 16] - 2048 * LEVELS[index / 4 % 4] - 1024 * LEVELS[index % 4]) as i16
    })
}

fn symbols(count: usize) -> Vec<u8> {
    let mut rng = 0x1357_2468u32;
    (0..count)
        .map(|_| {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            (rng & 3) as u8
        })
        .collect()
}

fn observations(predictions: &[i16; 64], initial: usize, symbols: &[u8]) -> Vec<i32> {
    let mut state = initial;
    symbols
        .iter()
        .map(|&symbol| {
            let prediction = predictions[symbol as usize * 16 + state] as i32;
            state = symbol as usize * 4 + state / 4;
            prediction
        })
        .collect()
}

fn decode(model: &Model, initial: u8, observations: &[i32]) -> Vec<u8> {
    let mut decoder = Decoder::new(model, initial).unwrap();
    let mut owned = OwnedDecoder::new();
    owned.begin(model, initial).unwrap();
    let mut output = Vec::new();
    for &value in observations {
        let emitted = decoder.push(value);
        assert_eq!(owned.push(value), emitted);
        if let Some(symbol) = emitted.unwrap() {
            output.push(symbol);
        }
    }
    let mut tail = Vec::new();
    let n = decoder.finish(|symbol| tail.push(symbol)).unwrap();
    let mut owned_tail = Vec::new();
    assert_eq!(owned.finish(|symbol| owned_tail.push(symbol)), Ok(n));
    assert_eq!(owned_tail, tail);
    output.extend(tail);
    output
}

// Independent unbounded implementation: explicit complete parent states,
// u64 accumulated costs without normalization, and full reverse traceback.
fn full(predictions: &[i16; 64], initial: usize, values: &[i32]) -> Vec<u8> {
    full_with_metric_bound(predictions, initial, values).0
}

fn full_with_metric_bound(
    predictions: &[i16; 64],
    initial: usize,
    values: &[i32],
) -> (Vec<u8>, u64) {
    let mut costs = [u64::MAX; 16];
    costs[initial] = 0;
    let mut parents = Vec::new();
    let mut largest_candidate = 0;
    for &value in values {
        let previous_minimum = *costs.iter().min().unwrap();
        let mut next = [u64::MAX; 16];
        let mut column = [0u8; 16];
        for current in 0..4 {
            for (previous, &cost) in costs.iter().enumerate() {
                if cost == u64::MAX {
                    continue;
                }
                let destination = current * 4 + previous / 4;
                let residual = value as i64 - predictions[current * 16 + previous] as i64;
                let candidate = cost + ((residual * residual) as u64 >> 3);
                largest_candidate = largest_candidate.max(candidate - previous_minimum);
                if candidate < next[destination] {
                    next[destination] = candidate;
                    column[destination] = previous as u8;
                }
            }
        }
        costs = next;
        parents.push(column);
    }
    let mut state = costs
        .iter()
        .enumerate()
        .min_by_key(|&(_, cost)| cost)
        .unwrap()
        .0;
    let mut output = Vec::new();
    for column in parents.iter().rev() {
        output.push((state / 4) as u8);
        state = column[state] as usize;
    }
    output.reverse();
    (output, largest_candidate)
}

#[test]
fn exact_ratio_rounding_signed_ties_and_limits() {
    for (numerator, denominator, expected) in [
        (1, 8192, 0),
        (3, 8192, 2),
        (5, 8192, 2),
        (7, 8192, 4),
        (-1, 8192, 0),
        (-3, 8192, -2),
        (-5, 8192, -2),
        (-7, 8192, -4),
        (1, 3, 1365),
        (-2, 3, -2731),
        (16, 1, INPUT_LIMIT),
        (-16, 1, -INPUT_LIMIT),
        (i32::MIN, 134_217_728, -INPUT_LIMIT),
        (i32::MAX, u32::MAX, 2048),
    ] {
        assert_eq!(quantize_ratio(numerator, denominator), Ok(expected));
    }
    assert_eq!(quantize_ratio(0, 0), Err(Error::ZeroDenominator));
    assert_eq!(quantize_ratio(i32::MIN, 1), Err(Error::OutOfRange));
    assert_eq!(
        quantize_ratio(16_000_001, 1_000_000),
        Err(Error::OutOfRange)
    );
    assert_eq!(
        quantize_ratio(-16_000_001, 1_000_000),
        Err(Error::OutOfRange)
    );
}

#[test]
fn exact_noiseless_history_boundaries_and_long_frames() {
    let predictions = channel();
    let model = Model::new(predictions);
    for count in [
        0, 1, 2, 3, 15, 16, 31, 32, 63, 64, 65, 127, 128, 129, 460, 4000,
    ] {
        for initial in 0..16 {
            let expected = symbols(count);
            let values = observations(&predictions, initial, &expected);
            assert_eq!(
                decode(&model, initial as u8, &values),
                expected,
                "count={count}, initial={initial}"
            );
        }
    }
}

#[test]
fn noisy_stream_outputs_match_the_path_available_at_publication() {
    let predictions = channel();
    let model = Model::new(predictions);
    let mut values = observations(&predictions, 11, &symbols(460));
    for (i, value) in values.iter_mut().enumerate() {
        *value += ((i * 7919 % 18001) as i32) - 9000;
    }
    let mut decoder = Decoder::new(&model, 11).unwrap();
    let mut output = Vec::new();
    for (index, &value) in values.iter().enumerate() {
        let emitted = decoder.push(value).unwrap();
        if index + 1 < HISTORY {
            assert_eq!(emitted, None);
        }
        if let Some(symbol) = emitted {
            let available = full(&predictions, 11, &values[..=index]);
            assert_eq!(symbol, available[index + 1 - HISTORY]);
            output.push(symbol);
        }
    }
    let published = output.len();
    let count = decoder.finish(|symbol| output.push(symbol)).unwrap();
    assert_eq!(count, HISTORY - 1);
    assert_eq!(
        &output[published..],
        &full(&predictions, 11, &values)[published..]
    );
    assert_eq!(output.len(), values.len());
}

#[test]
fn extreme_models_observations_and_unsigned_costs_match_wide_reference() {
    for predictions in [
        [i16::MIN; 64],
        [i16::MAX; 64],
        core::array::from_fn(|index| if index & 1 == 0 { i16::MIN } else { i16::MAX }),
        core::array::from_fn(|index| (index as i32 * 1040 - 32768) as i16),
    ] {
        let model = Model::new(predictions);
        for initial in [0, 7, 15] {
            for values in [
                vec![INPUT_LIMIT; 63],
                vec![-INPUT_LIMIT; 64],
                (0..64)
                    .map(|i| {
                        if i & 1 == 0 {
                            INPUT_LIMIT
                        } else {
                            -INPUT_LIMIT
                        }
                    })
                    .collect(),
            ] {
                assert_eq!(
                    decode(&model, initial, &values),
                    full(&predictions, initial as usize, &values)
                );
            }
        }
    }
}

#[test]
fn deterministic_ties_and_unreachable_states() {
    let model = Model::new([0; 64]);
    for initial in 0..16 {
        assert_eq!(decode(&model, initial, &[0; 130]), vec![0; 130]);
    }
}

#[test]
fn candidates_above_signed_u32_midpoint_preserve_unsigned_order() {
    let mut rng = 0x1357_2468u32;
    let mut random = || {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        rng
    };
    let predictions = core::array::from_fn(|_| random() as i16);
    let values: Vec<i32> = (0..64)
        .map(|_| {
            if random() & 1 == 0 {
                INPUT_LIMIT
            } else {
                -INPUT_LIMIT
            }
        })
        .collect();
    let (expected, largest_candidate) = full_with_metric_bound(&predictions, 0, &values);
    assert!(largest_candidate > i32::MAX as u64);
    assert!(largest_candidate < u32::MAX as u64);
    assert_eq!(decode(&Model::new(predictions), 0, &values), expected);
}

#[test]
fn reset_errors_and_finish_do_not_replay_old_history() {
    let model = Model::new(channel());
    assert!(matches!(Decoder::new(&model, 16), Err(Error::InvalidState)));
    let mut decoder = Decoder::new(&model, 3).unwrap();
    for _ in 0..100 {
        decoder.push(1234).unwrap();
    }
    assert_eq!(decoder.push(INPUT_LIMIT + 1), Err(Error::OutOfRange));
    assert_eq!(decoder.push(0), Err(Error::Inactive));
    assert_eq!(
        decoder.finish(|_| panic!("invalid frame emitted")),
        Err(Error::Inactive)
    );
    decoder.reset(5).unwrap();
    assert_eq!(decoder.push(-INPUT_LIMIT - 1), Err(Error::OutOfRange));
    decoder.reset(5).unwrap();
    assert_eq!(decoder.reset(255), Err(Error::InvalidState));
    assert_eq!(decoder.push(0), Err(Error::Inactive));
    decoder.reset(5).unwrap();
    assert_eq!(decoder.finish(|_| panic!("empty frame emitted")), Ok(0));
    assert_eq!(
        decoder.finish(|_| panic!("double finish emitted")),
        Err(Error::Inactive)
    );
    assert_eq!(decoder.push(0), Err(Error::Inactive));
    decoder.reset(5).unwrap();
    decoder.push(1234).unwrap();
    let mut output = Vec::new();
    decoder.finish(|symbol| output.push(symbol)).unwrap();
    assert_eq!(output, decode(&model, 5, &[1234]));
}

#[test]
fn frame_length_limit_cannot_wrap_the_history_counter() {
    let model = Model::new([0; 64]);
    let mut decoder = Decoder::new(&model, 0).unwrap();
    let mut owned = OwnedDecoder::new();
    owned.begin(&model, 0).unwrap();
    let mut count = 0;
    for _ in 0..MAX_SYMBOLS {
        let result = decoder.push(0);
        assert_eq!(owned.push(0), result);
        count += usize::from(result.unwrap().is_some());
    }
    let tail = decoder.finish(|symbol| assert_eq!(symbol, 0));
    assert_eq!(owned.finish(|symbol| assert_eq!(symbol, 0)), tail);
    count += tail.unwrap();
    assert_eq!(count, MAX_SYMBOLS);
    decoder.reset(0).unwrap();
    owned.reset(0).unwrap();
    for _ in 0..MAX_SYMBOLS {
        assert_eq!(owned.push(0), decoder.push(0));
    }
    assert_eq!(decoder.push(0), Err(Error::TooLong));
    assert_eq!(owned.push(0), Err(Error::TooLong));
    assert_eq!(
        decoder.finish(|_| panic!("overflow emitted")),
        Err(Error::Inactive)
    );
    assert_eq!(
        owned.finish(|_| panic!("overflow emitted")),
        Err(Error::Inactive)
    );
}

#[test]
fn storage_is_fixed_and_model_is_separate() {
    assert_eq!(core::mem::size_of::<Model>(), 128);
    assert!(core::mem::size_of::<Decoder<'static>>() <= 400);
    assert_eq!(core::mem::size_of::<OwnedDecoder>(), 516);
}

#[test]
fn wide_ratio_preserves_rounding_and_rejects_before_scaling() {
    for n in [
        i32::MIN,
        -16_000_001,
        -7,
        -5,
        -3,
        -1,
        0,
        1,
        3,
        5,
        7,
        16_000_001,
        i32::MAX,
    ] {
        for d in [0, 1, 3, 8192, 1_000_000, 134_217_728, u32::MAX] {
            assert_eq!(quantize_ratio_wide(i64::from(n), d), quantize_ratio(n, d));
        }
    }
    for n in [i64::MIN, i64::MAX, 16 * i64::from(u32::MAX) + 1] {
        assert_eq!(quantize_ratio_wide(n, u32::MAX), Err(Error::OutOfRange));
    }
    assert_eq!(
        quantize_ratio_wide(i64::MIN, 0),
        Err(Error::ZeroDenominator)
    );
    for sign in [-1, 1] {
        assert_eq!(
            quantize_ratio_wide(sign * 16 * i64::from(u32::MAX), u32::MAX),
            Ok(sign as i32 * INPUT_LIMIT)
        );
        // Exact half ties with both numerator and denominator above i32::MAX.
        assert_eq!(
            quantize_ratio_wide(sign * 4_295_229_440, 2_147_483_648),
            Ok(sign as i32 * 8192)
        );
        assert_eq!(
            quantize_ratio_wide(sign * 4_295_753_728, 2_147_483_648),
            Ok(sign as i32 * 8194)
        );
    }
    // A valid high-DC sync can yield this wide subtraction on the next sample.
    assert_eq!(
        quantize_ratio_wide(-2_320_184_160, 16 * 186_480),
        Err(Error::OutOfRange)
    );
    assert_eq!(quantize_ratio_wide(4_294_967_297, u32::MAX), Ok(4096));
    assert_eq!(quantize_ratio_wide(-4_294_967_297, u32::MAX), Ok(-4096));
}

#[test]
fn owned_model_replacement_is_explicit_and_cannot_mutate_an_active_frame() {
    let predictions = channel();
    let model = Model::new(predictions);
    let expected = symbols(460);
    let values = observations(&predictions, 11, &expected);
    let mut decoder = OwnedDecoder::new();
    assert_eq!(decoder.push(0), Err(Error::Inactive));
    assert_eq!(
        decoder.finish(|_| panic!("idle emitted")),
        Err(Error::Inactive)
    );
    assert_eq!(decoder.begin(&model, 16), Err(Error::InvalidState));
    decoder.begin(&model, 11).unwrap();
    let mut output = Vec::new();
    for &value in &values[..100] {
        if let Some(symbol) = decoder.push(value).unwrap() {
            output.push(symbol);
        }
    }
    assert_eq!(decoder.begin(&Model::new([0; 64]), 0), Err(Error::Active));
    assert_eq!(decoder.begin(&Model::new([0; 64]), 255), Err(Error::Active));
    // Moving the owner while working cannot invalidate a model reference.
    let mut decoder = Box::new(decoder);
    for &value in &values[100..] {
        if let Some(symbol) = decoder.push(value).unwrap() {
            output.push(symbol);
        }
    }
    decoder.finish(|symbol| output.push(symbol)).unwrap();
    assert_eq!(output, expected);
    decoder.begin(&Model::new([0; 64]), 0).unwrap();
    decoder.push(0).unwrap();
    let mut tail = Vec::new();
    decoder.finish(|symbol| tail.push(symbol)).unwrap();
    assert_eq!(tail, vec![0]);
}

#[test]
fn owned_cancel_reset_errors_and_tail_match_borrowed_lifecycle() {
    let model = Model::new(channel());
    let mut owned = OwnedDecoder::new();
    for count in [0, 1, 63, 64, 100, 459] {
        owned.begin(&model, 7).unwrap();
        for _ in 0..count {
            owned.push(1234).unwrap();
        }
        owned.cancel();
        assert_eq!(
            owned.finish(|_| panic!("cancelled emitted")),
            Err(Error::Inactive)
        );
        assert_eq!(owned.push(0), Err(Error::Inactive));
        owned.reset(3).unwrap();
        let mut reference = Decoder::new(&model, 3).unwrap();
        for value in [0, INPUT_LIMIT, -INPUT_LIMIT, 55] {
            assert_eq!(owned.push(value), reference.push(value));
        }
        let mut a = Vec::new();
        let mut b = Vec::new();
        assert_eq!(owned.finish(|s| a.push(s)), reference.finish(|s| b.push(s)));
        assert_eq!(a, b);
        assert_eq!(
            owned.finish(|_| panic!("double finish")),
            Err(Error::Inactive)
        );
    }
    owned.reset(2).unwrap();
    assert_eq!(owned.push(INPUT_LIMIT + 1), Err(Error::OutOfRange));
    assert_eq!(
        owned.finish(|_| panic!("invalid emitted")),
        Err(Error::Inactive)
    );
    owned.reset(2).unwrap();
    assert_eq!(owned.reset(16), Err(Error::InvalidState));
    assert_eq!(owned.push(0), Err(Error::Inactive));
    // Invalid model replacement does not replace the retained model.
    assert_eq!(
        owned.begin(&Model::new([0; 64]), 16),
        Err(Error::InvalidState)
    );
    owned.reset(2).unwrap();
    owned.push(1234).unwrap();
    let mut a = Vec::new();
    owned.finish(|s| a.push(s)).unwrap();
    assert_eq!(a, decode(&model, 2, &[1234]));
}

#[test]
fn inactive_zero_model_reset_initializes_every_state_and_discards_old_work() {
    let zero = Model::new([0; 64]);
    for initial in 0..16 {
        // Exercise reset before the first begin, then reuse dirty history and
        // metrics. Empty and traceback-boundary frames must match a new decoder.
        let mut owned = const { OwnedDecoder::new() };
        for count in [0, 1, 63, 64, 65] {
            owned.reset(initial).unwrap();
            let mut borrowed = Decoder::new(&zero, initial).unwrap();
            let mut a = Vec::new();
            let mut b = Vec::new();
            for index in 0..count {
                let value = [INPUT_LIMIT, -INPUT_LIMIT, 0, 1234][index % 4];
                let result = owned.push(value);
                assert_eq!(result, borrowed.push(value));
                if let Some(symbol) = result.unwrap() { a.push(symbol); b.push(symbol); }
            }
            assert_eq!(owned.finish(|s| a.push(s)), borrowed.finish(|s| b.push(s)));
            assert_eq!(a, b);
            assert_eq!(a, full(&[0; 64], initial as usize,
                &(0..count).map(|i| [INPUT_LIMIT, -INPUT_LIMIT, 0, 1234][i % 4]).collect::<Vec<_>>()));
            assert_eq!(owned.reset(16), Err(Error::InvalidState));
            assert_eq!(owned.push(0), Err(Error::Inactive));
            assert_eq!(owned.finish(|_| panic!("inactive emitted")), Err(Error::Inactive));
        }
        // A nonzero channel makes the initial-state metrics observable. Compare
        // against the independent full-history oracle, not only the shared core.
        let predictions = channel();
        owned.begin(&Model::new(predictions), initial).unwrap();
        let values = observations(&predictions, initial as usize, &symbols(65));
        let mut output = Vec::new();
        for &value in &values {
            if let Some(symbol) = owned.push(value).unwrap() { output.push(symbol); }
        }
        owned.finish(|s| output.push(s)).unwrap();
        assert_eq!(output, full(&predictions, initial as usize, &values));
    }
}

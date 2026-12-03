use uflex::code::{correct, correct_soft, encode, SoftWord};

fn samples(word: u32) -> [i16; 32] {
    core::array::from_fn(|i| if word & (1 << i) != 0 { i16::MAX } else { i16::MIN })
}

#[test]
fn repeated_chase_trials_for_one_legal_word_agree() {
    for info in [0, 1, 0x14_9A2C, 0x1F_FFFF] {
        let expected = Some(SoftWord { info, cost: 0, changed: 0 });
        assert_eq!(correct_soft::<0>(&samples(encode(info))), expected);
        assert_eq!(correct_soft::<4>(&samples(encode(info))), expected);
    }
}

#[test]
fn weak_errors_in_the_first_middle_and_parity_samples() {
    // Calculated independently from the BCH generator with bit 0 sent first.
    let info = 0x14_9A2C;
    let word = 0x6F54_9A2C;
    assert_eq!(encode(info), word);
    assert!(correct(word ^ 1 ^ (1 << 11) ^ (1 << 31)).is_none());
    let mut input = samples(word);
    for (i, magnitude) in [(0, 1), (11, 2), (31, 3)] {
        input[i] = if input[i] > 0 { -magnitude } else { magnitude };
    }
    assert_eq!(correct_soft::<3>(&input), Some(SoftWord { info, cost: 6, changed: 3 }));
}

#[test]
fn equal_cost_distinct_words_are_rejected() {
    // 0 and encode(8) differ at these six positions. The midpoint is equidistant.
    let mut input = [-90; 32];
    for (i, value) in [(3, 1), (21, 1), (22, 1), (23, -1), (24, -1), (29, -1)] {
        input[i] = value;
    }
    assert_eq!(correct_soft::<4>(&input), None);
    input[3] = 2;
    assert_eq!(correct_soft::<4>(&input), Some(SoftWord { info: 8, cost: 3, changed: 3 }));
}

#[test]
fn missing_candidate_and_fully_erased_word_are_rejected() {
    let word = 0x598B_88DBu32;
    let input = core::array::from_fn(|i| {
        let mag = i as i16 + 1;
        if word & (1 << i) != 0 { mag } else { -mag }
    });
    assert!(correct_soft::<3>(&input).is_none());
    assert!(correct_soft::<3>(&[0; 32]).is_none());
}

#[test]
fn full_scale_negative_reliability_does_not_overflow_the_score() {
    let info = 1;
    let mut input = samples(encode(info));
    input[0] = i16::MIN;
    assert_eq!(correct_soft::<0>(&input), Some(SoftWord { info, cost: 32768, changed: 1 }));
}

#![cfg(feature = "fixed")]

//! Интеграционные проверки алгебраических законов на потоках отсчётов (`A-05`, `A-06`, `A-12`, `S-4`).

use core::num::NonZeroUsize;
use dsp_core::{
    max_reduce_op, Chain, Id, Pipeline, SlidingAcc, SlidingSum, SlidingWindowSum, Stage,
    MAX_REDUCE_IDENTITY,
};
use fixed::U32F30;

/// Стадия с состоянием: линейный накопитель `y_t = a * x_t + b * state_{t-1}`.
#[derive(Clone)]
struct StatefulAffine {
    a: i64,
    b: i64,
    state: i64,
}

impl StatefulAffine {
    fn new(a: i64, b: i64) -> Self {
        Self { a, b, state: 0 }
    }
}

impl Stage<i64> for StatefulAffine {
    type Out = i64;

    fn step(&mut self, input: i64) -> i64 {
        let out = self.a.wrapping_mul(input).wrapping_add(self.b.wrapping_mul(self.state));
        self.state = input;
        out
    }
}

#[test]
fn law_chain_associativity_on_stateful_stream() {
    let stream = [1_i64, -3, 7, 0, 15, -22, 4, 9, -1, 100, -50, 13];

    // ((s1 -> s2) -> s3)
    let mut left = Chain::new(
        Chain::new(StatefulAffine::new(2, 1), StatefulAffine::new(-1, 3)),
        StatefulAffine::new(4, -2),
    );
    // (s1 -> (s2 -> s3))
    let mut right = Chain::new(
        StatefulAffine::new(2, 1),
        Chain::new(StatefulAffine::new(-1, 3), StatefulAffine::new(4, -2)),
    );

    for &x in &stream {
        assert_eq!(left.step(x), right.step(x));
    }
}

#[test]
fn law_id_left_and_right_identity_on_stateful_stream() {
    let stream = [5_i64, -2, 0, 11, -7, 3, 19, -13];

    let mut plain = StatefulAffine::new(3, -2);
    let mut left_id = Pipeline::new(Id).then(StatefulAffine::new(3, -2));
    let mut right_id = Pipeline::new(StatefulAffine::new(3, -2)).then(Id);

    for &x in &stream {
        let expected = plain.step(x);
        assert_eq!(left_id.step(x), expected);
        assert_eq!(right_id.step(x), expected);
    }
}

#[test]
fn law_sliding_sum_equals_direct_window_sum_on_stream() {
    const W: usize = 5;
    let stream = [10_u64, 25, 0, 100, 7, 33, 1, 999, 42, 0, 18, 77, 5];

    let mut sws = SlidingWindowSum::<u64, W>::new();
    let mut inc = SlidingSum::<u64>::new(NonZeroUsize::new(W).unwrap());
    let mut history = [0_u64; W];

    for (t, &x) in stream.iter().enumerate() {
        let outgoing = history[t % W];
        history[t % W] = x;

        let direct: u64 = history.iter().copied().fold(0_u64, u64::wrapping_add);
        assert_eq!(sws.step(x), direct);
        assert_eq!(inc.step((x, outgoing)), direct);
    }
}

#[test]
fn law_accumulator_monoid_and_abelian_group() {
    let vals: [u64; 5] = [0, 1, 42, u64::MAX - 3, u64::MAX];
    for &a in &vals {
        // Нейтральный элемент ZERO
        assert_eq!(<u64 as SlidingAcc>::wrapping_add(a, u64::ZERO), a);
        assert_eq!(<u64 as SlidingAcc>::wrapping_add(u64::ZERO, a), a);
        // Обратный элемент: (a + b) - b == a (mod 2^64)
        for &b in &vals {
            let ab = <u64 as SlidingAcc>::wrapping_add(a, b);
            let ba = <u64 as SlidingAcc>::wrapping_add(b, a);
            assert_eq!(ab, ba); // коммутативность
            assert_eq!(<u64 as SlidingAcc>::wrapping_sub(ab, b), a);
            for &c in &vals {
                let lhs = <u64 as SlidingAcc>::wrapping_add(ab, c);
                let rhs = <u64 as SlidingAcc>::wrapping_add(
                    a,
                    <u64 as SlidingAcc>::wrapping_add(b, c),
                );
                assert_eq!(lhs, rhs); // ассоциативность
            }
        }
    }
}

#[test]
fn law_max_reduce_monoid_associativity_commutativity_and_identity() {
    let items = [
        (0_usize, U32F30::ZERO),
        (1_usize, U32F30::ZERO),
        (2_usize, U32F30::from_bits(10)),
        (3_usize, U32F30::from_bits(10)),
        (4_usize, U32F30::from_bits(1 << 30)),
    ];

    for &a in &items {
        // Левая и правая единица (usize::MAX, ZERO)
        assert_eq!(max_reduce_op(MAX_REDUCE_IDENTITY, a), a);
        assert_eq!(max_reduce_op(a, MAX_REDUCE_IDENTITY), a);

        for &b in &items {
            // Коммутативность
            assert_eq!(max_reduce_op(a, b), max_reduce_op(b, a));
            for &c in &items {
                // Ассоциативность
                assert_eq!(
                    max_reduce_op(max_reduce_op(a, b), c),
                    max_reduce_op(a, max_reduce_op(b, c))
                );
            }
        }
    }

    // При всех нулевых каналах и K >= 1 результат — (0, ZERO)
    let all_zero = (0..5_usize).fold(MAX_REDUCE_IDENTITY, |acc, k| {
        max_reduce_op(acc, (k, U32F30::ZERO))
    });
    assert_eq!(all_zero, (0, U32F30::ZERO));
}

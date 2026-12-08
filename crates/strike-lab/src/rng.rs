//! Seeded pseudo-randomness for the harness. Test tooling only: never used by gameplay rules.
//!
//! SplitMix64 (Steele/Lea/Flood 2014), hand-rolled so the lab needs no RNG crate and so a run's numbers
//! depend on the scenario seed alone — not on a dependency's version. Every draw is a pure function of the
//! state, so two runs of the same scenario make the same decisions (contract AC-2).

/// Deterministic stream of pseudo-random numbers.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

/// 2^64 / golden ratio, the SplitMix64 increment.
const GAMMA: u64 = 0x9e37_79b9_7f4a_7c15;

impl Rng {
    /// A stream for `seed`.
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// An independent stream for the same `seed`, labelled by `salt` (e.g. a client index and direction).
    /// Streams are independent so that adding a client cannot change what the others experience.
    pub fn stream(seed: u64, salt: u64) -> Self {
        Self::new(seed ^ salt.wrapping_mul(GAMMA))
    }

    /// Next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(GAMMA);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in `[0, 1)` with 53 bits of mantissa.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// `true` with probability `pct` percent. `pct <= 0` and `pct >= 100` are decided without drawing, so a
    /// clean link consumes no randomness at all and its timing is exactly its latency.
    pub fn chance(&mut self, pct: f32) -> bool {
        // NaN falls through to the comparison below, which is false; validation rejects it anyway.
        if pct <= 0.0 {
            return false;
        }
        if pct >= 100.0 {
            return true;
        }
        self.unit() * 100.0 < f64::from(pct)
    }

    /// Uniform in `0..n`; `0` for `n <= 1` (drawn only when there is a choice to make).
    ///
    /// ponytail: modulo, so values are biased by at most 2^-32 for the millisecond-sized ranges used here.
    pub fn below(&mut self, n: u32) -> u32 {
        if n <= 1 {
            return 0;
        }
        ((self.next_u64() >> 32) as u32) % n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // AC-2
    #[test]
    fn same_seed_same_sequence() {
        let draw = |seed| {
            let mut rng = Rng::new(seed);
            (0..8).map(|_| rng.next_u64()).collect::<Vec<_>>()
        };
        assert_eq!(draw(7), draw(7));
        assert_ne!(draw(7), draw(8));
    }

    // AC-2: streams of one seed must not share a position, or client 2 would shift client 1's decisions.
    #[test]
    fn streams_are_independent() {
        let mut a = Rng::stream(99, 0);
        let mut b = Rng::stream(99, 1);
        assert_ne!(a.next_u64(), b.next_u64());
        let mut again = Rng::stream(99, 1);
        assert_eq!(Rng::stream(99, 1).next_u64(), again.next_u64());
    }

    // AC-4: the shortcuts in `chance` must not consume draws, or impairment would shift packet delays.
    #[test]
    fn certain_outcomes_consume_no_randomness() {
        let mut rng = Rng::new(3);
        assert!(!rng.chance(0.0) && !rng.chance(-5.0));
        assert!(rng.chance(100.0) && rng.chance(1e9));
        assert_eq!(rng.below(1), 0);
        assert_eq!(rng.next_u64(), Rng::new(3).next_u64());
    }

    #[test]
    fn unit_is_in_range_and_below_is_bounded() {
        let mut rng = Rng::new(42);
        for _ in 0..1000 {
            let u = rng.unit();
            assert!((0.0..1.0).contains(&u), "{u}");
            assert!(rng.below(7) < 7);
        }
    }
}

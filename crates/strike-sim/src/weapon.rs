//! Weapon rules: fire-rate gating and damage falloff.
//!
//! Example rule landed at M0 so the test gates exercise real logic. Values come from data
//! (`strike-data`) in later milestones; nothing here is tuned for balance.

use crate::Tick;

/// Data-driven weapon parameters relevant to firing and damage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeaponSpec {
    /// Maximum rate of fire.
    pub rounds_per_minute: u32,
    /// Damage at or below `falloff_start_m`.
    pub base_damage: f32,
    /// Distance at which damage starts to fall off.
    pub falloff_start_m: f32,
    /// Distance at which damage reaches `base_damage * min_damage_frac`.
    pub falloff_end_m: f32,
    /// Fraction of `base_damage` dealt at and beyond `falloff_end_m`, in `[0, 1]`.
    pub min_damage_frac: f32,
}

/// Why a [`WeaponSpec`] was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecError {
    ZeroFireRate,
    NonPositiveDamage,
    BadFalloffRange,
    MinDamageFracOutOfRange,
}

impl WeaponSpec {
    /// Rejects specs that would make the rules below meaningless. Data loading must call this.
    pub fn validate(&self) -> Result<(), SpecError> {
        if self.rounds_per_minute == 0 {
            return Err(SpecError::ZeroFireRate);
        }
        if !(self.base_damage.is_finite() && self.base_damage > 0.0) {
            return Err(SpecError::NonPositiveDamage);
        }
        let range_ok = self.falloff_start_m.is_finite()
            && self.falloff_end_m.is_finite()
            && self.falloff_start_m >= 0.0
            && self.falloff_end_m > self.falloff_start_m;
        if !range_ok {
            return Err(SpecError::BadFalloffRange);
        }
        if !(0.0..=1.0).contains(&self.min_damage_frac) {
            return Err(SpecError::MinDamageFracOutOfRange);
        }
        Ok(())
    }

    /// Minimum number of ticks between two shots at `tick_hz`.
    ///
    /// ponytail: rounded *up* to whole ticks, so the effective rate never exceeds the spec
    /// (e.g. 700 RPM at 30 Hz fires at 600 RPM). Add a sub-tick accumulator when weapons are tuned (M2-1).
    pub fn ticks_between_shots(&self, tick_hz: u32) -> u64 {
        let ticks_per_minute = u64::from(tick_hz) * 60;
        ticks_per_minute
            .div_ceil(u64::from(self.rounds_per_minute.max(1)))
            .max(1)
    }

    /// Damage dealt to a target `distance_m` away. Linear falloff between start and end.
    /// Negative distances are treated as 0 (point blank). Non-finite distances (corrupt input on the
    /// server-authority path) get the *minimum* damage, never the attacker-favourable maximum.
    pub fn damage_at(&self, distance_m: f32) -> f32 {
        let min_damage = self.base_damage * self.min_damage_frac;
        if !distance_m.is_finite() {
            return min_damage;
        }
        let d = distance_m.max(0.0);
        if d <= self.falloff_start_m {
            self.base_damage
        } else if d >= self.falloff_end_m {
            min_damage
        } else {
            let t = (d - self.falloff_start_m) / (self.falloff_end_m - self.falloff_start_m);
            self.base_damage + (min_damage - self.base_damage) * t
        }
    }
}

/// Server-side fire-rate gate for one weapon instance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FireGate {
    next_allowed: Tick,
}

impl FireGate {
    /// Returns `true` and records the shot if the weapon may fire at `now`.
    /// Ticks must be non-decreasing; an older tick is simply rejected.
    pub fn try_fire(&mut self, now: Tick, spec: &WeaponSpec, tick_hz: u32) -> bool {
        if now < self.next_allowed {
            return false;
        }
        // saturating: a wrapped `next_allowed` would let the weapon fire every tick.
        self.next_allowed = now.saturating_add(spec.ticks_between_shots(tick_hz));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TICK_HZ;
    use proptest::prelude::*;

    fn rifle() -> WeaponSpec {
        WeaponSpec {
            rounds_per_minute: 600,
            base_damage: 30.0,
            falloff_start_m: 20.0,
            falloff_end_m: 60.0,
            min_damage_frac: 0.5,
        }
    }

    #[test]
    fn rifle_spec_is_valid() {
        assert_eq!(rifle().validate(), Ok(()));
    }

    #[test]
    fn invalid_specs_are_rejected() {
        let r = rifle();
        let cases = [
            (
                WeaponSpec {
                    rounds_per_minute: 0,
                    ..r
                },
                SpecError::ZeroFireRate,
            ),
            (
                WeaponSpec {
                    base_damage: 0.0,
                    ..r
                },
                SpecError::NonPositiveDamage,
            ),
            (
                WeaponSpec {
                    base_damage: f32::NAN,
                    ..r
                },
                SpecError::NonPositiveDamage,
            ),
            (
                WeaponSpec {
                    falloff_end_m: 10.0,
                    ..r
                },
                SpecError::BadFalloffRange,
            ),
            (
                WeaponSpec {
                    falloff_start_m: -1.0,
                    ..r
                },
                SpecError::BadFalloffRange,
            ),
            (
                WeaponSpec {
                    min_damage_frac: 1.5,
                    ..r
                },
                SpecError::MinDamageFracOutOfRange,
            ),
        ];
        for (spec, err) in cases {
            assert_eq!(spec.validate(), Err(err), "{spec:?}");
        }
    }

    #[test]
    fn fire_interval_rounds_up_to_whole_ticks() {
        assert_eq!(rifle().ticks_between_shots(TICK_HZ), 3); // 1800 / 600
        let fast = WeaponSpec {
            rounds_per_minute: 700,
            ..rifle()
        };
        assert_eq!(fast.ticks_between_shots(TICK_HZ), 3); // ceil(2.57)
        let absurd = WeaponSpec {
            rounds_per_minute: 100_000,
            ..rifle()
        };
        assert_eq!(absurd.ticks_between_shots(TICK_HZ), 1);
    }

    #[test]
    fn gate_blocks_until_interval_elapsed() {
        let spec = rifle();
        let mut gate = FireGate::default();
        assert!(gate.try_fire(10, &spec, TICK_HZ));
        assert!(!gate.try_fire(11, &spec, TICK_HZ));
        assert!(!gate.try_fire(12, &spec, TICK_HZ));
        assert!(gate.try_fire(13, &spec, TICK_HZ));
        assert!(!gate.try_fire(5, &spec, TICK_HZ), "older tick rejected");
    }

    #[test]
    fn gate_does_not_wrap_at_tick_max() {
        let spec = rifle();
        let mut gate = FireGate::default();
        assert!(gate.try_fire(Tick::MAX - 1, &spec, TICK_HZ)); // no overflow panic
        // A wrapped next_allowed (= 1) would let the same tick fire again.
        assert!(
            !gate.try_fire(Tick::MAX - 1, &spec, TICK_HZ),
            "must stay blocked, not wrap"
        );
    }

    #[test]
    fn damage_falloff_endpoints() {
        let spec = rifle();
        assert_eq!(spec.damage_at(0.0), 30.0);
        assert_eq!(spec.damage_at(20.0), 30.0);
        assert_eq!(spec.damage_at(40.0), 22.5);
        assert_eq!(spec.damage_at(60.0), 15.0);
        assert_eq!(spec.damage_at(1_000.0), 15.0);
        assert_eq!(spec.damage_at(-5.0), 30.0);
        assert_eq!(
            spec.damage_at(f32::NAN),
            15.0,
            "corrupt distance gets minimum damage"
        );
        assert_eq!(spec.damage_at(f32::INFINITY), 15.0);
    }

    fn valid_spec() -> impl Strategy<Value = WeaponSpec> {
        (
            1u32..=2_000,
            0.1f32..500.0,
            0.0f32..100.0,
            0.1f32..200.0,
            0.0f32..=1.0,
        )
            .prop_map(|(rpm, dmg, start, span, frac)| WeaponSpec {
                rounds_per_minute: rpm,
                base_damage: dmg,
                falloff_start_m: start,
                falloff_end_m: start + span,
                min_damage_frac: frac,
            })
    }

    proptest! {
        #[test]
        fn damage_is_bounded_and_non_increasing(spec in valid_spec(), a in 0.0f32..500.0, b in 0.0f32..500.0) {
            prop_assert_eq!(spec.validate(), Ok(()));
            let (near, far) = if a <= b { (a, b) } else { (b, a) };
            let (dn, df) = (spec.damage_at(near), spec.damage_at(far));
            let lo = spec.base_damage * spec.min_damage_frac;
            prop_assert!(dn >= df - 1e-3, "damage grew with distance: {dn} -> {df}");
            prop_assert!(df >= lo - 1e-3 && dn <= spec.base_damage + 1e-3);
        }

        #[test]
        fn gate_never_exceeds_fire_rate(spec in valid_spec(), gaps in proptest::collection::vec(0u64..5, 1..300)) {
            let interval = spec.ticks_between_shots(TICK_HZ);
            // Independent of the implementation: the interval may never allow more than the spec's RPM.
            prop_assert!(interval * u64::from(spec.rounds_per_minute) >= u64::from(TICK_HZ) * 60,
                "interval {interval} ticks exceeds {} RPM", spec.rounds_per_minute);
            let mut gate = FireGate::default();
            let mut now: Tick = 0;
            let mut last_shot: Option<Tick> = None;
            for gap in gaps {
                now += gap;
                if gate.try_fire(now, &spec, TICK_HZ) {
                    if let Some(prev) = last_shot {
                        prop_assert!(now - prev >= interval, "shots {prev} and {now} closer than {interval}");
                    }
                    last_shot = Some(now);
                }
            }
        }
    }
}

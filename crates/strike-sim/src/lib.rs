//! Pure gameplay rules. NO bevy, NO IO, NO platform code. Deterministic per build.
//!
//! Everything here is plain Rust so it is unit-testable in milliseconds and reusable by any engine
//! (ADR-0001 engine hedge).

pub mod collider;
pub mod eventlog;
pub mod hitscan;
pub mod movement;
pub mod recording;
pub mod weapon;

/// Version of the simulation rules. Bump when gameplay-visible rules change.
pub const SIM_VERSION: u32 = 1;

/// Server simulation tick rate (ARCHITECTURE.md §4).
pub const TICK_HZ: u32 = 30;

/// How far a float comparison `a` vs `b` is from flipping, relative to the size of the numbers: `|a − b| /
/// max(|a|, |b|, 1)`, clamped to `0.0..=1.0`. Zero means the decision sat on its boundary; a non-finite input
/// counts as zero (the worst case).
///
/// A fragility *indicator*, not a bound: it says how close a decision came to flipping if two hosts first
/// disagreed by a few units in the last place of the operands, which scale with their magnitude. It does not
/// bound divergence that compounds over many ticks; measuring that is the state-trace comparison's job
/// (contract AC-6). The floor of 1 (one metre, one second) is a heuristic that stops values near zero from
/// reporting a huge margin when they were computed from much larger operands. Used by the match driver for
/// the decision margin the log footer carries (contract AC-7); a scenario's margin floor must be strictly
/// positive.
///
/// Computed in f64 (exact for f32 operands, deterministic IEEE arithmetic) so operands far apart cannot
/// overflow into the worst case. A subnormal result is flushed to 0.0 explicitly, so a host that flushes
/// subnormals and one that does not record the same margin.
pub fn relative_margin(a: f32, b: f32) -> f32 {
    if !(a.is_finite() && b.is_finite()) {
        return 0.0;
    }
    let (a, b) = (f64::from(a), f64::from(b));
    let m = ((a - b).abs() / a.abs().max(b.abs()).max(1.0)).min(1.0) as f32;
    if m < f32::MIN_POSITIVE { 0.0 } else { m }
}

/// Simulation tick counter.
pub type Tick = u64;

/// Identity of a player or bot within a match (hitbox owner, shooter, damage source).
pub type PlayerId = u32;

/// Minimal 3D vector in metres (or metres/second). Y is up; the ground plane is X/Z.
///
/// ponytail: hand-rolled because glam (allowed by ARCHITECTURE.md §3) is not a dependency yet and only
/// add/sub/scale/dot are needed. Switch to `glam::Vec3` when a module needs more.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl core::ops::Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl core::ops::Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl core::ops::Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k, self.z * k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a fixed movement script and fixed shots and returns every resulting f32 as raw bits.
    fn golden_run() -> Vec<u32> {
        use crate::hitscan::{Hitbox, Zone, raycast_with_margin};
        use crate::movement::{MoveInput, MoveState, MovementSpec, step};
        let spec = MovementSpec {
            walk_speed: 4.5,
            sprint_speed: 6.5,
            crouch_speed: 2.0,
            ground_accel: 30.0,
            ground_decel: 20.0,
            gravity: 9.81,
            jump_speed: 5.0,
        };
        let dt = 1.0 / TICK_HZ as f32;
        let mut s = MoveState {
            position: Vec3::new(0.25, 0.0, -1.5),
            velocity: Vec3::ZERO,
            grounded: true,
        };
        let mut bits = Vec::new();
        for tick in 0..90u32 {
            let input = MoveInput {
                wish: [0.6, 0.8],
                sprint: tick < 40,
                crouch: tick >= 70,
                jump: tick == 20,
            };
            s = step(&s, &input, Some(0.0), &spec, dt);
            if tick % 15 == 14 {
                for v in [s.position, s.velocity] {
                    bits.extend([v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]);
                }
            }
        }
        let boxes = [
            Hitbox::capsule(
                1,
                Zone::Body,
                Vec3::new(3.0, 0.2, 40.0),
                Vec3::new(3.0, 1.3, 40.0),
                0.3,
            ),
            Hitbox::sphere(1, Zone::Head, Vec3::new(3.0, 1.75, 40.0), 0.15),
            Hitbox::capsule(
                2,
                Zone::Body,
                Vec3::new(-7.3, 0.2, 61.7),
                Vec3::new(-7.3, 1.3, 61.7),
                0.3,
            ),
        ];
        let eye = s.position + Vec3::new(0.0, 1.6, 0.0);
        for target in [
            Vec3::new(3.0, 1.75, 40.0),
            Vec3::new(3.0, 0.9, 40.0),
            Vec3::new(-7.3, 1.0, 61.7),
            // Off-centre, so the graze margins depend on the miss-distance arithmetic, not just r².
            Vec3::new(3.21, 0.9, 40.0),
            Vec3::new(3.07, 1.81, 39.97),
            // A clean miss between the two targets.
            Vec3::new(-2.0, 1.0, 50.0),
        ] {
            let (hit, margin) = raycast_with_margin(eye, target - eye, 1000.0, 9, &boxes);
            bits.push(hit.map_or(u32::MAX, |h| h.distance.to_bits()));
            bits.push(margin.to_bits());
        }
        bits
    }

    /// AC-3 / AC-5: the cheapest cross-ISA detector. Run as `cargo test -p strike-sim --target aarch64-…`
    /// it would fail here long before a whole match is replayed on a device (no such run is wired up yet):
    /// these bits were captured on x86-64, and the rules use only IEEE `+ − × ÷ sqrt` on f32, so a mismatch
    /// is a P1 condition broken on that target.
    #[test]
    fn movement_and_hitscan_match_golden_f32_bit_patterns() {
        let bits = golden_run();
        assert_eq!(bits, golden_run(), "not even reproducible in-process");
        assert_eq!(bits, GOLDEN_BITS, "{bits:#010x?}");
    }

    const GOLDEN_BITS: &[u32] = &[
        0x3feb851e, 0x00000000, 0x3f1eb853, 0x40799999, 0x00000000, 0x40a66666, 0x40728f62,
        0x3f8f92c4, 0x404e147d, 0x40799999, 0x3fdd7099, 0x40a66666, 0x40b7ae1b, 0x3f42aa98,
        0x40ba3d6f, 0x40799999, 0xc04b333c, 0x40a66666, 0x40ea8f67, 0x00000000, 0x40fe1475,
        0x402ccccd, 0x00000000, 0x40666667, 0x4106e14e, 0x00000000, 0x411681b1, 0x3f99999a,
        0x00000000, 0x3fcccccd, 0x41107ae7, 0x00000000, 0x41234e7d, 0x3f99999a, 0x00000000,
        0x3fcccccd, 0x41f1fb82, 0x3cb851ec, 0x41f0d7e2, 0x3db851ec, 0x4256e55d, 0x3db851ec,
        0x41f17e7f, 0x3d42a562, 0x41f2343a, 0x3c7490b3, 0xffffffff, 0x3f7a22e2,
    ];

    #[test]
    fn relative_margin_is_scaled_symmetric_and_worst_case_on_nonsense() {
        assert_eq!(relative_margin(2.0, 2.0), 0.0, "on the boundary");
        assert_eq!(relative_margin(3.0, 4.0), 0.25);
        assert_eq!(relative_margin(4.0, 3.0), 0.25, "symmetric");
        assert_eq!(relative_margin(-3.0, -4.0), 0.25);
        // Below one metre the floor applies, so tiny operands do not inflate the margin.
        assert_eq!(relative_margin(0.001, 0.0), 0.001);
        // Large numbers: one ULP apart is a tiny relative margin, as it should be.
        let big = 1_000.0f32;
        let next = f32::from_bits(big.to_bits() + 1);
        assert!(relative_margin(big, next) < 1e-6);
        assert!(relative_margin(big, next) > 0.0);
        // Clamped to 1, and non-finite is the worst case.
        assert_eq!(relative_margin(-5.0, 5.0), 1.0);
        // Far apart never overflows into the worst case.
        assert_eq!(relative_margin(f32::MAX, -f32::MAX), 1.0);
        assert_eq!(relative_margin(2e38, -2e38), 1.0);
        // Subnormal margins are flushed to zero, the same on every host.
        assert_eq!(relative_margin(f32::from_bits(1), 0.0), 0.0);
        assert_eq!(relative_margin(f32::MIN_POSITIVE, 0.0), f32::MIN_POSITIVE);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(relative_margin(bad, 0.0), 0.0);
            assert_eq!(relative_margin(0.0, bad), 0.0);
        }
    }
}

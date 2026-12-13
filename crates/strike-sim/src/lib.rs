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
    use super::relative_margin;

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

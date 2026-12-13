//! Pure gameplay rules. NO bevy, NO IO, NO platform code. Deterministic per build.
//!
//! Everything here is plain Rust so it is unit-testable in milliseconds and reusable by any engine
//! (ADR-0001 engine hedge).

pub mod eventlog;
pub mod hitscan;
pub mod movement;
pub mod recording;
pub mod weapon;

/// Version of the simulation rules. Bump when gameplay-visible rules change.
pub const SIM_VERSION: u32 = 1;

/// Server simulation tick rate (ARCHITECTURE.md §4).
pub const TICK_HZ: u32 = 30;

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

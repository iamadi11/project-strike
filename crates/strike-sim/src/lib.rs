//! Pure gameplay rules. NO bevy, NO IO, NO platform code. Deterministic per build.
//!
//! Everything here is plain Rust so it is unit-testable in milliseconds and reusable by any engine
//! (ADR-0001 engine hedge).

pub mod weapon;

/// Version of the simulation rules. Bump when gameplay-visible rules change.
pub const SIM_VERSION: u32 = 1;

/// Server simulation tick rate (ARCHITECTURE.md §4).
pub const TICK_HZ: u32 = 30;

/// Simulation tick counter.
pub type Tick = u64;

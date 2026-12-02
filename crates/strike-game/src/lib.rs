//! Bevy plugins wiring strike-sim to the ECS; server and client app builders.

#[doc(hidden)]
pub use avian3d as _avian3d;
pub use bevy;
pub use strike_sim::TICK_HZ;

/// Versions every build reports (ARCHITECTURE.md §8–9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Versions {
    pub app: &'static str,
    pub protocol: u32,
    /// Gameplay data *schema* number (`strike_data::DATA_VERSION`). Not the join-handshake value: the
    /// handshake compares the data content hash, `strike_data::bundled_hash()`.
    pub data: u32,
    pub sim: u32,
}

impl Versions {
    pub const CURRENT: Self = Self {
        app: env!("CARGO_PKG_VERSION"),
        protocol: strike_net::PROTOCOL_VERSION,
        data: strike_data::DATA_VERSION,
        sim: strike_sim::SIM_VERSION,
    };
}

impl std::fmt::Display for Versions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "app {} | protocol {} | data {} | sim {}",
            self.app, self.protocol, self.data, self.sim
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_display_lists_every_component() {
        let s = Versions::CURRENT.to_string();
        for part in ["app ", "protocol ", "data ", "sim "] {
            assert!(s.contains(part), "{s}");
        }
    }
}

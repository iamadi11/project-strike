//! Versioned network messages, content IDs and PROTOCOL_VERSION.

pub mod handshake;

/// Wire protocol version. v1 rule: exact match required between host and client (ARCHITECTURE.md §8).
pub const PROTOCOL_VERSION: u32 = 1;

//! lightyear setup, replication, prediction, lag compensation, discovery, handshake.
//! The only crate that touches sockets (ARCHITECTURE.md §3).

pub use strike_proto::PROTOCOL_VERSION;

// Proves the pinned lightyear links into the workspace (ADR-0003). Real setup lands in M1-3.
#[doc(hidden)]
pub use lightyear as _lightyear;

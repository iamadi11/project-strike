//! In-process loopback between the simulated server and N simulated clients (contract AC-3).
//!
//! Two impaired [`Link`]s per client: an uplink carrying intents to the server and a downlink carrying
//! snapshots back. No sockets and no threads — the real lightyear transport, replication and the join
//! handshake are exercised by the netsim suite (BACKLOG M4-5); what this models is the authority loop:
//! clients send what they *want*, the server decides what *is*.

use strike_sim::movement::MoveInput;
use strike_sim::{PlayerId, Tick, Vec3};

use crate::impair::{Impairment, Link, LinkStats};

/// Hard cap on simulated clients: a room holds 8 players (PRODUCT.md §1).
pub const MAX_CLIENTS: u8 = 8;

/// What a client is allowed to tell the server.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClientPacket {
    /// One tick of intent. The only packet the server acts on.
    Move { tick: Tick, input: MoveInput },
    /// A client claiming its own position — what a cheating client sends. The server counts it and
    /// discards it; nothing here may ever apply it (AGENTS.md invariant 2).
    ClaimState { tick: Tick, position: Vec3 },
}

/// What the server tells a client: the authoritative state, never a request.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerPacket {
    Snapshot {
        tick: Tick,
        players: Vec<(PlayerId, Vec3)>,
    },
}

/// Impaired loopback for `clients` clients.
#[derive(Debug)]
pub struct Loopback {
    uplinks: Vec<Link<ClientPacket>>,
    downlinks: Vec<Link<ServerPacket>>,
}

impl Loopback {
    /// Both directions of every client's link get the same `impair` and an independent stream of `seed`,
    /// so client 5's packet loss cannot shift client 1's (see [`crate::rng::Rng::stream`]).
    /// `clients` must be `1..=MAX_CLIENTS`; `Scenario::validate` guarantees it.
    pub fn new(clients: u8, impair: Impairment, seed: u64) -> Self {
        assert!(
            (1..=MAX_CLIENTS).contains(&clients),
            "clients must be 1..={MAX_CLIENTS}, got {clients}"
        );
        let n = usize::from(clients);
        Self {
            uplinks: (0..n)
                .map(|i| Link::new(impair, seed, (i as u64) * 2))
                .collect(),
            downlinks: (0..n)
                .map(|i| Link::new(impair, seed, (i as u64) * 2 + 1))
                .collect(),
        }
    }

    /// Number of simulated clients.
    pub fn clients(&self) -> usize {
        self.uplinks.len()
    }

    /// Client `client` offers `packet` to its uplink.
    pub fn client_send(&mut self, client: usize, now_ms: u64, packet: ClientPacket) {
        self.uplinks[client].send(now_ms, packet);
    }

    /// Everything that reached the server by `now_ms`, client by client in index order.
    pub fn server_receive(&mut self, now_ms: u64) -> Vec<(usize, ClientPacket)> {
        let mut received = Vec::new();
        for (client, link) in self.uplinks.iter_mut().enumerate() {
            received.extend(link.deliver(now_ms).into_iter().map(|p| (client, p)));
        }
        received
    }

    /// The server offers `packet` to client `client`'s downlink.
    pub fn server_send(&mut self, client: usize, now_ms: u64, packet: ServerPacket) {
        self.downlinks[client].send(now_ms, packet);
    }

    /// Everything that reached client `client` by `now_ms`.
    pub fn client_receive(&mut self, client: usize, now_ms: u64) -> Vec<ServerPacket> {
        self.downlinks[client].deliver(now_ms)
    }

    /// Per-client uplink statistics, in client order.
    pub fn uplink_stats(&self) -> Vec<LinkStats> {
        self.uplinks.iter().map(Link::stats).collect()
    }

    /// Per-client downlink statistics, in client order.
    pub fn downlink_stats(&self) -> Vec<LinkStats> {
        self.downlinks.iter().map(Link::stats).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intent(tick: Tick) -> ClientPacket {
        ClientPacket::Move {
            tick,
            input: MoveInput {
                wish: [1.0, 0.0],
                ..MoveInput::default()
            },
        }
    }

    // AC-3
    #[test]
    fn clean_loopback_carries_both_directions() {
        let mut net = Loopback::new(MAX_CLIENTS, Impairment::CLEAN, 1);
        assert_eq!(net.clients(), 8);
        for client in 0..net.clients() {
            net.client_send(client, 0, intent(0));
            net.server_send(
                client,
                0,
                ServerPacket::Snapshot {
                    tick: 0,
                    players: vec![(client as PlayerId, Vec3::ZERO)],
                },
            );
        }
        let received = net.server_receive(0);
        assert_eq!(received.len(), 8);
        assert!(
            received
                .iter()
                .enumerate()
                .all(|(i, (client, p))| *client == i && *p == intent(0))
        );
        for client in 0..net.clients() {
            assert_eq!(net.client_receive(client, 0).len(), 1);
        }
        assert!(
            net.uplink_stats()
                .iter()
                .chain(net.downlink_stats().iter())
                .all(|s| s.delivered == 1 && s.is_balanced())
        );
    }

    // AC-2: one client's impairment stream must not depend on how many clients exist.
    #[test]
    fn client_streams_are_independent_of_client_count() {
        let drops = |clients: u8| {
            let impair = Impairment {
                loss_pct: 50.0,
                ..Impairment::CLEAN
            };
            let mut net = Loopback::new(clients, impair, 4242);
            for tick in 0..100 {
                net.client_send(0, tick, intent(tick));
                net.server_receive(tick);
            }
            net.uplink_stats()[0].lost
        };
        assert_eq!(drops(1), drops(8));
    }
}

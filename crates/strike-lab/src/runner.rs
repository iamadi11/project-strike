//! The run loop: N simulated clients, one simulated server, one simulated clock (contract AC-2, AC-3).
//!
//! Each tick every client sends its intent over an impaired uplink; the server applies the intents it has
//! received, steps every player with `strike_sim::movement` and publishes a snapshot. Clients never decide
//! anything: a packet that claims state is counted and dropped (AGENTS.md invariant 2).
//!
//! Only movement runs here. Weapons, damage, hitscan, bots and match rules join the lab with the gameplay
//! suites (BACKLOG M2-1, M3-1, M3-2) — this is the skeleton those suites plug into.
//!
//! Every run carries hostile traffic: each client periodically claims a position and sends an intent stamped
//! with a tick in the far future. Both must be refused. The second one matters because a server that trusted
//! a client's tick would afterwards treat every honest intent as stale and keep moving the player on the
//! attacker's input — so the bundled scenarios assert movement *and* a physical distance bound.

use strike_sim::movement::{self, MoveInput, MoveState, MovementSpec};
use strike_sim::{PlayerId, Tick, Vec3};

use crate::net::{ClientPacket, Loopback, ServerPacket};
use crate::report::{LinkReport, PlayerReport, RunReport, ServerStats};
use crate::rng::Rng;
use crate::scenario::Scenario;

/// Movement values the harness drives players with.
///
/// Literal on purpose: these are not balance data. The real values live in `assets/data/movement.ron` and
/// reach the lab through `strike-game` once the lab runs real matches (BACKLOG M3-2); `strike-lab` may not
/// depend on `strike-data` (tools/ci/check_boundaries.py). Changing them changes no shipped behaviour.
pub const LAB_MOVEMENT: MovementSpec = MovementSpec {
    walk_speed: 4.5,
    sprint_speed: 6.5,
    crouch_speed: 2.0,
    ground_accel: 30.0,
    ground_decel: 20.0,
    gravity: 9.81,
    jump_speed: 5.0,
};

/// Flat open ground at y = 0, as an engine would report it to the rules.
const FLOOR: Option<f32> = Some(0.0);

/// Players spawn on a circle of this radius, facing along it.
const SPAWN_RADIUS_M: f32 = 6.0;

/// How fast a scripted client turns, in radians per tick: a wide arc, so players travel away from spawn.
const TURN_RATE: f32 = 0.004;

/// Every Nth tick a client also sends hostile traffic (a state claim and a future-stamped intent), so every
/// run exercises the authority and validation rules. Prime, so it does not line up with the tick rate.
const CLAIM_EVERY_TICKS: u64 = 97;

/// How far behind the server's own tick an intent may be and still be applied. Beyond this the client's
/// clock is not plausible, so the intent is refused rather than applied late.
const INTENT_ACCEPT_WINDOW_TICKS: u64 = 60;

/// Server-side state of one simulated player.
struct LabPlayer {
    id: PlayerId,
    spawn: Vec3,
    state: MoveState,
    last_input: MoveInput,
    /// Tick of the newest intent applied, so a late or replayed intent cannot overwrite a newer one.
    last_intent: Option<Tick>,
    intents: u64,
    /// What the client saw: snapshots it received and the newest tick among them.
    snapshots_received: u64,
    last_snapshot_tick: Option<Tick>,
}

impl LabPlayer {
    fn spawn(index: usize, clients: usize) -> Self {
        let angle = index as f32 * std::f32::consts::TAU / clients as f32;
        let spawn = Vec3::new(
            SPAWN_RADIUS_M * angle.cos(),
            0.0,
            SPAWN_RADIUS_M * angle.sin(),
        );
        Self {
            id: index as PlayerId,
            spawn,
            state: MoveState {
                position: spawn,
                grounded: true,
                ..MoveState::default()
            },
            last_input: MoveInput::default(),
            last_intent: None,
            intents: 0,
            snapshots_received: 0,
            last_snapshot_tick: None,
        }
    }
}

/// The intent a scripted client sends at `tick`. Deterministic: the arc comes from the client index and
/// the tick, the stance from the client's own seeded stream.
fn scripted_input(rng: &mut Rng, tick: Tick, client: usize, clients: usize) -> MoveInput {
    let phase = client as f32 * std::f32::consts::TAU / clients as f32;
    let angle = phase + tick as f32 * TURN_RATE;
    MoveInput {
        wish: [angle.cos(), angle.sin()],
        sprint: rng.chance(40.0),
        crouch: rng.chance(5.0),
        jump: rng.chance(2.0),
    }
}

/// Records what a client saw. It only counts snapshots — prediction is M4-2 — but counting them means
/// downlink impairment has a visible consequence in the report.
fn record_snapshots(player: &mut LabPlayer, packets: Vec<ServerPacket>) {
    for ServerPacket::Snapshot { tick: seen, .. } in packets {
        player.snapshots_received += 1;
        player.last_snapshot_tick = Some(player.last_snapshot_tick.map_or(seen, |t| t.max(seen)));
    }
}

/// The intent a cheating client sends with a far-future tick: non-finite and oversized wish components,
/// sprint and jump held down. `strike_sim` sanitises the wish; the server must refuse the packet outright.
fn hostile_input() -> MoveInput {
    MoveInput {
        wish: [f32::NAN, 1.0e30],
        sprint: true,
        crouch: false,
        jump: true,
    }
}

fn xyz(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

/// Runs `scenario` to completion and reports what happened. Pure: same scenario, same report.
pub fn run(scenario: &Scenario) -> RunReport {
    let clients = usize::from(scenario.clients);
    let ticks = scenario.ticks();
    let tick_hz = u64::from(scenario.tick_hz);
    let dt = 1.0 / scenario.tick_hz as f32;

    let mut net = Loopback::new(scenario.clients, scenario.network, scenario.seed);
    let mut players: Vec<LabPlayer> = (0..clients).map(|i| LabPlayer::spawn(i, clients)).collect();
    // Client stream salts start above the link salts (2 per client) so no two streams collide.
    let mut client_rngs: Vec<Rng> = (0..clients)
        .map(|i| Rng::stream(scenario.seed, 1_000 + i as u64))
        .collect();
    let mut server = ServerStats {
        ticks,
        ..ServerStats::default()
    };
    let mut work: Vec<u64> = Vec::with_capacity(ticks as usize);

    for tick in 0..ticks {
        // Integer milliseconds, truncated: the impairment clock advances 33, 33, 34 ... at 30 Hz. It is
        // monotonic and deterministic, which is what the links need; the physics step uses the exact
        // `dt = 1 / tick_hz`, so the two clocks differ by under a tick and never drift randomly.
        let now_ms = tick * 1_000 / tick_hz;
        let mut units = 0;

        for (client, rng) in client_rngs.iter_mut().enumerate() {
            let input = scripted_input(rng, tick, client, clients);
            net.client_send(client, now_ms, ClientPacket::Move { tick, input });
            if tick % CLAIM_EVERY_TICKS == 0 {
                // A cheating client claiming it stands far away. The server must not move it there.
                let position = Vec3::new(1.0e6, 0.0, 1.0e6);
                net.client_send(client, now_ms, ClientPacket::ClaimState { tick, position });
                // ... and an intent stamped in the far future, to poison the staleness rule.
                net.client_send(
                    client,
                    now_ms,
                    ClientPacket::Move {
                        tick: Tick::MAX,
                        input: hostile_input(),
                    },
                );
            }
        }

        for (client, packet) in net.server_receive(now_ms) {
            units += 1;
            match packet {
                ClientPacket::Move { tick: sent, input } => {
                    let player = &mut players[client];
                    // The client's own tick is client data: it may not be in the server's future, and a
                    // clock far behind is not plausible either.
                    let plausible = sent <= tick && tick - sent <= INTENT_ACCEPT_WINDOW_TICKS;
                    if !plausible {
                        server.intents_rejected += 1;
                    } else if player.last_intent.is_none_or(|last| sent > last) {
                        player.last_input = input;
                        player.last_intent = Some(sent);
                        player.intents += 1;
                        server.intents_applied += 1;
                    } else {
                        // Already have one this new: a replay, a duplicate or a reordered packet.
                        server.intents_stale += 1;
                    }
                }
                ClientPacket::ClaimState { .. } => server.claims_rejected += 1,
            }
        }

        for player in &mut players {
            player.state =
                movement::step(&player.state, &player.last_input, FLOOR, &LAB_MOVEMENT, dt);
            units += 1;
            if !(player.state.position.is_finite() && player.state.velocity.is_finite()) {
                server.errors += 1;
            }
        }

        let snapshot = ServerPacket::Snapshot {
            tick,
            players: players.iter().map(|p| (p.id, p.state.position)).collect(),
        };
        for (client, player) in players.iter_mut().enumerate() {
            net.server_send(client, now_ms, snapshot.clone());
            server.snapshots_sent += 1;
            units += 1;
            record_snapshots(player, net.client_receive(client, now_ms));
        }

        work.push(units);
    }

    // Let the links drain, so packets still in flight are accounted for instead of vanishing.
    let last_ms = ticks.saturating_sub(1) * 1_000 / tick_hz;
    for extra in 1..=scenario.network.max_delay_ms() {
        let now_ms = last_ms + extra;
        server.packets_late += net.server_receive(now_ms).len() as u64;
        for (client, player) in players.iter_mut().enumerate() {
            record_snapshots(player, net.client_receive(client, now_ms));
        }
    }

    let player_reports = players
        .iter()
        .map(|p| PlayerReport {
            id: p.id,
            spawn: xyz(p.spawn),
            final_position: xyz(p.state.position),
            distance_from_spawn_m: (p.state.position - p.spawn).length(),
            intents_applied: p.intents,
            snapshots_received: p.snapshots_received,
            last_snapshot_tick: p.last_snapshot_tick,
        })
        .collect();
    let links = net
        .uplink_stats()
        .into_iter()
        .enumerate()
        .map(|(i, s)| LinkReport::new(i as u8, "up", s))
        .chain(
            net.downlink_stats()
                .into_iter()
                .enumerate()
                .map(|(i, s)| LinkReport::new(i as u8, "down", s)),
        )
        .collect();

    RunReport::new(
        scenario.clone(),
        server.with_work(&work),
        player_reports,
        links,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::impair::Impairment;
    use crate::scenario::Assertion;

    fn scenario(clients: u8, seed: u64, network: Impairment) -> Scenario {
        Scenario {
            scenario: "runner".to_string(),
            seed,
            clients,
            duration_s: 4,
            tick_hz: strike_sim::TICK_HZ,
            network,
            assert: vec![
                Assertion::NoServerErrors,
                Assertion::NoClaimedStateApplied,
                Assertion::EveryClientMovedAtLeast(1.0),
            ],
        }
    }

    // AC-2
    #[test]
    fn same_scenario_and_seed_give_byte_identical_reports() {
        let lossy = Impairment {
            latency_ms: 80,
            jitter_ms: 20,
            loss_pct: 5.0,
            duplicate_pct: 2.0,
            reorder_pct: 5.0,
        };
        let scenario = scenario(8, 1234, lossy);
        let first = run(&scenario);
        let second = run(&scenario);
        assert_eq!(first.to_json(), second.to_json());
        assert!(first.passed(), "{:?}", first.failures());
    }

    // AC-2
    #[test]
    fn a_different_seed_changes_the_run() {
        let a = run(&scenario(4, 1, Impairment::CLEAN));
        let b = run(&scenario(4, 2, Impairment::CLEAN));
        assert_ne!(a.to_json(), b.to_json());
        // Same rules, so the shape of the run is unchanged — only the decisions inside it.
        assert_eq!(a.server.ticks, b.server.ticks);
        assert_eq!(a.server.intents_applied, b.server.intents_applied);
    }

    /// Claim ticks of a run: every CLAIM_EVERY_TICKS-th tick, per client.
    fn hostile_packets(scenario: &Scenario) -> u64 {
        let ticks = scenario.ticks();
        ticks.div_ceil(CLAIM_EVERY_TICKS) * u64::from(scenario.clients)
    }

    // AC-3: the hostile traffic must be present (so the rejection paths are exercised) and refused.
    #[test]
    fn claimed_state_and_future_intents_are_rejected_and_never_applied() {
        let scenario = scenario(2, 7, Impairment::CLEAN);
        let report = run(&scenario);
        let expected = hostile_packets(&scenario);
        assert!(expected > 0, "the run sent no hostile traffic");
        assert_eq!(report.server.claims_rejected, expected);
        assert_eq!(report.server.intents_rejected, expected);
        assert_eq!(report.server.claims_applied, 0);
        assert!(report.passed(), "{:?}", report.failures());
    }

    // AC-3: the real guard against a leaked claim or a poisoned staleness rule — no player may end up
    // further from its spawn than the movement rules could carry it, whatever a client claimed.
    #[test]
    fn no_player_moves_further_than_the_rules_allow() {
        for (clients, seed) in [(1u8, 3u64), (4, 7), (8, 1234)] {
            let scenario = scenario(clients, seed, Impairment::CLEAN);
            let reach = LAB_MOVEMENT.sprint_speed * scenario.duration_s as f32;
            let report = run(&scenario);
            for player in &report.players {
                assert!(
                    player.distance_from_spawn_m <= reach + 0.01,
                    "player {} travelled {} m, the rules allow {reach} m at most ({:?})",
                    player.id,
                    player.distance_from_spawn_m,
                    player.final_position
                );
                // A poisoned staleness rule would freeze the player on the hostile input instead.
                assert!(
                    player.distance_from_spawn_m > 1.0,
                    "player {} never moved",
                    player.id
                );
                assert_eq!(player.intents_applied, scenario.ticks());
            }
        }
    }

    // AC-2: one client's results must not depend on how many other clients are in the run.
    #[test]
    fn a_clients_own_link_is_unchanged_by_the_client_count() {
        let impair = Impairment {
            latency_ms: 40,
            jitter_ms: 10,
            loss_pct: 8.0,
            duplicate_pct: 3.0,
            reorder_pct: 5.0,
        };
        let one = run(&scenario(1, 2024, impair));
        let eight = run(&scenario(8, 2024, impair));
        let uplink = |r: &crate::report::RunReport| {
            *r.links
                .iter()
                .find(|l| l.client == 0 && l.direction == "up")
                .expect("client 0 uplink")
        };
        assert_eq!(uplink(&one).stats, uplink(&eight).stats);
        assert_eq!(
            one.players[0].intents_applied,
            eight.players[0].intents_applied
        );
    }

    // The harness must drive a spec the rules accept, and must not quietly drift from the shipped data.
    #[test]
    fn lab_movement_is_valid_and_matches_the_bundled_data() {
        assert_eq!(LAB_MOVEMENT.validate(), Ok(()));
        // strike-lab may not depend on strike-data (crate boundaries), so compare against the file's text.
        // If a balance change edits movement.ron, this test fails and the lab values must be updated with it.
        let bundled = include_str!("../../../assets/data/movement.ron");
        for (field, value) in [
            ("walk_speed", LAB_MOVEMENT.walk_speed),
            ("sprint_speed", LAB_MOVEMENT.sprint_speed),
            ("crouch_speed", LAB_MOVEMENT.crouch_speed),
            ("ground_accel", LAB_MOVEMENT.ground_accel),
            ("ground_decel", LAB_MOVEMENT.ground_decel),
            ("gravity", LAB_MOVEMENT.gravity),
            ("jump_speed", LAB_MOVEMENT.jump_speed),
        ] {
            let needle = format!("{field}: {value:?},");
            assert!(
                bundled.contains(&needle),
                "assets/data/movement.ron has no `{needle}` — LAB_MOVEMENT has drifted from the data"
            );
        }
    }

    // AC-3
    #[test]
    fn runs_scale_from_one_to_eight_clients() {
        for clients in 1..=8u8 {
            let scenario = scenario(clients, 11, Impairment::CLEAN);
            let report = run(&scenario);
            let n = u64::from(clients);
            assert_eq!(report.players.len(), usize::from(clients));
            assert_eq!(report.links.len(), usize::from(clients) * 2);
            // Clean links deliver within the tick they were sent in, so every honest intent is applied and
            // every snapshot is seen.
            assert_eq!(report.server.intents_applied, scenario.ticks() * n);
            assert_eq!(report.server.snapshots_sent, scenario.ticks() * n);
            assert_eq!(report.server.intents_rejected, hostile_packets(&scenario));
            assert_eq!(report.server.intents_stale, 0);
            assert_eq!(report.server.packets_late, 0);
            for player in &report.players {
                assert_eq!(player.snapshots_received, scenario.ticks());
                assert_eq!(player.last_snapshot_tick, Some(scenario.ticks() - 1));
            }
            assert!(report.passed(), "{clients}: {:?}", report.failures());
        }
    }

    // AC-4, AC-5: a lossy run still completes, and the report shows the loss instead of hiding it.
    #[test]
    fn a_lossy_run_completes_and_reports_the_loss() {
        let lossy = Impairment {
            latency_ms: 50,
            jitter_ms: 25,
            loss_pct: 10.0,
            ..Impairment::CLEAN
        };
        let report = run(&scenario(8, 99, lossy));
        assert!(report.server.intents_applied < report.server.ticks * 8);
        assert!(report.server.packets_late > 0, "latency left nothing late");
        // Downlink loss must show up as clients seeing fewer snapshots than the server sent.
        let seen: u64 = report.players.iter().map(|p| p.snapshots_received).sum();
        assert!(
            seen < report.server.snapshots_sent,
            "downlink loss had no effect"
        );
        assert!(report.links.iter().all(|l| l.stats.is_balanced()));
        let worst = report
            .links
            .iter()
            .map(|l| l.delivered_pct)
            .fold(100.0, f64::min);
        assert!((80.0..95.0).contains(&worst), "worst link {worst}%");
        assert!(report.links.iter().all(|l| l.stats.delay_max_ms <= 75));
        assert!(report.passed(), "{:?}", report.failures());
    }
}

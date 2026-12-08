//! Deterministic network impairment on an in-process link (contract AC-4).
//!
//! A [`Link`] is a one-way pipe between a simulated client and the server. Packets handed to [`Link::send`]
//! are held in a queue and handed back by [`Link::deliver`] once the simulated clock reaches their delivery
//! time, so latency, jitter, loss, duplication and reordering are modelled without a socket, a thread or a
//! real clock. Everything a link decides comes from its seeded [`Rng`], so a run is reproducible.
//!
//! The measured statistics in [`LinkStats`] are what the report publishes: the configuration is the cause,
//! the statistics are the evidence. Read them with two caveats, both deliberate:
//! - `duplicated` is a share of the packets loss let through, not of everything sent.
//! - `out_of_order` is the *consequence* of reordering, and jitter causes it too. The direct measurement of
//!   `reorder_pct` is `shoved`.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::rng::Rng;

/// Upper bound on configured delay, so a scenario typo cannot park every packet past the run's end.
pub const MAX_DELAY_MS: u32 = 10_000;

/// Impairment applied to one link, as written in a scenario's `network` field.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Impairment {
    /// Base one-way delay in milliseconds.
    pub latency_ms: u32,
    /// Extra delay drawn uniformly from `0..=jitter_ms` per packet.
    pub jitter_ms: u32,
    /// Percentage of packets dropped on send.
    pub loss_pct: f32,
    /// Percentage of packets delivered twice. Applied after loss: a dropped packet cannot be duplicated,
    /// so the duplicate count is this share of `sent - lost`.
    pub duplicate_pct: f32,
    /// Percentage of packets held back by an extra random window, so later packets can overtake them.
    /// Counted as `shoved`; whether a shove actually reorders the stream depends on the send pattern.
    pub reorder_pct: f32,
}

/// Why an [`Impairment`] was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpairmentError {
    /// `latency_ms + jitter_ms` exceeds [`MAX_DELAY_MS`].
    DelayTooLarge,
    /// A percentage is not finite or outside `0..=100`.
    Percentage(&'static str),
}

impl fmt::Display for ImpairmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DelayTooLarge => write!(f, "latency_ms + jitter_ms must be <= {MAX_DELAY_MS}"),
            Self::Percentage(field) => write!(f, "{field} must be a percentage in 0..=100"),
        }
    }
}

impl Impairment {
    /// A perfect link: no delay, no loss, no duplication, no reordering.
    pub const CLEAN: Self = Self {
        latency_ms: 0,
        jitter_ms: 0,
        loss_pct: 0.0,
        duplicate_pct: 0.0,
        reorder_pct: 0.0,
    };

    /// Rejects values a link cannot honour. Scenario loading must call this.
    pub fn validate(&self) -> Result<(), ImpairmentError> {
        if u64::from(self.latency_ms) + u64::from(self.jitter_ms) > u64::from(MAX_DELAY_MS) {
            return Err(ImpairmentError::DelayTooLarge);
        }
        for (name, value) in [
            ("loss_pct", self.loss_pct),
            ("duplicate_pct", self.duplicate_pct),
            ("reorder_pct", self.reorder_pct),
        ] {
            if !value.is_finite() || !(0.0..=100.0).contains(&value) {
                return Err(ImpairmentError::Percentage(name));
            }
        }
        Ok(())
    }

    /// Largest delay this configuration can produce, in milliseconds (a reordering shove included).
    pub fn max_delay_ms(&self) -> u64 {
        let base = u64::from(self.latency_ms) + u64::from(self.jitter_ms);
        if self.reorder_pct > 0.0 {
            base * 2 + 1
        } else {
            base
        }
    }
}

/// What a link did, measured at its ends. `sent` counts packets handed to [`Link::send`]; `duplicated`
/// counts the extra copies the link created, so `delivered + lost + in_flight == sent + duplicated`
/// always holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct LinkStats {
    pub sent: u64,
    pub duplicated: u64,
    pub lost: u64,
    pub delivered: u64,
    /// Packets given an extra reordering delay. This is where `reorder_pct` is directly measurable.
    pub shoved: u64,
    /// Deliveries that arrived after a packet sent later — caused by a reordering shove or by jitter.
    pub out_of_order: u64,
    /// Packets still queued when the run ended (never delivered).
    pub in_flight: u64,
    pub delay_min_ms: u64,
    pub delay_max_ms: u64,
    /// Total delay of delivered packets; divided by `delivered` for the mean.
    pub delay_sum_ms: u64,
}

impl LinkStats {
    /// Mean one-way delay of delivered packets in milliseconds; `0.0` if nothing was delivered.
    pub fn mean_delay_ms(&self) -> f64 {
        if self.delivered == 0 {
            0.0
        } else {
            self.delay_sum_ms as f64 / self.delivered as f64
        }
    }

    /// Percentage of packets (duplicates included) that reached the far end.
    pub fn delivered_pct(&self) -> f64 {
        let offered = self.sent + self.duplicated;
        if offered == 0 {
            100.0
        } else {
            self.delivered as f64 * 100.0 / offered as f64
        }
    }

    /// Percentage of packets that were given a reordering shove (the direct measurement of
    /// `Impairment::reorder_pct`); `0.0` if nothing was sent.
    pub fn shoved_pct(&self) -> f64 {
        let offered = self.sent - self.lost + self.duplicated;
        if offered == 0 {
            0.0
        } else {
            self.shoved as f64 * 100.0 / offered as f64
        }
    }

    /// Percentage of sent packets the link dropped (the direct measurement of `Impairment::loss_pct`).
    pub fn loss_pct(&self) -> f64 {
        if self.sent == 0 {
            0.0
        } else {
            self.lost as f64 * 100.0 / self.sent as f64
        }
    }

    /// Accounting identity: nothing appears or disappears inside a link.
    pub fn is_balanced(&self) -> bool {
        self.delivered + self.lost + self.in_flight == self.sent + self.duplicated
    }
}

/// A packet waiting for its delivery time.
#[derive(Debug, Clone)]
struct InFlight<T> {
    deliver_at_ms: u64,
    sent_at_ms: u64,
    /// Send order, used to detect out-of-order delivery.
    seq: u64,
    /// Queue order, so equal delivery times are broken deterministically (duplicates share a `seq`).
    id: u64,
    payload: T,
}

/// One seeded stream per decision kind. Separate streams mean that changing one impairment parameter does
/// not re-roll the others, so two runs that differ only in `loss_pct` stay comparable.
#[derive(Debug)]
struct Streams {
    loss: Rng,
    duplicate: Rng,
    jitter: Rng,
    reorder: Rng,
}

impl Streams {
    fn new(seed: u64, salt: u64) -> Self {
        // `salt * 16 + kind` is injective for four kinds, so no two streams of a run coincide.
        let kind = |k: u64| Rng::stream(seed, salt.wrapping_mul(16).wrapping_add(k));
        Self {
            loss: kind(0),
            duplicate: kind(1),
            jitter: kind(2),
            reorder: kind(3),
        }
    }
}

/// One-way in-process link with impairment. Clock values are the harness's simulated milliseconds.
#[derive(Debug)]
pub struct Link<T> {
    impair: Impairment,
    rng: Streams,
    queue: Vec<InFlight<T>>,
    stats: LinkStats,
    next_seq: u64,
    next_id: u64,
    highest_delivered_seq: Option<u64>,
}

impl<T: Clone> Link<T> {
    /// A link applying `impair`, with its own stream of `seed` (see [`Rng::stream`]).
    /// `impair` must have passed [`Impairment::validate`].
    pub fn new(impair: Impairment, seed: u64, salt: u64) -> Self {
        Self {
            impair,
            rng: Streams::new(seed, salt),
            queue: Vec::new(),
            stats: LinkStats::default(),
            next_seq: 0,
            next_id: 0,
            highest_delivered_seq: None,
        }
    }

    /// Statistics so far, with `in_flight` up to date.
    pub fn stats(&self) -> LinkStats {
        LinkStats {
            in_flight: self.queue.len() as u64,
            ..self.stats
        }
    }

    /// Offers `payload` to the link at `now_ms`. It may be dropped, delayed, duplicated or shoved.
    pub fn send(&mut self, now_ms: u64, payload: T) {
        self.stats.sent += 1;
        let seq = self.next_seq;
        self.next_seq += 1;
        if self.rng.loss.chance(self.impair.loss_pct) {
            self.stats.lost += 1;
            return;
        }
        self.enqueue(now_ms, seq, payload.clone());
        if self.rng.duplicate.chance(self.impair.duplicate_pct) {
            self.stats.duplicated += 1;
            self.enqueue(now_ms, seq, payload);
        }
    }

    fn enqueue(&mut self, now_ms: u64, seq: u64, payload: T) {
        let jitter = u64::from(
            self.rng
                .jitter
                .below(self.impair.jitter_ms.saturating_add(1)),
        );
        let mut delay = u64::from(self.impair.latency_ms) + jitter;
        if self.rng.reorder.chance(self.impair.reorder_pct) {
            self.stats.shoved += 1;
            // Held back by a random extra window (1..=latency+jitter+1 ms). Random, not constant: an equal
            // shove on every packet would delay the whole stream and keep it in order.
            delay += 1 + u64::from(
                self.rng
                    .reorder
                    .below(self.impair.latency_ms + self.impair.jitter_ms + 1),
            );
        }
        let id = self.next_id;
        self.next_id += 1;
        self.queue.push(InFlight {
            deliver_at_ms: now_ms + delay,
            sent_at_ms: now_ms,
            seq,
            id,
            payload,
        });
    }

    /// Every packet whose delivery time has come, oldest first (ties by queue order).
    pub fn deliver(&mut self, now_ms: u64) -> Vec<T> {
        let (mut due, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.queue)
            .into_iter()
            .partition(|p| p.deliver_at_ms <= now_ms);
        self.queue = keep;
        due.sort_by_key(|p| (p.deliver_at_ms, p.id));
        due.into_iter()
            .map(|p| {
                let delay = p.deliver_at_ms - p.sent_at_ms;
                self.stats.delivered += 1;
                self.stats.delay_sum_ms += delay;
                self.stats.delay_max_ms = self.stats.delay_max_ms.max(delay);
                if self.stats.delivered == 1 {
                    self.stats.delay_min_ms = delay;
                } else {
                    self.stats.delay_min_ms = self.stats.delay_min_ms.min(delay);
                }
                match self.highest_delivered_seq {
                    Some(highest) if p.seq < highest => self.stats.out_of_order += 1,
                    _ => self.highest_delivered_seq = Some(p.seq),
                }
                p.payload
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn clean() -> Link<u32> {
        Link::new(Impairment::CLEAN, 1, 0)
    }

    // AC-1
    #[test]
    fn invalid_impairments_are_rejected() {
        use ImpairmentError::*;
        let cases = [
            (
                Impairment {
                    latency_ms: MAX_DELAY_MS,
                    jitter_ms: 1,
                    ..Impairment::CLEAN
                },
                DelayTooLarge,
            ),
            (
                Impairment {
                    loss_pct: 100.1,
                    ..Impairment::CLEAN
                },
                Percentage("loss_pct"),
            ),
            (
                Impairment {
                    loss_pct: f32::NAN,
                    ..Impairment::CLEAN
                },
                Percentage("loss_pct"),
            ),
            (
                Impairment {
                    duplicate_pct: -0.5,
                    ..Impairment::CLEAN
                },
                Percentage("duplicate_pct"),
            ),
            (
                Impairment {
                    reorder_pct: f32::INFINITY,
                    ..Impairment::CLEAN
                },
                Percentage("reorder_pct"),
            ),
        ];
        for (impair, err) in cases {
            assert_eq!(impair.validate(), Err(err), "{impair:?}");
        }
        assert_eq!(Impairment::CLEAN.validate(), Ok(()));
        assert_eq!(
            Impairment {
                latency_ms: 80,
                jitter_ms: 20,
                loss_pct: 100.0,
                duplicate_pct: 0.0,
                reorder_pct: 2.5,
            }
            .validate(),
            Ok(())
        );
    }

    // AC-4
    #[test]
    fn clean_link_delivers_once_in_order() {
        let mut link = clean();
        for (tick, payload) in (0..50u32).enumerate() {
            link.send(tick as u64, payload);
            assert_eq!(link.deliver(tick as u64), vec![payload]);
        }
        let stats = link.stats();
        assert_eq!(stats.sent, 50);
        assert_eq!(stats.delivered, 50);
        assert_eq!(
            (stats.lost, stats.duplicated, stats.out_of_order),
            (0, 0, 0)
        );
        assert_eq!((stats.delay_min_ms, stats.delay_max_ms), (0, 0));
        assert_eq!(stats.delivered_pct(), 100.0);
        assert!(stats.is_balanced());
    }

    // AC-4: a packet is never delivered before its latency has passed.
    #[test]
    fn latency_holds_packets_back() {
        let mut link: Link<u32> = Link::new(
            Impairment {
                latency_ms: 100,
                ..Impairment::CLEAN
            },
            1,
            0,
        );
        link.send(0, 7);
        for now in 0..100 {
            assert!(link.deliver(now).is_empty(), "delivered at {now} ms");
        }
        assert_eq!(link.deliver(100), vec![7]);
        assert_eq!(link.stats().delay_min_ms, 100);
    }

    // AC-4
    #[test]
    fn loss_and_duplication_match_config() {
        let lossy = Impairment {
            loss_pct: 25.0,
            duplicate_pct: 10.0,
            ..Impairment::CLEAN
        };
        let mut link: Link<u32> = Link::new(lossy, 4242, 0);
        for i in 0..10_000 {
            link.send(i.into(), i);
            link.deliver(i.into());
        }
        let stats = link.stats();
        assert!(stats.is_balanced());
        let loss_pct = stats.loss_pct();
        // Duplication applies to the packets loss let through (see `Impairment::duplicate_pct`).
        let survivors = stats.sent - stats.lost;
        let dup_pct = stats.duplicated as f64 * 100.0 / survivors as f64;
        // Tolerance 1 pp: with n = 10 000 at p = 0.25, sigma = 0.43 pp (2.3 sigma); for duplication,
        // n ~ 7 500 at p = 0.10, sigma = 0.35 pp (2.9 sigma). Deterministic for these seeds — if the model
        // or the RNG changes, recompute the expected values, never widen the tolerance.
        for seed in [4242u64, 7, 99] {
            let mut link: Link<u32> = Link::new(lossy, seed, 0);
            for i in 0..10_000 {
                link.send(i.into(), i);
                link.deliver(i.into());
            }
            let s = link.stats();
            assert!(
                (s.loss_pct() - 25.0).abs() < 1.0,
                "seed {seed}: loss {}",
                s.loss_pct()
            );
            let dup = s.duplicated as f64 * 100.0 / (s.sent - s.lost) as f64;
            assert!((dup - 10.0).abs() < 1.0, "seed {seed}: duplicates {dup}");
        }
        assert!((loss_pct - 25.0).abs() < 1.0, "loss {loss_pct}");
        assert!((dup_pct - 10.0).abs() < 1.0, "duplicates {dup_pct}");
        assert_eq!(stats.delivered, stats.sent - stats.lost + stats.duplicated);
    }

    // AC-4: every packet shoved, so each one is overtaken by its successors.
    #[test]
    fn reordering_shows_up_as_out_of_order_deliveries() {
        let mut link: Link<u32> = Link::new(
            Impairment {
                latency_ms: 10,
                reorder_pct: 100.0,
                ..Impairment::CLEAN
            },
            9,
            0,
        );
        for i in 0..20u32 {
            link.send(u64::from(i), i);
        }
        let mut delivered = Vec::new();
        for now in 0..200 {
            delivered.extend(link.deliver(now));
        }
        assert_eq!(delivered.len(), 20);
        let stats = link.stats();
        assert!(stats.out_of_order > 0, "{stats:?}");
        assert!(stats.delay_max_ms <= link.impair.max_delay_ms());
        // Without the shove the same traffic is in order.
        let mut ordered: Link<u32> = Link::new(
            Impairment {
                latency_ms: 10,
                ..Impairment::CLEAN
            },
            9,
            0,
        );
        let mut seen = Vec::new();
        for i in 0..20u32 {
            ordered.send(u64::from(i), i);
            seen.extend(ordered.deliver(u64::from(i)));
        }
        for now in 20..40 {
            seen.extend(ordered.deliver(now));
        }
        assert_eq!(seen, (0..20).collect::<Vec<u32>>());
        assert_eq!(ordered.stats().out_of_order, 0);
    }

    // AC-4: the shove rate must follow `reorder_pct`, not merely be non-zero. Jitter is off, so a packet
    // delayed beyond the latency is exactly a shoved one.
    #[test]
    fn shove_rate_matches_reorder_pct() {
        for configured in [5.0f32, 20.0, 60.0] {
            let impair = Impairment {
                latency_ms: 20,
                reorder_pct: configured,
                ..Impairment::CLEAN
            };
            let mut link: Link<u32> = Link::new(impair, 31, 0);
            for i in 0..10_000u32 {
                link.send(u64::from(i), i);
            }
            let mut delivered = 0;
            for now in 0..10_000 + impair.max_delay_ms() + 1 {
                delivered += link.deliver(now).len();
            }
            let stats = link.stats();
            assert_eq!(delivered, 10_000, "every packet must arrive");
            // n = 10 000: 1.5 pp is >= 3 sigma for every rate here (max sigma 0.49 pp at p = 0.6).
            let measured = stats.shoved_pct();
            assert!(
                (measured - f64::from(configured)).abs() < 1.5,
                "configured {configured}%, measured {measured}%"
            );
            assert!(stats.delay_min_ms == 20 || configured >= 100.0);
            assert!(stats.delay_max_ms > 20, "no shove lengthened a delay");
        }
        // A clean link shoves nothing.
        let mut pristine = clean();
        pristine.send(0, 1);
        pristine.deliver(0);
        assert_eq!(pristine.stats().shoved, 0);
    }

    // AC-4
    #[test]
    fn delay_stays_within_latency_plus_jitter() {
        let impair = Impairment {
            latency_ms: 60,
            jitter_ms: 30,
            ..Impairment::CLEAN
        };
        let mut link: Link<u32> = Link::new(impair, 77, 3);
        for i in 0..2_000u32 {
            link.send(u64::from(i), i);
            link.deliver(u64::from(i));
        }
        for now in 2_000..2_200 {
            link.deliver(now);
        }
        let stats = link.stats();
        assert!(stats.delay_min_ms >= 60, "{stats:?}");
        assert!(stats.delay_max_ms <= 90, "{stats:?}");
        assert!(
            stats.delay_max_ms > stats.delay_min_ms,
            "jitter never varied"
        );
        let mean = stats.mean_delay_ms();
        assert!((mean - 75.0).abs() < 1.5, "mean {mean}");
    }

    proptest! {
        // AC-4: whatever the configuration, a link neither invents nor swallows packets.
        #[test]
        fn prop_delivery_accounting_is_exact(
            latency_ms in 0u32..200,
            jitter_ms in 0u32..50,
            loss_pct in 0.0f32..100.0,
            duplicate_pct in 0.0f32..100.0,
            reorder_pct in 0.0f32..100.0,
            seed: u64,
            packets in 1usize..200,
        ) {
            let impair = Impairment { latency_ms, jitter_ms, loss_pct, duplicate_pct, reorder_pct };
            let mut link: Link<usize> = Link::new(impair, seed, 0);
            let mut delivered = 0;
            for i in 0..packets {
                link.send(i as u64, i);
                delivered += link.deliver(i as u64).len();
            }
            // Drain well past the longest possible delay.
            for now in packets as u64..packets as u64 + impair.max_delay_ms() + 1 {
                delivered += link.deliver(now).len();
            }
            let stats = link.stats();
            prop_assert_eq!(stats.in_flight, 0);
            prop_assert_eq!(stats.delivered, delivered as u64);
            prop_assert_eq!(stats.sent, packets as u64);
            prop_assert!(stats.is_balanced());
            prop_assert!(stats.shoved <= stats.delivered + stats.in_flight);
            prop_assert!(stats.delay_max_ms <= impair.max_delay_ms());
        }

        // AC-2
        #[test]
        fn prop_same_seed_same_decisions(seed: u64, latency_ms in 0u32..100, loss_pct in 0.0f32..100.0) {
            let impair = Impairment { latency_ms, loss_pct, jitter_ms: 7, ..Impairment::CLEAN };
            let run = || {
                let mut link: Link<u32> = Link::new(impair, seed, 2);
                let mut out = Vec::new();
                for i in 0..100u32 {
                    link.send(u64::from(i), i);
                    out.push((i, link.deliver(u64::from(i))));
                }
                (out, link.stats())
            };
            prop_assert_eq!(run(), run());
        }
    }
}

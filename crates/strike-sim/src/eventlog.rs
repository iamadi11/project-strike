//! Canonical server decision log — the artifact Spike C compares across hosts (BACKLOG M1-4).
//!
//! Two stream kinds share one container:
//!
//! * [`StreamKind::Decisions`] — the ordered record of every server-authoritative decision. **No field is a
//!   float.** Continuous quantities are quantized to integers by the caller at the moment the decision is
//!   taken, so the stream can be compared for byte-identity without any tolerance.
//! * [`StreamKind::StateTrace`] — periodic position/velocity/aim as raw IEEE bit patterns
//!   (`f32::to_bits`). Diagnostic only; never an equality requirement.
//!
//! # Why this encoding is reproducible
//!
//! Every field is a fixed-width integer, a bool, or a length-prefixed byte string. Integers are written
//! explicitly little-endian, so host endianness is irrelevant. There is no struct layout or padding in the
//! bytes, no `#[derive(Serialize)]` whose field order could shift with a dependency bump, no map iteration,
//! and no process-seeded hasher. No float is ever *formatted*: the decision stream has none, and the state
//! trace stores `to_bits`. The digest is FNV-1a-64 over length-prefixed parts, the same construction as
//! `strike_data::data_hash`, hand-rolled for the same reason — the bytes must depend on this schema alone,
//! not on a dependency's version.
//!
//! # Which comparisons are unconditional
//!
//! "No field is a float" is not the same as "no value is float-derived". The split (ADR-0015):
//!
//! * **P0, unconditional on every host:** the header, the intent records (`IntentAccepted`,
//!   `IntentRejected`, `StateClaimRejected` — their payloads come straight from the fixed-point input
//!   recording), and `ShotGated`.
//! * **P1, conditional on the determinism conditions:** `ShotFired` (`origin_mm`, `dir_q` are quantized from
//!   the simulated f32 state), `HitscanHit`/`HitscanMiss` (*whether* a hit happened is an f32 comparison, and
//!   `distance_mm` is quantized from one), the footer's `min_margin_q` (the quantized minimum relative margin
//!   over the run's float comparisons), and therefore `record_count`, the body as a whole and the digest.
//!   `rng_draws` is P0 while no rule draws randomness conditionally on a float (true at M1).
//!
//! A comparison tool that wants the unconditional check compares the P0 records and header field-wise; a
//! digest or whole-body difference is a P1 finding, to be read against the run's margin.
//!
//! # Byte layout (schema 1)
//!
//! All integers little-endian. Offsets are from the start of the container.
//!
//! | Offset | Width | Field |
//! |---|---|---|
//! | 0 | 8 | magic `STRK-LOG` |
//! | 8 | 2 | `LOG_SCHEMA_VERSION` (u16) |
//! | 10 | 1 | stream kind: 0 decisions, 1 state trace |
//! | 11 | 1 | reserved, must be 0 |
//! | 12 | 4 | `sim_version` (u32) |
//! | 16 | 4 | `protocol_version` (u32) |
//! | 20 | 8 | `data_hash` (u64) |
//! | 28 | 4 | `tick_hz` (u32) |
//! | 32 | 8 | `seed` (u64) |
//! | 40 | 8 | `recording_digest` (u64) |
//! | 48 | 4 | `tick_count` (u32) |
//! | 52 | 4 | `trace_stride` (u32): 0 for decisions, ≥ 1 for a state trace |
//! | 56 | 1 | roster length `n`, 1..=8 |
//! | 57 | 5·n | roster, ascending: `id` (u32), `team` (u8) |
//! | … | 1 + len | scenario name: length (u8, 1..=64), then `[a-z0-9_-]` bytes |
//! | … | … | body: records or samples |
//! | … | 4 | footer magic `ENDL` |
//! | … | 8 | `record_count` (u64) |
//! | … | 8 | `rng_draws` (u64) |
//! | … | 4 | `min_margin_q` (u32): `0..=2^24`, or `u32::MAX` for none |
//! | end−8 | 8 | digest (u64) |
//!
//! A decision record is `kind` (u8), `tick` (u32), `player` (u32), then the payload for its kind:
//!
//! | Kind | Record | Payload |
//! |---|---|---|
//! | 0 | `IntentAccepted` | `intent_tick` u32, `wish_x` i16, `wish_z` i16, `flags` u8 |
//! | 1 | `IntentRejected` | `intent_tick` u32, reason u8 |
//! | 2 | `StateClaimRejected` | reason u8 |
//! | 3 | `ShotFired` | `weapon` u16, `seq` u32, `origin_mm` 3×i32, `dir_q` 3×i16 |
//! | 4 | `ShotGated` | `weapon` u16, reason u8 |
//! | 5 | `HitscanHit` | `target` u32, `zone` u8 (0 head, 1 body, 2 limb), `distance_mm` u32, `hitbox_index` u16 |
//! | 6 | `HitscanMiss` | — |
//! | 7..=9 | reserved | rejected by a schema-1 reader |
//!
//! Reject reasons: 0 intent from future, 1 too old, 2 stale, 3 malformed, 4 claimed state, 5 fire gate
//! closed, 6 unknown weapon. A state sample is `tick` (u32), `player` (u32), nine `f32::to_bits` words.
//!
//! The digest is **not** plain FNV-1a over the bytes. It is FNV-1a-64 (offset `0xcbf29ce484222325`, prime
//! `0x100000001b3`) over three parts — header, body, footer up to the digest — each preceded by its length
//! as a little-endian u64 ([`digest_of`]).

use crate::{PlayerId, Tick};

/// Container magic for a decision log or state trace.
pub const MAGIC: [u8; 8] = *b"STRK-LOG";
/// Footer magic, so a truncated body cannot be mistaken for a complete log.
pub const FOOTER_MAGIC: [u8; 4] = *b"ENDL";
/// Schema version of the container. Bump on any layout change (AGENTS.md invariant 6).
pub const LOG_SCHEMA_VERSION: u16 = 1;

/// Largest player roster a match may have (`docs/PRODUCT.md`: rooms of up to 8).
pub const MAX_PLAYERS: usize = 8;
/// Longest scenario name the header can carry.
pub const MAX_NAME_LEN: usize = 64;

/// `min_margin_q` when the run took no decision that rested on a float comparison. Outside the range of a
/// quantized margin, which is `0..=`[`MARGIN_SCALE`], so "no comparison" and "a full margin" stay distinct.
pub const MARGIN_NONE: u32 = u32::MAX;

/// A relative margin of 1.0 quantizes to this. `2^24` is the largest power of two an f32 represents
/// exactly, so the multiply in [`LogBuilder::note_margin`] is exact and the cast cannot saturate — using
/// the full `u32` range here would round `1.0 * (u32::MAX - 1)` up and clamp every large margin to one
/// value.
pub const MARGIN_SCALE: u32 = 1 << 24;

/// Footer magic + `record_count` + `rng_draws` + `min_margin_q`, before the 8-byte digest. Fixed width, so
/// decoding splits the footer off the end rather than scanning the body for its magic.
const FOOTER_PREFIX_LEN: usize = FOOTER_MAGIC.len() + 8 + 8 + 4;

/// Hit zones a `HitscanHit` may carry: `crate::hitscan::Zone` discriminants 0 head, 1 body, 2 limb.
pub const ZONE_COUNT: u8 = 3;

/// Smallest decision record: kind + tick + player, with an empty payload (`HitscanMiss`).
const MIN_RECORD_LEN: usize = 1 + 4 + 4;
/// A state sample: tick + player + nine words.
const SAMPLE_LEN: usize = 4 + 4 + 9 * 4;

pub(crate) const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

pub(crate) fn fnv1a(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

/// FNV-1a-64 over length-prefixed parts — `strike_data::data_hash`'s construction, so a part boundary
/// cannot be moved without changing the digest.
pub fn digest_of(parts: &[&[u8]]) -> u64 {
    let mut h = FNV_OFFSET;
    for part in parts {
        h = fnv1a(h, &(part.len() as u64).to_le_bytes());
        h = fnv1a(h, part);
    }
    h
}

/// Which stream a container holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    /// Server-authoritative decisions. Float-free.
    Decisions,
    /// Periodic raw state bits. Diagnostic only.
    StateTrace,
}

impl StreamKind {
    const fn code(self) -> u8 {
        match self {
            Self::Decisions => 0,
            Self::StateTrace => 1,
        }
    }

    const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Decisions),
            1 => Some(Self::StateTrace),
            _ => None,
        }
    }
}

/// One roster entry. Rosters are ascending by `id` with no duplicates, so iteration order is schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSlot {
    /// Identity within the match.
    pub id: PlayerId,
    /// Team number (0 for a free-for-all).
    pub team: u8,
}

/// Everything a reader needs to know a log is comparable with another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogHeader {
    /// Which stream follows the header.
    pub stream_kind: StreamKind,
    /// `crate::SIM_VERSION` of the build that wrote this.
    pub sim_version: u32,
    /// `strike_proto::PROTOCOL_VERSION`, supplied by the caller — `strike-sim` may not depend on
    /// `strike-proto` (`tools/ci/check_boundaries.py`), so the value is passed in, not imported.
    pub protocol_version: u32,
    /// `strike_data::bundled_hash()`, supplied by the caller for the same reason.
    pub data_hash: u64,
    /// `crate::TICK_HZ` the run was stepped at.
    pub tick_hz: u32,
    /// Match seed.
    pub seed: u64,
    /// Digest of the input recording this run replayed, so logs from different inputs are refused rather
    /// than compared.
    pub recording_digest: u64,
    /// Number of ticks the run executed.
    pub tick_count: u32,
    /// For a state trace, the sampling stride in ticks; 0 for a decision stream.
    pub trace_stride: u32,
    /// Ascending by `id`, 1..=[`MAX_PLAYERS`] entries.
    pub players: Vec<PlayerSlot>,
    /// Scenario name: 1..=[`MAX_NAME_LEN`] bytes of `[a-z0-9_-]`.
    pub scenario: String,
}

/// Why the server refused something a client sent. Explicit codes: a reader never guesses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectReason {
    /// Stamped with a tick the server has not reached.
    IntentFromFuture,
    /// Older than the accept window.
    IntentTooOld,
    /// Not newer than this player's last applied intent.
    IntentStale,
    /// A field was not finite or outside its range.
    IntentMalformed,
    /// The packet tried to set state the server owns.
    ClaimedState,
    /// The weapon's fire gate was closed at this tick.
    FireGateClosed,
    /// No weapon with that id.
    UnknownWeapon,
}

impl RejectReason {
    const fn code(self) -> u8 {
        match self {
            Self::IntentFromFuture => 0,
            Self::IntentTooOld => 1,
            Self::IntentStale => 2,
            Self::IntentMalformed => 3,
            Self::ClaimedState => 4,
            Self::FireGateClosed => 5,
            Self::UnknownWeapon => 6,
        }
    }

    const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::IntentFromFuture),
            1 => Some(Self::IntentTooOld),
            2 => Some(Self::IntentStale),
            3 => Some(Self::IntentMalformed),
            4 => Some(Self::ClaimedState),
            5 => Some(Self::FireGateClosed),
            6 => Some(Self::UnknownWeapon),
            _ => None,
        }
    }
}

/// What the server decided. Codes 7..=9 are reserved for `DamageApplied`, `Died` and `MatchState`, which
/// arrive with the rules that produce them (M2-1 / M3-2). Reserving a code only keeps it from being reused;
/// emitting one requires a [`LOG_SCHEMA_VERSION`] bump, so a schema-1 reader — which rejects them — never
/// meets a schema-1 log it cannot read (AGENTS.md invariant 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordKind {
    /// An input intent was applied.
    IntentAccepted {
        /// The tick the client stamped it with.
        intent_tick: u32,
        /// Wish direction X, fixed-point (see [`crate::recording`]).
        wish_x: i16,
        /// Wish direction Z, fixed-point.
        wish_z: i16,
        /// Stance and jump bits.
        flags: u8,
    },
    /// An input intent was refused.
    IntentRejected {
        /// The tick the client stamped it with.
        intent_tick: u32,
        /// Why.
        reason: RejectReason,
    },
    /// A packet claiming server-owned state was refused.
    StateClaimRejected {
        /// Why.
        reason: RejectReason,
    },
    /// A shot was allowed.
    ShotFired {
        /// Weapon id.
        weapon: u16,
        /// Per-player shot sequence number.
        seq: u32,
        /// Ray origin in millimetres.
        origin_mm: [i32; 3],
        /// Ray direction, fixed-point unit vector.
        dir_q: [i16; 3],
    },
    /// A shot was refused.
    ShotGated {
        /// Weapon id.
        weapon: u16,
        /// Why.
        reason: RejectReason,
    },
    /// A shot hit something.
    HitscanHit {
        /// Who was hit.
        target: PlayerId,
        /// Which hitbox zone (`crate::hitscan::Zone` as its discriminant).
        zone: u8,
        /// Distance along the ray in millimetres.
        distance_mm: u32,
        /// Index of the hitbox in the tick's ordered hitbox list.
        hitbox_index: u16,
    },
    /// A shot hit nothing.
    HitscanMiss,
}

impl RecordKind {
    const fn code(self) -> u8 {
        match self {
            Self::IntentAccepted { .. } => 0,
            Self::IntentRejected { .. } => 1,
            Self::StateClaimRejected { .. } => 2,
            Self::ShotFired { .. } => 3,
            Self::ShotGated { .. } => 4,
            Self::HitscanHit { .. } => 5,
            Self::HitscanMiss => 6,
        }
    }
}

/// One decision, stamped with when and for whom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    /// Server tick the decision was taken on.
    pub tick: u32,
    /// Whose input or shot it was.
    pub player: PlayerId,
    /// What was decided.
    pub kind: RecordKind,
}

/// One state-trace sample: position, velocity and aim as raw bits, in that order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateSample {
    /// Server tick sampled.
    pub tick: u32,
    /// Whose state.
    pub player: PlayerId,
    /// `[pos_xyz, vel_xyz, aim_xyz]` as `f32::to_bits`.
    pub bits: [u32; 9],
}

/// Closing counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Footer {
    /// Records (or samples) in the body.
    pub record_count: u64,
    /// Random draws the run consumed. 0 until the rules that need randomness exist (M2-1).
    pub rng_draws: u64,
    /// Quantized minimum relative margin over the run's float comparisons, or [`MARGIN_NONE`].
    pub min_margin_q: u32,
}

/// A decoded container.
#[derive(Debug, Clone, PartialEq)]
pub struct Log {
    /// The header as written.
    pub header: LogHeader,
    /// Decisions, when `header.stream_kind` is [`StreamKind::Decisions`].
    pub records: Vec<Record>,
    /// Samples, when `header.stream_kind` is [`StreamKind::StateTrace`].
    pub samples: Vec<StateSample>,
    /// The footer as written.
    pub footer: Footer,
    /// The digest the footer carried, which decoding has already verified.
    pub digest: u64,
}

/// Why a STRK artifact — a decision log or an input recording (`crate::recording`) — could not be written or
/// read. Every variant names one condition; nothing is guessed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogError {
    /// Container magic missing or wrong.
    BadMagic,
    /// Footer magic missing or wrong.
    BadFooterMagic,
    /// Schema version this build does not implement.
    UnsupportedSchemaVersion(u16),
    /// A reserved byte was not zero.
    ReservedNotZero,
    /// Stream-kind byte is not a known kind.
    UnknownStreamKind(u8),
    /// Record-kind byte is not a known kind (includes the reserved 7..=9).
    UnknownRecordKind(u8),
    /// Reject-reason byte is not a known reason.
    UnknownRejectReason(u8),
    /// Input ended inside a field.
    Truncated,
    /// Roster size outside 1..=[`MAX_PLAYERS`].
    PlayerCount(usize),
    /// Roster not strictly ascending by id.
    RosterNotSorted,
    /// Scenario name empty, too long, or outside `[a-z0-9_-]`.
    ScenarioName,
    /// A length prefix exceeded the remaining input.
    LengthOverrun,
    /// Footer `record_count` disagreed with the body.
    RecordCountMismatch {
        /// What the footer claimed.
        stated: u64,
        /// How many complete records the body held.
        actual: u64,
    },
    /// Footer `min_margin_q` outside `0..=`[`MARGIN_SCALE`] and not [`MARGIN_NONE`].
    MarginOutOfRange(u32),
    /// `trace_stride` is not 0 on a decision stream, or is 0 on a state trace.
    TraceStride(u32),
    /// A `HitscanHit` zone byte is not a known zone.
    UnknownZone(u8),
    /// Recording: intent-kind byte is not a known kind.
    UnknownIntentKind(u8),
    /// Recording: a move intent set flag bits this schema does not define.
    IntentFlags(u8),
    /// Recording: intents are not in non-decreasing server-tick order.
    IntentOutOfOrder {
        /// The earlier entry's server tick.
        previous: u32,
        /// The later entry's server tick.
        next: u32,
    },
    /// Recording: an intent names a player the roster does not hold.
    PlayerNotInRoster(PlayerId),
    /// Recording: an intent arrives on a tick at or after the end of the recording.
    IntentAfterEnd {
        /// The intent's server tick.
        server_tick: u32,
        /// The recording's tick count.
        tick_count: u32,
    },
    /// Footer digest disagreed with the bytes.
    DigestMismatch {
        /// What the footer claimed.
        stated: u64,
        /// What the bytes hash to.
        actual: u64,
    },
    /// A tick did not fit the container's 32-bit tick field.
    TickOutOfRange(Tick),
    /// A record was pushed into a stream that does not hold that shape.
    WrongStreamKind,
}

impl core::fmt::Display for LogError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::BadMagic => write!(f, "not a STRK-LOG container"),
            Self::BadFooterMagic => write!(f, "missing ENDL footer"),
            Self::UnsupportedSchemaVersion(v) => {
                write!(
                    f,
                    "log schema version {v}, this build writes {LOG_SCHEMA_VERSION}"
                )
            }
            Self::ReservedNotZero => write!(f, "reserved byte is not zero"),
            Self::UnknownStreamKind(k) => write!(f, "unknown stream kind {k}"),
            Self::UnknownRecordKind(k) => write!(f, "unknown record kind {k}"),
            Self::UnknownRejectReason(r) => write!(f, "unknown reject reason {r}"),
            Self::Truncated => write!(f, "input ended inside a field"),
            Self::PlayerCount(n) => write!(f, "roster of {n}, expected 1..={MAX_PLAYERS}"),
            Self::RosterNotSorted => write!(f, "roster is not strictly ascending by id"),
            Self::ScenarioName => {
                write!(f, "scenario name must be 1..={MAX_NAME_LEN} of [a-z0-9_-]")
            }
            Self::LengthOverrun => write!(f, "length prefix exceeds the remaining input"),
            Self::RecordCountMismatch { stated, actual } => {
                write!(f, "footer says {stated} records, body holds {actual}")
            }
            Self::DigestMismatch { stated, actual } => {
                write!(
                    f,
                    "footer digest {stated:#018x}, bytes hash to {actual:#018x}"
                )
            }
            Self::MarginOutOfRange(m) => {
                write!(f, "margin {m} is outside 0..={MARGIN_SCALE} and not none")
            }
            Self::TraceStride(s) => write!(f, "trace stride {s} does not fit the stream kind"),
            Self::UnknownZone(z) => write!(f, "unknown hit zone {z}"),
            Self::UnknownIntentKind(k) => write!(f, "unknown intent kind {k}"),
            Self::IntentFlags(b) => write!(f, "intent flags {b:#04x} set undefined bits"),
            Self::IntentOutOfOrder { previous, next } => {
                write!(f, "intent at tick {next} follows one at tick {previous}")
            }
            Self::PlayerNotInRoster(p) => write!(f, "player {p} is not in the roster"),
            Self::IntentAfterEnd {
                server_tick,
                tick_count,
            } => write!(
                f,
                "intent at tick {server_tick} is past the recording's {tick_count} ticks"
            ),
            Self::TickOutOfRange(t) => write!(f, "tick {t} does not fit 32 bits"),
            Self::WrongStreamKind => write!(f, "record does not belong to this stream kind"),
        }
    }
}

impl core::error::Error for LogError {}

/// True for a name the header may carry.
pub fn is_canonical_name(name: &str) -> bool {
    (1..=MAX_NAME_LEN).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

fn validate_header(h: &LogHeader) -> Result<(), LogError> {
    validate_roster_and_name(&h.players, &h.scenario)?;
    check_stride(h.stream_kind, h.trace_stride)
}

/// Roster and scenario-name rules shared by every STRK artifact (the decision log and the input recording).
pub(crate) fn validate_roster_and_name(players: &[PlayerSlot], name: &str) -> Result<(), LogError> {
    if !(1..=MAX_PLAYERS).contains(&players.len()) {
        return Err(LogError::PlayerCount(players.len()));
    }
    if players.windows(2).any(|w| w[0].id >= w[1].id) {
        return Err(LogError::RosterNotSorted);
    }
    if !is_canonical_name(name) {
        return Err(LogError::ScenarioName);
    }
    Ok(())
}

/// Writes the roster and scenario name in the shared layout. Callers validate first; this does not.
pub(crate) fn write_roster_and_name(out: &mut Vec<u8>, players: &[PlayerSlot], name: &str) {
    out.push(players.len() as u8);
    for p in players {
        out.extend_from_slice(&p.id.to_le_bytes());
        out.push(p.team);
    }
    out.push(name.len() as u8);
    out.extend_from_slice(name.as_bytes());
}

/// Reads a roster and scenario name, rejecting what [`validate_roster_and_name`] would. `header_limit` is
/// where the fixed-width footer starts: a name length running past it is [`LogError::LengthOverrun`].
pub(crate) fn read_roster_and_name(
    c: &mut Cursor<'_>,
    header_limit: usize,
) -> Result<(Vec<PlayerSlot>, String), LogError> {
    let player_count = usize::from(c.u8()?);
    if !(1..=MAX_PLAYERS).contains(&player_count) {
        return Err(LogError::PlayerCount(player_count));
    }
    let mut players = Vec::with_capacity(player_count);
    for _ in 0..player_count {
        let id = c.u32()?;
        let team = c.u8()?;
        players.push(PlayerSlot { id, team });
    }
    if players.windows(2).any(|w| w[0].id >= w[1].id) {
        return Err(LogError::RosterNotSorted);
    }

    let name_len = usize::from(c.u8()?);
    // The name must end before the fixed-width footer; a prefix claiming more is named, not read onward.
    if name_len > header_limit.saturating_sub(c.at) {
        return Err(LogError::LengthOverrun);
    }
    let name_bytes = c.take(name_len)?;
    let scenario = core::str::from_utf8(name_bytes)
        .map_err(|_| LogError::ScenarioName)?
        .to_owned();
    if !is_canonical_name(&scenario) {
        return Err(LogError::ScenarioName);
    }
    Ok((players, scenario))
}

fn check_stride(kind: StreamKind, stride: u32) -> Result<(), LogError> {
    match (kind, stride) {
        (StreamKind::Decisions, 0) => Ok(()),
        (StreamKind::StateTrace, s) if s > 0 => Ok(()),
        (_, s) => Err(LogError::TraceStride(s)),
    }
}

fn check_margin(q: u32) -> Result<(), LogError> {
    if q <= MARGIN_SCALE || q == MARGIN_NONE {
        Ok(())
    } else {
        Err(LogError::MarginOutOfRange(q))
    }
}

fn write_header(out: &mut Vec<u8>, h: &LogHeader) {
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&LOG_SCHEMA_VERSION.to_le_bytes());
    out.push(h.stream_kind.code());
    out.push(0); // reserved
    out.extend_from_slice(&h.sim_version.to_le_bytes());
    out.extend_from_slice(&h.protocol_version.to_le_bytes());
    out.extend_from_slice(&h.data_hash.to_le_bytes());
    out.extend_from_slice(&h.tick_hz.to_le_bytes());
    out.extend_from_slice(&h.seed.to_le_bytes());
    out.extend_from_slice(&h.recording_digest.to_le_bytes());
    out.extend_from_slice(&h.tick_count.to_le_bytes());
    out.extend_from_slice(&h.trace_stride.to_le_bytes());
    write_roster_and_name(out, &h.players, &h.scenario);
}

/// Builds a container record by record. Pure computation into memory: the caller owns the bytes and does any
/// IO, so `strike-sim` stays free of `std::fs` (AGENTS.md invariant 8).
#[derive(Debug, Clone)]
pub struct LogBuilder {
    header: Vec<u8>,
    body: Vec<u8>,
    kind: StreamKind,
    record_count: u64,
    rng_draws: u64,
    min_margin_q: u32,
}

impl LogBuilder {
    /// Starts a container. Fails if the header is not one this schema can carry.
    pub fn new(header: &LogHeader) -> Result<Self, LogError> {
        validate_header(header)?;
        let mut bytes = Vec::new();
        write_header(&mut bytes, header);
        Ok(Self {
            header: bytes,
            body: Vec::new(),
            kind: header.stream_kind,
            record_count: 0,
            rng_draws: 0,
            min_margin_q: MARGIN_NONE,
        })
    }

    /// Appends a decision. Fails on a state-trace stream, or on a hit zone the schema does not define.
    pub fn push(&mut self, rec: &Record) -> Result<(), LogError> {
        if self.kind != StreamKind::Decisions {
            return Err(LogError::WrongStreamKind);
        }
        if let RecordKind::HitscanHit { zone, .. } = rec.kind
            && zone >= ZONE_COUNT
        {
            return Err(LogError::UnknownZone(zone));
        }
        let b = &mut self.body;
        b.push(rec.kind.code());
        b.extend_from_slice(&rec.tick.to_le_bytes());
        b.extend_from_slice(&rec.player.to_le_bytes());
        match rec.kind {
            RecordKind::IntentAccepted {
                intent_tick,
                wish_x,
                wish_z,
                flags,
            } => {
                b.extend_from_slice(&intent_tick.to_le_bytes());
                b.extend_from_slice(&wish_x.to_le_bytes());
                b.extend_from_slice(&wish_z.to_le_bytes());
                b.push(flags);
            }
            RecordKind::IntentRejected {
                intent_tick,
                reason,
            } => {
                b.extend_from_slice(&intent_tick.to_le_bytes());
                b.push(reason.code());
            }
            RecordKind::StateClaimRejected { reason } => b.push(reason.code()),
            RecordKind::ShotFired {
                weapon,
                seq,
                origin_mm,
                dir_q,
            } => {
                b.extend_from_slice(&weapon.to_le_bytes());
                b.extend_from_slice(&seq.to_le_bytes());
                for v in origin_mm {
                    b.extend_from_slice(&v.to_le_bytes());
                }
                for v in dir_q {
                    b.extend_from_slice(&v.to_le_bytes());
                }
            }
            RecordKind::ShotGated { weapon, reason } => {
                b.extend_from_slice(&weapon.to_le_bytes());
                b.push(reason.code());
            }
            RecordKind::HitscanHit {
                target,
                zone,
                distance_mm,
                hitbox_index,
            } => {
                b.extend_from_slice(&target.to_le_bytes());
                b.push(zone);
                b.extend_from_slice(&distance_mm.to_le_bytes());
                b.extend_from_slice(&hitbox_index.to_le_bytes());
            }
            RecordKind::HitscanMiss => {}
        }
        self.record_count += 1;
        Ok(())
    }

    /// Appends a state sample. Fails on a decision stream.
    pub fn push_sample(&mut self, s: &StateSample) -> Result<(), LogError> {
        if self.kind != StreamKind::StateTrace {
            return Err(LogError::WrongStreamKind);
        }
        self.body.extend_from_slice(&s.tick.to_le_bytes());
        self.body.extend_from_slice(&s.player.to_le_bytes());
        for w in s.bits {
            self.body.extend_from_slice(&w.to_le_bytes());
        }
        self.record_count += 1;
        Ok(())
    }

    /// Records the relative margin of a float comparison the run just decided on, keeping the minimum.
    ///
    /// `relative` is clamped to `0.0..=1.0`; a non-finite value is treated as 0 (the worst case), because a
    /// non-finite margin means the comparison was not meaningful. The quantization is one multiply — exact, as
    /// the scale is a power of two — and one cast, which truncates toward zero (the safe direction for a
    /// minimum), so it is reproducible wherever the rest of the decision path is.
    pub fn note_margin(&mut self, relative: f32) {
        let m = if relative.is_finite() {
            relative.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = (m * (MARGIN_SCALE as f32)) as u32;
        self.min_margin_q = self.min_margin_q.min(q);
    }

    /// Sets the run's random-draw count for the footer.
    pub fn set_rng_draws(&mut self, n: u64) {
        self.rng_draws = n;
    }

    /// Records written so far.
    pub fn len(&self) -> u64 {
        self.record_count
    }

    /// True while nothing has been written.
    pub fn is_empty(&self) -> bool {
        self.record_count == 0
    }

    /// The footer as it currently stands.
    pub fn footer(&self) -> Footer {
        Footer {
            record_count: self.record_count,
            rng_draws: self.rng_draws,
            min_margin_q: self.min_margin_q,
        }
    }

    /// Closes the container and returns its bytes.
    pub fn finish(self) -> Vec<u8> {
        let footer = self.footer();
        let mut prefix = Vec::with_capacity(FOOTER_PREFIX_LEN);
        prefix.extend_from_slice(&FOOTER_MAGIC);
        prefix.extend_from_slice(&footer.record_count.to_le_bytes());
        prefix.extend_from_slice(&footer.rng_draws.to_le_bytes());
        prefix.extend_from_slice(&footer.min_margin_q.to_le_bytes());
        let digest = digest_of(&[&self.header, &self.body, &prefix]);

        let mut out = self.header;
        out.extend_from_slice(&self.body);
        out.extend_from_slice(&prefix);
        out.extend_from_slice(&digest.to_le_bytes());
        out
    }
}

/// Checks a `Tick` fits the container's 32-bit tick field.
pub fn tick32(tick: Tick) -> Result<u32, LogError> {
    u32::try_from(tick).map_err(|_| LogError::TickOutOfRange(tick))
}

/// Bounds-checked little-endian reader over one region of an artifact. Every read is a named error, never a
/// panic, so hostile input cannot crash a decoder.
pub(crate) struct Cursor<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) at: usize,
}

impl<'a> Cursor<'a> {
    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], LogError> {
        let end = self.at.checked_add(n).ok_or(LogError::LengthOverrun)?;
        let slice = self.bytes.get(self.at..end).ok_or(LogError::Truncated)?;
        self.at = end;
        Ok(slice)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, LogError> {
        Ok(self.take(1)?[0])
    }

    pub(crate) fn u16(&mut self) -> Result<u16, LogError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    pub(crate) fn u32(&mut self) -> Result<u32, LogError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub(crate) fn i32(&mut self) -> Result<i32, LogError> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub(crate) fn i16(&mut self) -> Result<i16, LogError> {
        Ok(i16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    pub(crate) fn u64(&mut self) -> Result<u64, LogError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn reason(&mut self) -> Result<RejectReason, LogError> {
        let code = self.u8()?;
        RejectReason::from_code(code).ok_or(LogError::UnknownRejectReason(code))
    }
}

/// Decodes a container, verifying its magic, version, structure, record count and digest.
///
/// Never panics and never guesses: every failure is a named [`LogError`].
pub fn decode(bytes: &[u8]) -> Result<Log, LogError> {
    // The digest covers everything up to itself, so the trailing 8 bytes are split off first.
    let split = bytes.len().checked_sub(8).ok_or(LogError::Truncated)?;
    let (covered, tail) = bytes.split_at(split);
    let stated = u64::from_le_bytes(tail.try_into().map_err(|_| LogError::Truncated)?);

    let mut c = Cursor {
        bytes: covered,
        at: 0,
    };
    if c.take(MAGIC.len())? != MAGIC {
        return Err(LogError::BadMagic);
    }
    let version = c.u16()?;
    if version != LOG_SCHEMA_VERSION {
        return Err(LogError::UnsupportedSchemaVersion(version));
    }
    let kind_code = c.u8()?;
    let stream_kind =
        StreamKind::from_code(kind_code).ok_or(LogError::UnknownStreamKind(kind_code))?;
    if c.u8()? != 0 {
        return Err(LogError::ReservedNotZero);
    }
    let sim_version = c.u32()?;
    let protocol_version = c.u32()?;
    let data_hash = c.u64()?;
    let tick_hz = c.u32()?;
    let seed = c.u64()?;
    let recording_digest = c.u64()?;
    let tick_count = c.u32()?;
    let trace_stride = c.u32()?;

    let (players, scenario) =
        read_roster_and_name(&mut c, covered.len().saturating_sub(FOOTER_PREFIX_LEN))?;
    check_stride(stream_kind, trace_stride)?;
    let header_end = c.at;

    // The footer is fixed width and sits immediately before the digest, so it is split off the end rather
    // than found by scanning: a crafted record payload can never be mistaken for it.
    let body_end = covered
        .len()
        .checked_sub(FOOTER_PREFIX_LEN)
        .filter(|&end| end >= header_end)
        .ok_or(LogError::Truncated)?;

    let mut fc = Cursor {
        bytes: covered,
        at: body_end,
    };
    if fc.take(FOOTER_MAGIC.len())? != FOOTER_MAGIC {
        return Err(LogError::BadFooterMagic);
    }
    let footer = Footer {
        record_count: fc.u64()?,
        rng_draws: fc.u64()?,
        min_margin_q: fc.u32()?,
    };
    debug_assert_eq!(fc.at, covered.len());
    check_margin(footer.min_margin_q)?;

    // The body is decoded to its end, independent of the stated count, so a disagreement reports the real
    // count. Allocation is bounded by the input: never more than the body could physically hold.
    let body_len = body_end - header_end;
    let per_record = match stream_kind {
        StreamKind::Decisions => MIN_RECORD_LEN,
        StreamKind::StateTrace => SAMPLE_LEN,
    };
    let ceiling = body_len / per_record;
    let capacity = usize::try_from(footer.record_count).map_or(ceiling, |n| n.min(ceiling));

    // Bounded to the body, so a record can never read into the footer: a partial record is `Truncated`.
    let mut bc = Cursor {
        bytes: &covered[header_end..body_end],
        at: 0,
    };
    let mut records = Vec::new();
    let mut samples = Vec::new();
    let actual = match stream_kind {
        StreamKind::Decisions => {
            records.reserve(capacity);
            while bc.at < bc.bytes.len() {
                records.push(decode_record(&mut bc)?);
            }
            records.len()
        }
        StreamKind::StateTrace => {
            samples.reserve(capacity);
            while bc.at < bc.bytes.len() {
                samples.push(decode_sample(&mut bc)?);
            }
            samples.len()
        }
    } as u64;
    if actual != footer.record_count {
        return Err(LogError::RecordCountMismatch {
            stated: footer.record_count,
            actual,
        });
    }

    let actual = digest_of(&[
        &covered[..header_end],
        &covered[header_end..body_end],
        &covered[body_end..],
    ]);
    if actual != stated {
        return Err(LogError::DigestMismatch { stated, actual });
    }

    Ok(Log {
        header: LogHeader {
            stream_kind,
            sim_version,
            protocol_version,
            data_hash,
            tick_hz,
            seed,
            recording_digest,
            tick_count,
            trace_stride,
            players,
            scenario,
        },
        records,
        samples,
        footer,
        digest: stated,
    })
}

fn decode_record(c: &mut Cursor<'_>) -> Result<Record, LogError> {
    let code = c.u8()?;
    let tick = c.u32()?;
    let player = c.u32()?;
    let kind = match code {
        0 => RecordKind::IntentAccepted {
            intent_tick: c.u32()?,
            wish_x: c.i16()?,
            wish_z: c.i16()?,
            flags: c.u8()?,
        },
        1 => RecordKind::IntentRejected {
            intent_tick: c.u32()?,
            reason: c.reason()?,
        },
        2 => RecordKind::StateClaimRejected {
            reason: c.reason()?,
        },
        3 => {
            let weapon = c.u16()?;
            let seq = c.u32()?;
            let mut origin_mm = [0i32; 3];
            for v in &mut origin_mm {
                *v = c.i32()?;
            }
            let mut dir_q = [0i16; 3];
            for v in &mut dir_q {
                *v = c.i16()?;
            }
            RecordKind::ShotFired {
                weapon,
                seq,
                origin_mm,
                dir_q,
            }
        }
        4 => RecordKind::ShotGated {
            weapon: c.u16()?,
            reason: c.reason()?,
        },
        5 => {
            let target = c.u32()?;
            let zone = c.u8()?;
            if zone >= ZONE_COUNT {
                return Err(LogError::UnknownZone(zone));
            }
            RecordKind::HitscanHit {
                target,
                zone,
                distance_mm: c.u32()?,
                hitbox_index: c.u16()?,
            }
        }
        6 => RecordKind::HitscanMiss,
        other => return Err(LogError::UnknownRecordKind(other)),
    };
    Ok(Record { tick, player, kind })
}

fn decode_sample(c: &mut Cursor<'_>) -> Result<StateSample, LogError> {
    let tick = c.u32()?;
    let player = c.u32()?;
    let mut bits = [0u32; 9];
    for w in &mut bits {
        *w = c.u32()?;
    }
    Ok(StateSample { tick, player, bits })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(kind: StreamKind) -> LogHeader {
        LogHeader {
            stream_kind: kind,
            sim_version: crate::SIM_VERSION,
            protocol_version: 7,
            data_hash: 0x0123_4567_89ab_cdef,
            tick_hz: crate::TICK_HZ,
            seed: 42,
            recording_digest: 0xdead_beef_feed_face,
            tick_count: 3,
            trace_stride: if kind == StreamKind::StateTrace { 2 } else { 0 },
            players: vec![PlayerSlot { id: 1, team: 0 }, PlayerSlot { id: 4, team: 1 }],
            scenario: "open-ground-2p".to_owned(),
        }
    }

    /// One of every kind, with extreme field values, so a round trip covers the whole payload table.
    fn every_kind() -> Vec<Record> {
        use RecordKind::*;
        let at = |tick, player, kind| Record { tick, player, kind };
        vec![
            at(
                0,
                1,
                IntentAccepted {
                    intent_tick: 0,
                    wish_x: i16::MIN,
                    wish_z: i16::MAX,
                    flags: 0b101,
                },
            ),
            at(
                1,
                4,
                IntentRejected {
                    intent_tick: 99,
                    reason: RejectReason::IntentFromFuture,
                },
            ),
            at(
                1,
                4,
                StateClaimRejected {
                    reason: RejectReason::ClaimedState,
                },
            ),
            at(
                2,
                1,
                ShotFired {
                    weapon: 3,
                    seq: 1,
                    origin_mm: [i32::MIN, 0, i32::MAX],
                    dir_q: [0, i16::MIN, i16::MAX],
                },
            ),
            at(
                2,
                4,
                ShotGated {
                    weapon: 3,
                    reason: RejectReason::FireGateClosed,
                },
            ),
            at(
                2,
                1,
                HitscanHit {
                    target: 4,
                    zone: 2,
                    distance_mm: 12_345,
                    hitbox_index: 1,
                },
            ),
            at(2, 1, HitscanMiss),
        ]
    }

    fn encode(h: &LogHeader, records: &[Record]) -> Vec<u8> {
        let mut b = LogBuilder::new(h).expect("valid header");
        for r in records {
            b.push(r).expect("decision stream accepts decisions");
        }
        b.finish()
    }

    /// Assembles a container from parts, sealing it with a correct digest. Lets a test corrupt exactly one
    /// field and reach the check under test, instead of stopping at `DigestMismatch`.
    fn sealed(h: &LogHeader, body: &[u8], footer: Footer) -> Vec<u8> {
        let mut head = Vec::new();
        write_header(&mut head, h);
        let mut prefix = Vec::with_capacity(FOOTER_PREFIX_LEN);
        prefix.extend_from_slice(&FOOTER_MAGIC);
        prefix.extend_from_slice(&footer.record_count.to_le_bytes());
        prefix.extend_from_slice(&footer.rng_draws.to_le_bytes());
        prefix.extend_from_slice(&footer.min_margin_q.to_le_bytes());
        let digest = digest_of(&[&head, body, &prefix]);
        let mut out = head;
        out.extend_from_slice(body);
        out.extend_from_slice(&prefix);
        out.extend_from_slice(&digest.to_le_bytes());
        out
    }

    fn body_of(records: &[Record]) -> Vec<u8> {
        let mut b = LogBuilder::new(&header(StreamKind::Decisions)).unwrap();
        for r in records {
            b.push(r).unwrap();
        }
        b.body
    }

    #[test]
    fn header_and_footer_round_trip() {
        let h = header(StreamKind::Decisions);
        let log = decode(&encode(&h, &[])).expect("an empty body is a valid log");
        assert_eq!(log.header, h);
        assert_eq!(
            log.footer,
            Footer {
                record_count: 0,
                rng_draws: 0,
                min_margin_q: MARGIN_NONE
            }
        );
        assert!(log.records.is_empty() && log.samples.is_empty());
    }

    #[test]
    fn every_record_kind_round_trips() {
        let records = every_kind();
        let log = decode(&encode(&header(StreamKind::Decisions), &records)).expect("round trip");
        assert_eq!(log.records, records);
        assert_eq!(log.footer.record_count, records.len() as u64);
    }

    #[test]
    fn state_trace_samples_round_trip_as_raw_bits() {
        let h = header(StreamKind::StateTrace);
        let mut b = LogBuilder::new(&h).unwrap();
        // A negative zero and a subnormal: a text encoding would lose both.
        let mut bits = [0u32; 9];
        bits[0] = (-0.0f32).to_bits();
        bits[1] = f32::MIN_POSITIVE.to_bits() / 2;
        bits[2] = 1.0f32.to_bits();
        let s = StateSample {
            tick: 0,
            player: 1,
            bits,
        };
        b.push_sample(&s).unwrap();
        let log = decode(&b.finish()).expect("round trip");
        assert_eq!(log.samples, vec![s]);
        assert_eq!(
            log.samples[0].bits[0],
            (-0.0f32).to_bits(),
            "negative zero survived"
        );
    }

    #[test]
    fn a_stream_rejects_the_other_kinds_records() {
        let mut d = LogBuilder::new(&header(StreamKind::Decisions)).unwrap();
        let sample = StateSample {
            tick: 0,
            player: 1,
            bits: [0; 9],
        };
        assert_eq!(d.push_sample(&sample), Err(LogError::WrongStreamKind));

        let mut t = LogBuilder::new(&header(StreamKind::StateTrace)).unwrap();
        let rec = Record {
            tick: 0,
            player: 1,
            kind: RecordKind::HitscanMiss,
        };
        assert_eq!(t.push(&rec), Err(LogError::WrongStreamKind));
    }

    #[test]
    fn decision_stream_contains_no_float_field() {
        // Structural, not textual: every payload field is bound to an integer type here, so adding a float
        // field to `RecordKind` stops this test compiling and the author has to come and read why.
        for r in every_kind() {
            match r.kind {
                RecordKind::IntentAccepted {
                    intent_tick,
                    wish_x,
                    wish_z,
                    flags,
                } => {
                    let _: (u32, i16, i16, u8) = (intent_tick, wish_x, wish_z, flags);
                }
                RecordKind::IntentRejected {
                    intent_tick,
                    reason,
                } => {
                    let _: (u32, u8) = (intent_tick, reason.code());
                }
                RecordKind::StateClaimRejected { reason } => {
                    let _: u8 = reason.code();
                }
                RecordKind::ShotFired {
                    weapon,
                    seq,
                    origin_mm,
                    dir_q,
                } => {
                    let _: (u16, u32, [i32; 3], [i16; 3]) = (weapon, seq, origin_mm, dir_q);
                }
                RecordKind::ShotGated { weapon, reason } => {
                    let _: (u16, u8) = (weapon, reason.code());
                }
                RecordKind::HitscanHit {
                    target,
                    zone,
                    distance_mm,
                    hitbox_index,
                } => {
                    let _: (PlayerId, u8, u32, u16) = (target, zone, distance_mm, hitbox_index);
                }
                RecordKind::HitscanMiss => {}
            }
        }
    }

    #[test]
    fn the_same_records_encode_to_the_same_bytes() {
        let h = header(StreamKind::Decisions);
        assert_eq!(encode(&h, &every_kind()), encode(&h, &every_kind()));
    }

    #[test]
    fn the_digest_covers_every_header_field() {
        let base = header(StreamKind::Decisions);
        let digest = |h: &LogHeader| decode(&encode(h, &every_kind())).unwrap().digest;
        let reference = digest(&base);
        type Vary = (&'static str, fn(&mut LogHeader));
        let vary: [Vary; 11] = [
            ("sim_version", |h| h.sim_version += 1),
            ("protocol_version", |h| h.protocol_version += 1),
            ("data_hash", |h| h.data_hash ^= 1),
            ("seed", |h| h.seed ^= 1),
            ("recording_digest", |h| h.recording_digest ^= 1),
            ("tick_hz", |h| h.tick_hz += 1),
            ("tick_count", |h| h.tick_count += 1),
            ("team", |h| h.players[1].team ^= 1),
            ("player id", |h| h.players[1].id += 1),
            ("roster length", |h| {
                h.players.pop();
            }),
            ("scenario", |h| h.scenario = "open-ground-3p".to_owned()),
        ];
        for (what, mutate) in vary {
            let mut h = base.clone();
            mutate(&mut h);
            assert_ne!(digest(&h), reference, "digest ignored {what}");
        }

        // Stream kind and stride need a body of the matching shape, so compare empty containers.
        let empty = |h: &LogHeader| {
            decode(&LogBuilder::new(h).unwrap().finish())
                .unwrap()
                .digest
        };
        let trace = header(StreamKind::StateTrace);
        assert_ne!(empty(&base), empty(&trace), "digest ignored stream_kind");
        let mut wider = trace.clone();
        wider.trace_stride += 1;
        assert_ne!(empty(&trace), empty(&wider), "digest ignored trace_stride");
    }

    #[test]
    fn the_digest_covers_the_body_order_and_the_footer() {
        let h = header(StreamKind::Decisions);
        let reference = decode(&encode(&h, &every_kind())).unwrap().digest;

        let mut shorter = every_kind();
        shorter.pop();
        assert_ne!(
            decode(&encode(&h, &shorter)).unwrap().digest,
            reference,
            "length"
        );

        let mut swapped = every_kind();
        swapped.swap(0, 1);
        assert_ne!(
            decode(&encode(&h, &swapped)).unwrap().digest,
            reference,
            "order"
        );

        let mut b = LogBuilder::new(&h).unwrap();
        for r in every_kind() {
            b.push(&r).unwrap();
        }
        let mut margin = b.clone();
        b.set_rng_draws(1);
        assert_ne!(decode(&b.finish()).unwrap().digest, reference, "rng_draws");
        margin.note_margin(0.5);
        assert_ne!(
            decode(&margin.finish()).unwrap().digest,
            reference,
            "min_margin_q"
        );
    }

    #[test]
    fn digest_is_fnv1a64_over_length_prefixed_fields() {
        // Published FNV-1a-64 test vectors, so the hash is the standard one, not merely self-consistent.
        assert_eq!(fnv1a(FNV_OFFSET, b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(FNV_OFFSET, b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(FNV_OFFSET, b"foobar"), 0x8594_4171_f739_67e8);
        // The construction: each part is preceded by its length as a little-endian u64.
        let mut by_hand = fnv1a(FNV_OFFSET, &2u64.to_le_bytes());
        by_hand = fnv1a(by_hand, b"ab");
        by_hand = fnv1a(by_hand, &0u64.to_le_bytes());
        assert_eq!(digest_of(&[b"ab", b""]), by_hand);
        assert_eq!(digest_of(&[]), FNV_OFFSET);
        // Length prefixes mean a part boundary cannot be moved silently.
        assert_ne!(digest_of(&[b"ab", b"c"]), digest_of(&[b"a", b"bc"]));
        assert_ne!(digest_of(&[b"abc"]), digest_of(&[b"ab", b"c"]));

        let bytes = encode(&header(StreamKind::Decisions), &every_kind());
        let stated = u64::from_le_bytes(bytes[bytes.len() - 8..].try_into().unwrap());
        assert_eq!(decode(&bytes).unwrap().digest, stated);
        for i in [0usize, bytes.len() / 2, bytes.len() - 9] {
            let mut tampered = bytes.clone();
            tampered[i] ^= 1;
            assert!(decode(&tampered).is_err(), "byte {i} flip was accepted");
        }
    }

    #[test]
    fn margins_keep_the_minimum_and_treat_nonsense_as_the_worst_case() {
        let h = header(StreamKind::Decisions);
        let margin_after = |values: &[f32]| {
            let mut b = LogBuilder::new(&h).unwrap();
            for &v in values {
                b.note_margin(v);
            }
            b.footer().min_margin_q
        };
        assert_eq!(
            margin_after(&[]),
            MARGIN_NONE,
            "no comparison is distinguishable from a full margin"
        );
        assert_eq!(margin_after(&[1.0]), MARGIN_SCALE);
        // A full margin must not collide with "no comparison".
        const _: () = assert!(MARGIN_SCALE < MARGIN_NONE);
        // The scale is exact in f32, so the quantization neither saturates nor loses the ordering.
        assert_eq!(margin_after(&[0.5]), MARGIN_SCALE / 2);
        assert_eq!(margin_after(&[0.25]), MARGIN_SCALE / 4);
        let half = margin_after(&[0.5]);
        assert_eq!(
            margin_after(&[0.5, 0.9]),
            half,
            "a larger margin must not raise the minimum"
        );
        assert!(margin_after(&[0.5, 0.25]) < half);
        for nonsense in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
            assert_eq!(
                margin_after(&[nonsense]),
                0,
                "{nonsense} was not the worst case"
            );
        }
    }

    #[test]
    fn invalid_headers_are_rejected_before_any_byte_is_written() {
        let roster = |ids: &[PlayerId]| {
            let mut h = header(StreamKind::Decisions);
            h.players = ids.iter().map(|&id| PlayerSlot { id, team: 0 }).collect();
            LogBuilder::new(&h).map(|_| ()).unwrap_err()
        };
        assert_eq!(roster(&[]), LogError::PlayerCount(0));
        let too_many: Vec<PlayerId> = (0..=MAX_PLAYERS as PlayerId).collect();
        assert_eq!(roster(&too_many), LogError::PlayerCount(MAX_PLAYERS + 1));
        assert_eq!(roster(&[4, 1]), LogError::RosterNotSorted);
        assert_eq!(roster(&[1, 1]), LogError::RosterNotSorted, "duplicates too");

        let long = "x".repeat(MAX_NAME_LEN + 1);
        for bad in [
            "",
            "Open-Ground",
            "open ground",
            "open/ground",
            "../escape",
            &long,
        ] {
            let mut h = header(StreamKind::Decisions);
            h.scenario = bad.to_owned();
            assert_eq!(
                LogBuilder::new(&h).map(|_| ()).unwrap_err(),
                LogError::ScenarioName,
                "{bad:?}"
            );
        }
        // The longest legal name is accepted, so the bound is inclusive as documented.
        let mut h = header(StreamKind::Decisions);
        h.scenario = "x".repeat(MAX_NAME_LEN);
        assert_eq!(
            decode(&encode(&h, &[])).unwrap().header.scenario,
            h.scenario
        );
    }

    #[test]
    fn malformed_logs_are_rejected_with_named_errors() {
        let h = header(StreamKind::Decisions);
        let good = encode(&h, &every_kind());

        let patched = |at: usize, bytes: &[u8]| {
            let mut v = good.clone();
            v[at..at + bytes.len()].copy_from_slice(bytes);
            v
        };
        assert_eq!(decode(&patched(0, b"X")), Err(LogError::BadMagic));
        assert_eq!(
            decode(&patched(8, &999u16.to_le_bytes())),
            Err(LogError::UnsupportedSchemaVersion(999))
        );
        assert_eq!(
            decode(&patched(10, &[9])),
            Err(LogError::UnknownStreamKind(9))
        );
        assert_eq!(decode(&patched(11, &[1])), Err(LogError::ReservedNotZero));

        // A record kind a v1 reader does not implement — including the reserved 7..=9 — is named, not
        // guessed. Sealed so the check under test is reached rather than the digest check.
        for kind in [7u8, 8, 9, 200] {
            let mut body = body_of(&[Record {
                tick: 0,
                player: 1,
                kind: RecordKind::HitscanMiss,
            }]);
            body[0] = kind;
            let bytes = sealed(
                &h,
                &body,
                Footer {
                    record_count: 1,
                    rng_draws: 0,
                    min_margin_q: MARGIN_NONE,
                },
            );
            assert_eq!(decode(&bytes), Err(LogError::UnknownRecordKind(kind)));
        }

        let claim = Record {
            tick: 0,
            player: 1,
            kind: RecordKind::StateClaimRejected {
                reason: RejectReason::ClaimedState,
            },
        };
        let mut body = body_of(&[claim]);
        *body.last_mut().unwrap() = 77;
        let bytes = sealed(
            &h,
            &body,
            Footer {
                record_count: 1,
                rng_draws: 0,
                min_margin_q: MARGIN_NONE,
            },
        );
        assert_eq!(decode(&bytes), Err(LogError::UnknownRejectReason(77)));

        // Headers the builder refuses, written straight to the wire and sealed, so the decoder's own checks
        // are what reject them. `write_header` does not validate.
        let none = Footer {
            record_count: 0,
            rng_draws: 0,
            min_margin_q: MARGIN_NONE,
        };
        let on_wire = |mutate: &dyn Fn(&mut LogHeader)| {
            let mut bad = h.clone();
            mutate(&mut bad);
            decode(&sealed(&bad, &[], none))
        };
        let roster = |ids: &[PlayerId]| {
            on_wire(&|bad: &mut LogHeader| {
                bad.players = ids.iter().map(|&id| PlayerSlot { id, team: 0 }).collect();
            })
        };
        assert_eq!(roster(&[4, 1]), Err(LogError::RosterNotSorted));
        assert_eq!(
            roster(&[1, 1]),
            Err(LogError::RosterNotSorted),
            "duplicate id"
        );
        assert_eq!(roster(&[]), Err(LogError::PlayerCount(0)));
        let nine: Vec<PlayerId> = (0..=MAX_PLAYERS as PlayerId).collect();
        assert_eq!(roster(&nine), Err(LogError::PlayerCount(MAX_PLAYERS + 1)));
        for name in ["Open-Ground", "../escape", ""] {
            assert_eq!(
                on_wire(&|bad: &mut LogHeader| bad.scenario = name.to_owned()),
                Err(LogError::ScenarioName),
                "{name:?}"
            );
        }
        assert_eq!(
            on_wire(&|bad: &mut LogHeader| bad.trace_stride = 5),
            Err(LogError::TraceStride(5))
        );
        assert_eq!(
            on_wire(&|bad: &mut LogHeader| {
                bad.stream_kind = StreamKind::StateTrace;
                bad.trace_stride = 0;
            }),
            Err(LogError::TraceStride(0))
        );

        // A name length that runs past the end of the header region is named, not read into the footer.
        let mut overrun = sealed(&h, &[], none);
        let name_len_at = 57 + 5 * h.players.len();
        assert_eq!(usize::from(overrun[name_len_at]), h.scenario.len());
        overrun[name_len_at] = 64;
        assert_eq!(decode(&overrun), Err(LogError::LengthOverrun));

        // Footer margin outside the quantized range and not "none".
        for q in [MARGIN_SCALE + 1, u32::MAX - 1] {
            let bytes = sealed(
                &h,
                &[],
                Footer {
                    min_margin_q: q,
                    ..none
                },
            );
            assert_eq!(decode(&bytes), Err(LogError::MarginOutOfRange(q)));
        }

        // A hit zone the schema does not define.
        let mut body = body_of(&[Record {
            tick: 0,
            player: 1,
            kind: RecordKind::HitscanHit {
                target: 4,
                zone: 0,
                distance_mm: 1,
                hitbox_index: 0,
            },
        }]);
        body[MIN_RECORD_LEN + 4] = ZONE_COUNT;
        let bytes = sealed(
            &h,
            &body,
            Footer {
                record_count: 1,
                ..none
            },
        );
        assert_eq!(decode(&bytes), Err(LogError::UnknownZone(ZONE_COUNT)));

        // Truncation anywhere fails with a named error, never a partial log. Cutting the end shifts the
        // fixed-width footer, so the reader finds no footer magic where it must be.
        for (cut, expected) in [
            (0, LogError::Truncated),
            (1, LogError::Truncated),
            (8, LogError::Truncated),
            (12, LogError::Truncated),
            (40, LogError::Truncated),
            (good.len() - 9, LogError::BadFooterMagic),
            (good.len() - 1, LogError::BadFooterMagic),
        ] {
            assert_eq!(decode(&good[..cut]), Err(expected), "cut at {cut}");
        }

        // Missing footer magic where the fixed-width footer must be.
        let mut no_footer = good.clone();
        let magic_at = good.len() - 8 - FOOTER_PREFIX_LEN;
        no_footer[magic_at] = b'X';
        assert_eq!(decode(&no_footer), Err(LogError::BadFooterMagic));
    }

    #[test]
    fn zone_codes_match_the_hitscan_zones() {
        use crate::hitscan::Zone;
        assert_eq!(Zone::Head as u8, 0);
        assert_eq!(Zone::Body as u8, 1);
        assert_eq!(Zone::Limb as u8, 2);
        assert_eq!(ZONE_COUNT, 3);
        let mut b = LogBuilder::new(&header(StreamKind::Decisions)).unwrap();
        let hit = |zone| Record {
            tick: 0,
            player: 1,
            kind: RecordKind::HitscanHit {
                target: 4,
                zone,
                distance_mm: 0,
                hitbox_index: 0,
            },
        };
        assert_eq!(b.push(&hit(2)), Ok(()));
        assert_eq!(b.push(&hit(3)), Err(LogError::UnknownZone(3)));
    }

    /// The documented layout, byte for byte. Encoder and decoder changing together cannot hide a format
    /// change from this test: the expected bytes are written out from the module's layout table.
    #[test]
    fn golden_vector_matches_the_documented_bytes() {
        let h = LogHeader {
            stream_kind: StreamKind::Decisions,
            sim_version: 1,
            protocol_version: 2,
            data_hash: 0x0102_0304_0506_0708,
            tick_hz: 60,
            seed: 9,
            recording_digest: 0x1112_1314_1516_1718,
            tick_count: 3,
            trace_stride: 0,
            players: vec![PlayerSlot { id: 5, team: 1 }],
            scenario: "g".to_owned(),
        };
        let mut b = LogBuilder::new(&h).unwrap();
        b.push(&Record {
            tick: 2,
            player: 5,
            kind: RecordKind::IntentAccepted {
                intent_tick: 1,
                wish_x: -1,
                wish_z: 256,
                flags: 3,
            },
        })
        .unwrap();
        b.push(&Record {
            tick: 2,
            player: 5,
            kind: RecordKind::HitscanHit {
                target: 7,
                zone: 0,
                distance_mm: 1000,
                hitbox_index: 1,
            },
        })
        .unwrap();
        b.note_margin(0.5);
        let bytes = b.finish();

        #[rustfmt::skip]
        let expected_covered: &[u8] = &[
            b'S', b'T', b'R', b'K', b'-', b'L', b'O', b'G', // magic
            0x01, 0x00,                                     // schema version 1
            0x00,                                           // stream kind: decisions
            0x00,                                           // reserved
            0x01, 0x00, 0x00, 0x00,                         // sim_version
            0x02, 0x00, 0x00, 0x00,                         // protocol_version
            0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, // data_hash
            0x3c, 0x00, 0x00, 0x00,                         // tick_hz 60
            0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // seed
            0x18, 0x17, 0x16, 0x15, 0x14, 0x13, 0x12, 0x11, // recording_digest
            0x03, 0x00, 0x00, 0x00,                         // tick_count
            0x00, 0x00, 0x00, 0x00,                         // trace_stride
            0x01,                                           // roster length
            0x05, 0x00, 0x00, 0x00, 0x01,                   // player 5, team 1
            0x01, b'g',                                     // scenario "g"
            // IntentAccepted: kind, tick, player, intent_tick, wish_x -1, wish_z 256, flags
            0x00, 0x02, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00,
            0x01, 0x00, 0x00, 0x00, 0xff, 0xff, 0x00, 0x01, 0x03,
            // HitscanHit: kind, tick, player, target 7, zone head, distance 1000 mm, hitbox 1
            0x05, 0x02, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00,
            0x07, 0x00, 0x00, 0x00, 0x00, 0xe8, 0x03, 0x00, 0x00, 0x01, 0x00,
            b'E', b'N', b'D', b'L',                         // footer magic
            0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // record_count
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // rng_draws
            0x00, 0x00, 0x80, 0x00,                         // min_margin_q = 0.5 * 2^24
        ];
        let (covered, digest) = bytes.split_at(bytes.len() - 8);
        assert_eq!(covered, expected_covered);
        assert_eq!(covered.len(), 57 + 5 + 2 + 18 + 20 + FOOTER_PREFIX_LEN);
        // Pinned: any change to the construction or to a byte above moves this value.
        assert_eq!(
            u64::from_le_bytes(digest.try_into().unwrap()),
            GOLDEN_DIGEST,
            "digest {:#018x}",
            u64::from_le_bytes(digest.try_into().unwrap())
        );
        let header_end = 57 + 5 + 2;
        let body_end = header_end + 18 + 20;
        assert_eq!(
            GOLDEN_DIGEST,
            digest_of(&[
                &covered[..header_end],
                &covered[header_end..body_end],
                &covered[body_end..],
            ])
        );
    }

    const GOLDEN_DIGEST: u64 = 0x9727_2eab_cac0_d92d;

    #[test]
    fn a_record_count_that_disagrees_with_the_body_is_rejected() {
        let h = header(StreamKind::Decisions);
        let body = body_of(&every_kind());
        let n = every_kind().len() as u64;

        let with_count = |count: u64| {
            let bytes = sealed(
                &h,
                &body,
                Footer {
                    record_count: count,
                    rng_draws: 0,
                    min_margin_q: MARGIN_NONE,
                },
            );
            decode(&bytes)
        };
        assert!(with_count(n).is_ok());
        // Every disagreement names both the stated and the real count, in either direction.
        for stated in [0, n - 1, n + 1, u64::MAX] {
            assert_eq!(
                with_count(stated),
                Err(LogError::RecordCountMismatch { stated, actual: n })
            );
        }
        // A body that ends inside a record is truncated, whatever the footer says.
        let mut cut = body.clone();
        cut.pop();
        let bytes = sealed(
            &h,
            &cut,
            Footer {
                record_count: n,
                rng_draws: 0,
                min_margin_q: MARGIN_NONE,
            },
        );
        assert_eq!(decode(&bytes), Err(LogError::Truncated));
    }

    #[test]
    fn a_tampered_digest_is_rejected() {
        let mut bytes = encode(&header(StreamKind::Decisions), &every_kind());
        *bytes.last_mut().unwrap() ^= 1;
        assert!(matches!(
            decode(&bytes),
            Err(LogError::DigestMismatch { .. })
        ));
    }

    #[test]
    fn decode_never_panics_on_arbitrary_bytes() {
        // A deterministic sweep (SplitMix64, as in strike-lab's rng) rather than a fuzzer, so the case set
        // is identical on every run and every host. G5.protocol-fuzz covers randomized fuzzing at M4.
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        let good = encode(&header(StreamKind::Decisions), &every_kind());
        for _ in 0..2_000 {
            let len = (next() % (good.len() as u64 + 16)) as usize;
            let arbitrary: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            assert!(decode(&arbitrary).is_err() || arbitrary == good);

            // Single-byte corruptions of a valid log reach the deeper checks.
            let mut one_off = good.clone();
            let at = (next() as usize) % one_off.len();
            one_off[at] ^= ((next() % 255) + 1) as u8;
            assert!(
                decode(&one_off).is_err(),
                "corrupting byte {at} was accepted"
            );
        }
    }

    proptest::proptest! {
        // AC-1: the hostile case. A header and footer that pass every check and a correct digest, around an
        // arbitrary body and an arbitrary stated count, so the record decoder itself faces the bytes. Plus
        // fully arbitrary input. Either way: a named error or a log, never a panic or a huge allocation.
        #[test]
        fn prop_decode_never_panics_on_arbitrary_bytes(
            body in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..512),
            record_count in proptest::prelude::any::<u64>(),
            min_margin_q in proptest::prelude::any::<u32>(),
            trace in proptest::prelude::any::<bool>(),
            raw in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..256),
        ) {
            let h = header(if trace { StreamKind::StateTrace } else { StreamKind::Decisions });
            let bytes = sealed(&h, &body, Footer { record_count, rng_draws: 0, min_margin_q });
            if let Ok(log) = decode(&bytes) {
                let n = log.records.len() + log.samples.len();
                proptest::prop_assert_eq!(n as u64, record_count);
                proptest::prop_assert!(n <= body.len() / MIN_RECORD_LEN);
            }
            let _ = decode(&raw);
        }
    }

    #[test]
    fn ticks_beyond_32_bits_are_refused_not_wrapped() {
        assert_eq!(tick32(0), Ok(0));
        assert_eq!(tick32(Tick::from(u32::MAX)), Ok(u32::MAX));
        let over = Tick::from(u32::MAX) + 1;
        assert_eq!(tick32(over), Err(LogError::TickOutOfRange(over)));
    }

    #[test]
    fn errors_describe_themselves() {
        // The parity tool prints these, so an empty Display would make a cross-host failure undebuggable.
        for e in [
            LogError::BadMagic,
            LogError::BadFooterMagic,
            LogError::UnsupportedSchemaVersion(2),
            LogError::ReservedNotZero,
            LogError::UnknownStreamKind(3),
            LogError::UnknownRecordKind(7),
            LogError::UnknownRejectReason(9),
            LogError::Truncated,
            LogError::PlayerCount(0),
            LogError::RosterNotSorted,
            LogError::ScenarioName,
            LogError::LengthOverrun,
            LogError::RecordCountMismatch {
                stated: 1,
                actual: 2,
            },
            LogError::DigestMismatch {
                stated: 1,
                actual: 2,
            },
            LogError::TickOutOfRange(1 << 40),
            LogError::WrongStreamKind,
            LogError::MarginOutOfRange(u32::MAX - 1),
            LogError::TraceStride(0),
            LogError::UnknownZone(3),
            LogError::UnknownIntentKind(3),
            LogError::IntentFlags(0x80),
            LogError::IntentOutOfOrder {
                previous: 2,
                next: 1,
            },
            LogError::PlayerNotInRoster(9),
            LogError::IntentAfterEnd {
                server_tick: 5,
                tick_count: 5,
            },
        ] {
            assert!(!e.to_string().is_empty(), "{e:?} has no message");
        }
    }
}

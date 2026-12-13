//! Input recording — the fixed-point intent stream a seeded match is replayed from (BACKLOG M1-4).
//!
//! A recording is what the clients *asked for*, tick by tick, in the quantized form the server acts on.
//! Replaying it through the match driver reproduces the server's decisions (`crate::eventlog`). It carries
//! intents only, never state: a claimed position is recorded so the driver can reject and log it, not so it
//! can be applied.
//!
//! # The rule that makes replay mean anything (AGENTS.md invariant 1)
//!
//! Quantization is lossy: every component moves by up to 2^-15, `-0.0` becomes `+0.0`, and each component
//! is clamped *separately* to ±(2 − 2^-14) — so a wish of `[3.0, 1.0]` is recorded as `[1.99994, 1.0]`, which
//! points in a different direction. Replay is therefore faithful only if the live server does the same thing:
//! **it quantizes each intent on receipt with these functions and simulates the dequantized value**, never the
//! raw f32 it was sent. Then the live match and every replay of its recording simulate identical inputs, and
//! the clamp is simply part of the input rule, applied the same way everywhere. (The live server adopting this
//! is PR-4 of `docs/contracts/seeded-match-parity.yaml`.)
//!
//! # Why fixed point
//!
//! Every continuous input — the wish direction and the aim direction — is stored as a signed 16-bit fraction
//! of [`Q_SCALE`] = 2^14. Decoding is one division by a power of two, which is exact in f32 for every `i16`,
//! so a recording decodes to the same bits on every host with no rounding, no formatting and no
//! trigonometry: aim is a direction vector, never an angle pair. The range is about ±2, so an oversized wish
//! (longer than 1) is still oversized after quantization and reaches the driver's sanitiser as hostile input
//! (its direction subject to the per-component clamp above). [`Q_NON_FINITE`] (`i16::MIN`) stands for a
//! non-finite component for the same reason; it decodes to NaN.
//!
//! Decoding checks structure before the digest, as the decision log does, so the error names the first
//! *structural* fault; a corrupted field can therefore surface as, say, `PlayerNotInRoster` rather than
//! `DigestMismatch`. Either way the recording is refused.
//!
//! The recording is *structurally* validated here — layout, order, roster, flags. Whether an intent is
//! *acceptable* (tick window, duplicates, wish length, fire gate) is the driver's decision, logged with a
//! reason code, because that is the server-authoritative rule under test (AGENTS.md invariant 2).
//!
//! # Byte layout (schema 1)
//!
//! All integers little-endian.
//!
//! | Offset | Width | Field |
//! |---|---|---|
//! | 0 | 8 | magic `STRK-REC` |
//! | 8 | 2 | `RECORDING_SCHEMA_VERSION` (u16) |
//! | 10 | 2 | reserved, must be 0 |
//! | 12 | 4 | `sim_version` (u32) |
//! | 16 | 4 | `protocol_version` (u32) |
//! | 20 | 8 | `data_hash` (u64) |
//! | 28 | 4 | `tick_hz` (u32) |
//! | 32 | 8 | `seed` (u64) |
//! | 40 | 4 | `tick_count` (u32) |
//! | 44 | 1 + 5·n | roster, as in the decision log: length `n` (1..=8), then ascending `id` (u32), `team` (u8) |
//! | … | 1 + len | scenario name: length (u8, 1..=64), then `[a-z0-9_-]` bytes |
//! | … | … | body: intents, in non-decreasing `server_tick` order |
//! | … | 4 | footer magic `ENDR` |
//! | … | 8 | `intent_count` (u64) |
//! | end−8 | 8 | digest (u64) |
//!
//! An intent is `kind` (u8), `server_tick` (u32), `player` (u32), `intent_tick` (u32), then its payload:
//!
//! | Kind | Intent | Payload |
//! |---|---|---|
//! | 0 | `Move` | `wish` 2×i16 (x, z), `flags` u8 (bit 0 sprint, 1 crouch, 2 jump; others must be 0) |
//! | 1 | `Fire` | `weapon` u16, `seq` u32, `aim` 3×i16 |
//! | 2 | `ClaimState` | `position_mm` 3×i32 |
//!
//! The digest is the decision log's construction (`eventlog::digest_of`): FNV-1a-64 over three parts —
//! header, body, footer up to the digest — each preceded by its length as a little-endian u64. It is the
//! value a decision log carries as `recording_digest`, so a log names the exact recording it came from.

use crate::eventlog::{
    Cursor, LogError, PlayerSlot, digest_of, read_roster_and_name, validate_roster_and_name,
    write_roster_and_name,
};
use crate::movement::MoveInput;
use crate::{PlayerId, Vec3};

/// Container magic for an input recording.
pub const MAGIC: [u8; 8] = *b"STRK-REC";
/// Footer magic.
pub const FOOTER_MAGIC: [u8; 4] = *b"ENDR";
/// Schema version of the recording. Bump on any layout change (AGENTS.md invariant 6).
pub const RECORDING_SCHEMA_VERSION: u16 = 1;

/// A fixed-point value `q` means `q / Q_SCALE`. A power of two, so decoding is exact.
pub const Q_SCALE: f32 = 16_384.0;
/// Marks a component that was not finite when recorded. Decodes to NaN.
pub const Q_NON_FINITE: i16 = i16::MIN;

/// Move flag: sprint.
pub const FLAG_SPRINT: u8 = 1 << 0;
/// Move flag: crouch.
pub const FLAG_CROUCH: u8 = 1 << 1;
/// Move flag: jump.
pub const FLAG_JUMP: u8 = 1 << 2;
const FLAGS_DEFINED: u8 = FLAG_SPRINT | FLAG_CROUCH | FLAG_JUMP;

/// Footer magic + `intent_count`, before the 8-byte digest.
const FOOTER_PREFIX_LEN: usize = FOOTER_MAGIC.len() + 8;

/// Quantizes one component: nearest multiple of `1 / Q_SCALE` (ties away from zero), clamped to ±`i16::MAX`,
/// non-finite to [`Q_NON_FINITE`]; `-0.0` becomes `0`. The multiply is exact (power-of-two scale) and `round`
/// is correctly rounded, so the result is the same on every host. Lossy by design — see the module docs for
/// why the live server must act on the quantized value.
pub fn quantize(v: f32) -> i16 {
    if !v.is_finite() {
        return Q_NON_FINITE;
    }
    let max = f32::from(i16::MAX);
    (v * Q_SCALE).round().clamp(-max, max) as i16
}

/// The inverse of [`quantize`] on its range: one exact division, or NaN for [`Q_NON_FINITE`].
pub fn dequantize(q: i16) -> f32 {
    if q == Q_NON_FINITE {
        f32::NAN
    } else {
        f32::from(q) / Q_SCALE
    }
}

/// Quantizes a move input for recording.
pub fn quantize_move(input: &MoveInput) -> ([i16; 2], u8) {
    let flags = (u8::from(input.sprint) * FLAG_SPRINT)
        | (u8::from(input.crouch) * FLAG_CROUCH)
        | (u8::from(input.jump) * FLAG_JUMP);
    ([quantize(input.wish[0]), quantize(input.wish[1])], flags)
}

/// The move input a recorded `Move` intent stands for. Unsanitised: the driver applies the rules.
pub fn move_input(wish: [i16; 2], flags: u8) -> MoveInput {
    MoveInput {
        wish: [dequantize(wish[0]), dequantize(wish[1])],
        sprint: flags & FLAG_SPRINT != 0,
        crouch: flags & FLAG_CROUCH != 0,
        jump: flags & FLAG_JUMP != 0,
    }
}

/// Quantizes an aim direction for recording. The caller passes a direction; it is not normalised here.
pub fn quantize_aim(dir: Vec3) -> [i16; 3] {
    [quantize(dir.x), quantize(dir.y), quantize(dir.z)]
}

/// The aim direction a recorded `Fire` intent stands for: three exact divisions, no trigonometry. Not
/// normalised and possibly zero or NaN — validating it is the driver's decision.
pub fn aim_vector(aim: [i16; 3]) -> Vec3 {
    Vec3::new(dequantize(aim[0]), dequantize(aim[1]), dequantize(aim[2]))
}

/// What the recording was made against. A host refuses a recording that disagrees (AC-9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingHeader {
    /// `crate::SIM_VERSION` of the recording build.
    pub sim_version: u32,
    /// `strike_proto::PROTOCOL_VERSION`, supplied by the caller (`strike-sim` may not depend on it).
    pub protocol_version: u32,
    /// `strike_data::bundled_hash()`, supplied by the caller.
    pub data_hash: u64,
    /// Tick rate the server ran at.
    pub tick_hz: u32,
    /// Match seed.
    pub seed: u64,
    /// Ticks the match ran. Every intent arrives before this.
    pub tick_count: u32,
    /// Ascending by `id`, 1..=8 entries.
    pub players: Vec<PlayerSlot>,
    /// Scenario name: 1..=64 bytes of `[a-z0-9_-]`.
    pub scenario: String,
}

/// What a client sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntentKind {
    /// Movement wish and stance/jump flags.
    Move {
        /// Wish `[x, z]`, fixed point.
        wish: [i16; 2],
        /// [`FLAG_SPRINT`] | [`FLAG_CROUCH`] | [`FLAG_JUMP`].
        flags: u8,
    },
    /// A shot request.
    Fire {
        /// Weapon id.
        weapon: u16,
        /// Client shot sequence number.
        seq: u32,
        /// Aim direction, fixed point.
        aim: [i16; 3],
    },
    /// A client claiming a position. Always hostile: the server owns position.
    ClaimState {
        /// Claimed position in millimetres.
        position_mm: [i32; 3],
    },
}

impl IntentKind {
    const fn code(&self) -> u8 {
        match self {
            Self::Move { .. } => 0,
            Self::Fire { .. } => 1,
            Self::ClaimState { .. } => 2,
        }
    }
}

/// One received intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Intent {
    /// Server tick on which it arrived.
    pub server_tick: u32,
    /// Who sent it.
    pub player: PlayerId,
    /// The tick the client stamped it with. Untrusted.
    pub intent_tick: u32,
    /// What was sent.
    pub kind: IntentKind,
}

/// A decoded recording.
#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    /// The header as written.
    pub header: RecordingHeader,
    /// Intents in arrival order.
    pub intents: Vec<Intent>,
    /// The verified digest; a decision log replayed from this recording carries it.
    pub digest: u64,
}

fn write_header(out: &mut Vec<u8>, h: &RecordingHeader) {
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&RECORDING_SCHEMA_VERSION.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&h.sim_version.to_le_bytes());
    out.extend_from_slice(&h.protocol_version.to_le_bytes());
    out.extend_from_slice(&h.data_hash.to_le_bytes());
    out.extend_from_slice(&h.tick_hz.to_le_bytes());
    out.extend_from_slice(&h.seed.to_le_bytes());
    out.extend_from_slice(&h.tick_count.to_le_bytes());
    write_roster_and_name(out, &h.players, &h.scenario);
}

/// Structural rules every intent must meet, applied identically by the builder and the decoder.
fn check_intent(
    intent: &Intent,
    header: &RecordingHeader,
    previous_tick: Option<u32>,
) -> Result<(), LogError> {
    if header
        .players
        .binary_search_by_key(&intent.player, |p| p.id)
        .is_err()
    {
        return Err(LogError::PlayerNotInRoster(intent.player));
    }
    if intent.server_tick >= header.tick_count {
        return Err(LogError::IntentAfterEnd {
            server_tick: intent.server_tick,
            tick_count: header.tick_count,
        });
    }
    if let Some(previous) = previous_tick
        && intent.server_tick < previous
    {
        return Err(LogError::IntentOutOfOrder {
            previous,
            next: intent.server_tick,
        });
    }
    if let IntentKind::Move { flags, .. } = intent.kind
        && flags & !FLAGS_DEFINED != 0
    {
        return Err(LogError::IntentFlags(flags));
    }
    Ok(())
}

fn write_intent(b: &mut Vec<u8>, intent: &Intent) {
    b.push(intent.kind.code());
    b.extend_from_slice(&intent.server_tick.to_le_bytes());
    b.extend_from_slice(&intent.player.to_le_bytes());
    b.extend_from_slice(&intent.intent_tick.to_le_bytes());
    match intent.kind {
        IntentKind::Move { wish, flags } => {
            for v in wish {
                b.extend_from_slice(&v.to_le_bytes());
            }
            b.push(flags);
        }
        IntentKind::Fire { weapon, seq, aim } => {
            b.extend_from_slice(&weapon.to_le_bytes());
            b.extend_from_slice(&seq.to_le_bytes());
            for v in aim {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        IntentKind::ClaimState { position_mm } => {
            for v in position_mm {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
}

/// Builds a recording intent by intent, in memory; the caller does any IO.
#[derive(Debug, Clone)]
pub struct RecordingBuilder {
    header: RecordingHeader,
    head: Vec<u8>,
    body: Vec<u8>,
    count: u64,
    last_tick: Option<u32>,
}

impl RecordingBuilder {
    /// Starts a recording. Fails if the roster or scenario name is not one the schema can carry.
    pub fn new(header: &RecordingHeader) -> Result<Self, LogError> {
        validate_roster_and_name(&header.players, &header.scenario)?;
        let mut head = Vec::new();
        write_header(&mut head, header);
        Ok(Self {
            header: header.clone(),
            head,
            body: Vec::new(),
            count: 0,
            last_tick: None,
        })
    }

    /// Appends an intent. Refuses exactly what decoding would refuse, so a builder cannot write a recording
    /// that does not read back.
    pub fn push(&mut self, intent: &Intent) -> Result<(), LogError> {
        check_intent(intent, &self.header, self.last_tick)?;
        write_intent(&mut self.body, intent);
        self.last_tick = Some(intent.server_tick);
        self.count += 1;
        Ok(())
    }

    /// Closes the recording and returns its bytes.
    pub fn finish(self) -> Vec<u8> {
        let mut prefix = Vec::with_capacity(FOOTER_PREFIX_LEN);
        prefix.extend_from_slice(&FOOTER_MAGIC);
        prefix.extend_from_slice(&self.count.to_le_bytes());
        let digest = digest_of(&[&self.head, &self.body, &prefix]);
        let mut out = self.head;
        out.extend_from_slice(&self.body);
        out.extend_from_slice(&prefix);
        out.extend_from_slice(&digest.to_le_bytes());
        out
    }
}

/// Decodes a recording, verifying magic, version, structure, order, count and digest.
///
/// A recording is untrusted input (it may arrive attached to a bug report): this never panics, allocates in
/// proportion to the input length, and names every failure.
pub fn decode(bytes: &[u8]) -> Result<Recording, LogError> {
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
    if version != RECORDING_SCHEMA_VERSION {
        return Err(LogError::UnsupportedSchemaVersion(version));
    }
    if c.u16()? != 0 {
        return Err(LogError::ReservedNotZero);
    }
    let sim_version = c.u32()?;
    let protocol_version = c.u32()?;
    let data_hash = c.u64()?;
    let tick_hz = c.u32()?;
    let seed = c.u64()?;
    let tick_count = c.u32()?;
    let (players, scenario) =
        read_roster_and_name(&mut c, covered.len().saturating_sub(FOOTER_PREFIX_LEN))?;
    let header_end = c.at;
    let header = RecordingHeader {
        sim_version,
        protocol_version,
        data_hash,
        tick_hz,
        seed,
        tick_count,
        players,
        scenario,
    };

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
    let stated_count = fc.u64()?;

    // Decoded to the end of the body, so a count disagreement names the real count; growth is bounded by
    // the body, since every intent consumes at least one byte or fails.
    let mut bc = Cursor {
        bytes: &covered[header_end..body_end],
        at: 0,
    };
    let mut intents: Vec<Intent> = Vec::new();
    while bc.at < bc.bytes.len() {
        let intent = decode_intent(&mut bc)?;
        check_intent(&intent, &header, intents.last().map(|i| i.server_tick))?;
        intents.push(intent);
    }
    let actual = intents.len() as u64;
    if actual != stated_count {
        return Err(LogError::RecordCountMismatch {
            stated: stated_count,
            actual,
        });
    }

    let digest = digest_of(&[
        &covered[..header_end],
        &covered[header_end..body_end],
        &covered[body_end..],
    ]);
    if digest != stated {
        return Err(LogError::DigestMismatch {
            stated,
            actual: digest,
        });
    }
    Ok(Recording {
        header,
        intents,
        digest,
    })
}

fn decode_intent(c: &mut Cursor<'_>) -> Result<Intent, LogError> {
    let code = c.u8()?;
    let server_tick = c.u32()?;
    let player = c.u32()?;
    let intent_tick = c.u32()?;
    let kind = match code {
        0 => IntentKind::Move {
            wish: [c.i16()?, c.i16()?],
            flags: c.u8()?,
        },
        1 => IntentKind::Fire {
            weapon: c.u16()?,
            seq: c.u32()?,
            aim: [c.i16()?, c.i16()?, c.i16()?],
        },
        2 => IntentKind::ClaimState {
            position_mm: [c.i32()?, c.i32()?, c.i32()?],
        },
        other => return Err(LogError::UnknownIntentKind(other)),
    };
    Ok(Intent {
        server_tick,
        player,
        intent_tick,
        kind,
    })
}

/// The host's side of the AC-9 comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostIdentity {
    /// `crate::SIM_VERSION` of this build.
    pub sim_version: u32,
    /// `strike_proto::PROTOCOL_VERSION` of this build.
    pub protocol_version: u32,
    /// `strike_data::bundled_hash()` of this build.
    pub data_hash: u64,
    /// The tick rate this host would run the match at.
    pub tick_hz: u32,
    /// Players the scenario expects.
    pub player_count: usize,
}

/// Which header field disagreed with the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostField {
    /// `sim_version`.
    SimVersion,
    /// `protocol_version`.
    ProtocolVersion,
    /// `data_hash`.
    DataHash,
    /// `tick_hz`.
    TickHz,
    /// Roster length.
    PlayerCount,
}

/// A recording that must not be replayed on this host, naming the field and both values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostMismatch {
    /// The field that disagreed.
    pub field: HostField,
    /// The recording's value.
    pub recording: u64,
    /// The host's value.
    pub host: u64,
}

impl core::fmt::Display for HostMismatch {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "recording {:?} is {:#x}, this host has {:#x}; refusing to replay",
            self.field, self.recording, self.host
        )
    }
}

impl core::error::Error for HostMismatch {}

impl RecordingHeader {
    /// Refuses a recording made against a different build, data set, tick rate or roster size, naming the
    /// first field that disagrees (in the order of [`HostField`]) and both values (AC-9).
    pub fn check_host(&self, host: &HostIdentity) -> Result<(), HostMismatch> {
        let pairs = [
            (
                HostField::SimVersion,
                u64::from(self.sim_version),
                u64::from(host.sim_version),
            ),
            (
                HostField::ProtocolVersion,
                u64::from(self.protocol_version),
                u64::from(host.protocol_version),
            ),
            (HostField::DataHash, self.data_hash, host.data_hash),
            (
                HostField::TickHz,
                u64::from(self.tick_hz),
                u64::from(host.tick_hz),
            ),
            (
                HostField::PlayerCount,
                self.players.len() as u64,
                host.player_count as u64,
            ),
        ];
        match pairs.into_iter().find(|(_, r, h)| r != h) {
            Some((field, recording, host)) => Err(HostMismatch {
                field,
                recording,
                host,
            }),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eventlog::{FNV_OFFSET, fnv1a};

    fn header() -> RecordingHeader {
        RecordingHeader {
            sim_version: crate::SIM_VERSION,
            protocol_version: 7,
            data_hash: 0x0123_4567_89ab_cdef,
            tick_hz: crate::TICK_HZ,
            seed: 42,
            tick_count: 10,
            players: vec![PlayerSlot { id: 1, team: 0 }, PlayerSlot { id: 4, team: 1 }],
            scenario: "open-ground-2p".to_owned(),
        }
    }

    /// One of every kind, extreme values included, in arrival order.
    fn every_kind() -> Vec<Intent> {
        let at = |server_tick, player, intent_tick, kind| Intent {
            server_tick,
            player,
            intent_tick,
            kind,
        };
        vec![
            at(
                0,
                1,
                0,
                IntentKind::Move {
                    wish: [i16::MAX, -i16::MAX],
                    flags: FLAG_SPRINT | FLAG_JUMP,
                },
            ),
            at(
                0,
                4,
                u32::MAX,
                IntentKind::Move {
                    wish: [Q_NON_FINITE, 0],
                    flags: 0,
                },
            ),
            at(
                3,
                1,
                2,
                IntentKind::Fire {
                    weapon: u16::MAX,
                    seq: u32::MAX,
                    aim: [0, Q_NON_FINITE, i16::MAX],
                },
            ),
            at(
                9,
                4,
                9,
                IntentKind::ClaimState {
                    position_mm: [i32::MIN, 0, i32::MAX],
                },
            ),
        ]
    }

    fn encode(h: &RecordingHeader, intents: &[Intent]) -> Vec<u8> {
        let mut b = RecordingBuilder::new(h).expect("valid header");
        for i in intents {
            b.push(i).expect("structurally valid intent");
        }
        b.finish()
    }

    /// A recording assembled from parts with a correct digest, so a test reaches the check it targets.
    fn sealed(h: &RecordingHeader, body: &[u8], count: u64) -> Vec<u8> {
        let mut head = Vec::new();
        write_header(&mut head, h);
        let mut prefix = FOOTER_MAGIC.to_vec();
        prefix.extend_from_slice(&count.to_le_bytes());
        let digest = digest_of(&[&head, body, &prefix]);
        let mut out = head;
        out.extend_from_slice(body);
        out.extend_from_slice(&prefix);
        out.extend_from_slice(&digest.to_le_bytes());
        out
    }

    fn body_of(intents: &[Intent]) -> Vec<u8> {
        let mut b = Vec::new();
        for i in intents {
            write_intent(&mut b, i);
        }
        b
    }

    #[test]
    fn fixed_point_intents_round_trip_exactly() {
        let h = header();
        let rec = decode(&encode(&h, &every_kind())).expect("round trip");
        assert_eq!(rec.header, h);
        assert_eq!(rec.intents, every_kind());

        // Every representable value survives quantize ∘ dequantize unchanged, so a recording made from
        // decoded inputs re-encodes to the same bytes.
        for q in i16::MIN..=i16::MAX {
            let back = quantize(dequantize(q));
            assert_eq!(back, q, "{q} did not survive");
        }

        // A move input survives the trip through quantization, flags included.
        let input = MoveInput {
            wish: [0.75, -0.5],
            sprint: true,
            crouch: false,
            jump: true,
        };
        let (wish, flags) = quantize_move(&input);
        assert_eq!(move_input(wish, flags), input);

        // The AC-9 header fields are carried verbatim.
        let host = HostIdentity {
            sim_version: h.sim_version,
            protocol_version: h.protocol_version,
            data_hash: h.data_hash,
            tick_hz: h.tick_hz,
            player_count: h.players.len(),
        };
        assert_eq!(rec.header.check_host(&host), Ok(()));
    }

    #[test]
    fn quantization_rounds_to_nearest_clamps_and_marks_non_finite() {
        assert_eq!(quantize(0.0), 0);
        assert_eq!(quantize(-0.0), 0);
        assert_eq!(quantize(1.0), 16_384);
        assert_eq!(quantize(-1.0), -16_384);
        let lsb = 1.0 / Q_SCALE;
        assert_eq!(quantize(lsb * 0.49), 0);
        assert_eq!(quantize(lsb * 0.5), 1, "ties round away from zero");
        assert_eq!(quantize(-lsb * 0.5), -1);
        // Clamped symmetrically, so `Q_NON_FINITE` is never produced by a finite value.
        assert_eq!(quantize(2.0), i16::MAX);
        assert_eq!(quantize(-2.0), -i16::MAX);
        assert_eq!(quantize(f32::MAX), i16::MAX);
        assert_eq!(quantize(f32::MIN), -i16::MAX);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(quantize(bad), Q_NON_FINITE);
        }
        assert!(dequantize(Q_NON_FINITE).is_nan());
        // An oversized wish stays oversized, so the driver's sanitiser sees the hostile value.
        let ([x, z], _) = quantize_move(&MoveInput {
            wish: [1.5, 1.5],
            ..MoveInput::default()
        });
        assert!(dequantize(x) > 1.0 && dequantize(z) > 1.0);
    }

    #[test]
    fn fixed_point_aim_decodes_without_trigonometry() {
        // Exact: the decoded components are the fixed-point values divided by a power of two.
        for q in [0, 1, -1, 8_192, -16_384, i16::MAX, -i16::MAX] {
            let v = aim_vector([q, q, q]);
            assert_eq!(v.x.to_bits(), (f32::from(q) / 16_384.0).to_bits());
            assert_eq!(v, Vec3::new(v.x, v.x, v.x));
        }
        let unit = aim_vector(quantize_aim(Vec3::new(0.0, 0.0, 1.0)));
        assert_eq!(unit, Vec3::new(0.0, 0.0, 1.0));

        // Hard-coded bit patterns, so this does not merely restate `dequantize`'s formula.
        assert_eq!(dequantize(1).to_bits(), 0x3880_0000, "2^-14");
        assert_eq!(dequantize(-16_384), -1.0);
        assert_eq!(dequantize(8_192).to_bits(), 0x3f00_0000, "0.5");
        assert_eq!(dequantize(i16::MAX).to_bits(), 0x3fff_fe00, "2 - 2^-14");
        for q in [1i16, -1, 3, 12_345, i16::MAX, -i16::MAX] {
            assert_eq!(dequantize(q) * Q_SCALE, f32::from(q), "{q} is not exact");
        }

        // Tripwire for this module (the crate-wide AC-3 scan is the driver's test, PR-2). Tokens are built at
        // run time so this test's own text cannot match, and the cut is at the test module itself.
        let source = include_str!("recording.rs");
        let cut = ["#[cfg(test)]\nmod ", "tests {"].concat();
        let production = source.split(cut.as_str()).next().unwrap();
        assert!(
            production.len() < source.len(),
            "test-module marker not found"
        );
        for name in [
            "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "exp", "exp2", "ln", "log",
            "log2", "log10", "powf", "powi", "hypot", "cbrt", "mul_add", "sin_cos",
        ] {
            for call in [format!(".{name}("), format!("::{name}(")] {
                assert!(!production.contains(&call), "recording.rs calls {name}");
            }
        }
        for api in [
            "HashMap",
            "HashSet",
            "DefaultHasher",
            "RandomState",
            "SystemTime",
            "Instant",
            "std::fs",
            "std::net",
            "std::env",
            "EPSILON",
        ] {
            assert!(!production.contains(api), "recording.rs uses {api}");
        }
    }

    #[test]
    fn golden_recording_matches_the_documented_bytes() {
        let h = RecordingHeader {
            sim_version: 1,
            protocol_version: 2,
            data_hash: 0x0102_0304_0506_0708,
            tick_hz: 30,
            seed: 9,
            tick_count: 4,
            players: vec![PlayerSlot { id: 5, team: 1 }],
            scenario: "g".to_owned(),
        };
        let bytes = encode(
            &h,
            &[
                Intent {
                    server_tick: 1,
                    player: 5,
                    intent_tick: 1,
                    kind: IntentKind::Move {
                        wish: [quantize(-1.0), quantize(0.5)],
                        flags: FLAG_CROUCH,
                    },
                },
                Intent {
                    server_tick: 2,
                    player: 5,
                    intent_tick: 2,
                    kind: IntentKind::Fire {
                        weapon: 3,
                        seq: 1,
                        aim: quantize_aim(Vec3::new(0.0, 0.0, 1.0)),
                    },
                },
            ],
        );
        #[rustfmt::skip]
        let expected_covered: &[u8] = &[
            b'S', b'T', b'R', b'K', b'-', b'R', b'E', b'C', // magic
            0x01, 0x00,                                     // schema version 1
            0x00, 0x00,                                     // reserved
            0x01, 0x00, 0x00, 0x00,                         // sim_version
            0x02, 0x00, 0x00, 0x00,                         // protocol_version
            0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, // data_hash
            0x1e, 0x00, 0x00, 0x00,                         // tick_hz 30
            0x09, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // seed
            0x04, 0x00, 0x00, 0x00,                         // tick_count
            0x01, 0x05, 0x00, 0x00, 0x00, 0x01,             // roster: player 5, team 1
            0x01, b'g',                                     // scenario "g"
            // Move: kind, server_tick 1, player 5, intent_tick 1, wish -1.0 / 0.5, crouch
            0x00, 0x01, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
            0x00, 0xc0, 0x00, 0x20, 0x02,
            // Fire: kind, server_tick 2, player 5, intent_tick 2, weapon 3, seq 1, aim (0, 0, 1.0)
            0x01, 0x02, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00,
            0x03, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x40,
            b'E', b'N', b'D', b'R',                         // footer magic
            0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // intent_count
        ];
        let (covered, digest) = bytes.split_at(bytes.len() - 8);
        assert_eq!(covered, expected_covered);
        let digest = u64::from_le_bytes(digest.try_into().unwrap());
        assert_eq!(digest, GOLDEN_DIGEST, "digest {digest:#018x}");
        // The construction, by hand: FNV-1a-64 over each part's length then its bytes.
        let (header_end, body_end) = (52, 52 + 18 + 25);
        let mut by_hand = FNV_OFFSET;
        for part in [
            &covered[..header_end],
            &covered[header_end..body_end],
            &covered[body_end..],
        ] {
            by_hand = fnv1a(by_hand, &(part.len() as u64).to_le_bytes());
            by_hand = fnv1a(by_hand, part);
        }
        assert_eq!(by_hand, GOLDEN_DIGEST);
    }

    const GOLDEN_DIGEST: u64 = 0xc0eb_be91_cc29_949b;

    #[test]
    fn the_digest_covers_every_header_field_and_the_body_order() {
        let base = header();
        let digest = |h: &RecordingHeader, i: &[Intent]| decode(&encode(h, i)).unwrap().digest;
        let reference = digest(&base, &every_kind());
        type Vary = (&'static str, fn(&mut RecordingHeader));
        let vary: [Vary; 10] = [
            ("sim_version", |h| h.sim_version += 1),
            ("protocol_version", |h| h.protocol_version += 1),
            ("data_hash", |h| h.data_hash ^= 1),
            ("tick_hz", |h| h.tick_hz += 1),
            ("seed", |h| h.seed ^= 1),
            ("tick_count", |h| h.tick_count += 1),
            ("team", |h| h.players[0].team ^= 1),
            ("player id", |h| h.players[1].id += 1),
            ("roster length", |h| {
                h.players.push(PlayerSlot { id: 9, team: 0 })
            }),
            ("scenario", |h| h.scenario.push('x')),
        ];
        for (what, mutate) in vary {
            let mut h = base.clone();
            mutate(&mut h);
            let mut intents = every_kind();
            // Keep the intents valid for a changed roster.
            for i in &mut intents {
                if h.players.binary_search_by_key(&i.player, |p| p.id).is_err() {
                    i.player = h.players[0].id;
                }
            }
            assert_ne!(digest(&h, &intents), reference, "digest ignored {what}");
        }
        // Same tick, swapped arrival order: still a valid recording, a different one.
        let mut swapped = every_kind();
        swapped.swap(0, 1);
        assert_ne!(digest(&base, &swapped), reference, "order");
        let mut fewer = every_kind();
        fewer.pop();
        assert_ne!(digest(&base, &fewer), reference, "length");
    }

    #[test]
    fn the_builder_refuses_what_decoding_refuses() {
        let h = header();
        let mut b = RecordingBuilder::new(&h).unwrap();
        let mv = |server_tick, player, flags| Intent {
            server_tick,
            player,
            intent_tick: 0,
            kind: IntentKind::Move {
                wish: [0, 0],
                flags,
            },
        };
        assert_eq!(b.push(&mv(5, 1, 0)), Ok(()));
        assert_eq!(
            b.push(&mv(4, 1, 0)),
            Err(LogError::IntentOutOfOrder {
                previous: 5,
                next: 4
            })
        );
        assert_eq!(b.push(&mv(5, 2, 0)), Err(LogError::PlayerNotInRoster(2)));
        assert_eq!(
            b.push(&mv(10, 1, 0)),
            Err(LogError::IntentAfterEnd {
                server_tick: 10,
                tick_count: 10
            })
        );
        assert_eq!(b.push(&mv(5, 1, 0x08)), Err(LogError::IntentFlags(0x08)));
        // A refused intent writes nothing: the recording still decodes with one intent.
        assert_eq!(decode(&b.finish()).unwrap().intents.len(), 1);

        let mut bad = h.clone();
        bad.players = vec![PlayerSlot { id: 4, team: 0 }, PlayerSlot { id: 1, team: 0 }];
        assert_eq!(
            RecordingBuilder::new(&bad).map(|_| ()),
            Err(LogError::RosterNotSorted)
        );
        bad = h.clone();
        bad.scenario = "Open Ground".to_owned();
        assert_eq!(
            RecordingBuilder::new(&bad).map(|_| ()),
            Err(LogError::ScenarioName)
        );
    }

    #[test]
    fn malformed_recordings_are_rejected() {
        let h = header();
        let good = encode(&h, &every_kind());
        let patched = |at: usize, bytes: &[u8]| {
            let mut v = good.clone();
            v[at..at + bytes.len()].copy_from_slice(bytes);
            decode(&v)
        };
        assert_eq!(patched(0, b"X"), Err(LogError::BadMagic));
        // A real decision log is not a recording, and a recording is not a decision log.
        let log = crate::eventlog::LogBuilder::new(&crate::eventlog::LogHeader {
            stream_kind: crate::eventlog::StreamKind::Decisions,
            sim_version: h.sim_version,
            protocol_version: h.protocol_version,
            data_hash: h.data_hash,
            tick_hz: h.tick_hz,
            seed: h.seed,
            recording_digest: 0,
            tick_count: h.tick_count,
            trace_stride: 0,
            players: h.players.clone(),
            scenario: h.scenario.clone(),
        })
        .unwrap()
        .finish();
        assert!(crate::eventlog::decode(&log).is_ok());
        assert_eq!(decode(&log), Err(LogError::BadMagic));
        assert_eq!(crate::eventlog::decode(&good), Err(LogError::BadMagic));
        assert_eq!(
            patched(8, &2u16.to_le_bytes()),
            Err(LogError::UnsupportedSchemaVersion(2))
        );
        assert_eq!(patched(10, &[1]), Err(LogError::ReservedNotZero));

        let intents = every_kind();
        let n = intents.len() as u64;
        let with_body = |body: &[u8], count: u64| decode(&sealed(&h, body, count));

        let mut body = body_of(&intents[..1]);
        body[0] = 3;
        assert_eq!(with_body(&body, 1), Err(LogError::UnknownIntentKind(3)));

        let mut body = body_of(&intents[..1]);
        *body.last_mut().unwrap() = 0x80;
        assert_eq!(with_body(&body, 1), Err(LogError::IntentFlags(0x80)));

        let mut reversed = intents.clone();
        reversed.reverse();
        assert_eq!(
            with_body(&body_of(&reversed), n),
            Err(LogError::IntentOutOfOrder {
                previous: 9,
                next: 3
            })
        );

        let mut stranger = intents[0];
        stranger.player = 2;
        assert_eq!(
            with_body(&body_of(&[stranger]), 1),
            Err(LogError::PlayerNotInRoster(2))
        );

        let mut late = intents[0];
        late.server_tick = h.tick_count;
        assert_eq!(
            with_body(&body_of(&[late]), 1),
            Err(LogError::IntentAfterEnd {
                server_tick: 10,
                tick_count: 10
            })
        );

        let body = body_of(&intents);
        for stated in [0, n - 1, n + 1, u64::MAX] {
            assert_eq!(
                with_body(&body, stated),
                Err(LogError::RecordCountMismatch { stated, actual: n })
            );
        }
        assert_eq!(
            with_body(&body[..body.len() - 1], n),
            Err(LogError::Truncated)
        );

        // Roster and name: the shared rules, reached through a sealed header the builder would refuse.
        let on_wire = |mutate: fn(&mut RecordingHeader)| {
            let mut bad = h.clone();
            mutate(&mut bad);
            decode(&sealed(&bad, &[], 0))
        };
        assert_eq!(
            on_wire(|b| b.players[1].id = 1),
            Err(LogError::RosterNotSorted)
        );
        assert_eq!(
            on_wire(|b| b.players.clear()),
            Err(LogError::PlayerCount(0))
        );
        assert_eq!(
            on_wire(|b| b.scenario = "../x".to_owned()),
            Err(LogError::ScenarioName)
        );
        let mut overrun = sealed(&h, &[], 0);
        let name_len_at = 44 + 1 + 5 * h.players.len();
        assert_eq!(usize::from(overrun[name_len_at]), h.scenario.len());
        overrun[name_len_at] = 64;
        assert_eq!(decode(&overrun), Err(LogError::LengthOverrun));

        let mut no_footer = good.clone();
        no_footer[good.len() - 8 - FOOTER_PREFIX_LEN] = b'X';
        assert_eq!(decode(&no_footer), Err(LogError::BadFooterMagic));

        let mut tampered = good.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(matches!(
            decode(&tampered),
            Err(LogError::DigestMismatch { .. })
        ));

        for cut in [0, 7, 8, 30, good.len() - 1] {
            assert!(decode(&good[..cut]).is_err(), "cut at {cut} was accepted");
        }
    }

    #[test]
    fn a_mismatched_host_is_named_with_both_values() {
        let h = header();
        let host = HostIdentity {
            sim_version: h.sim_version,
            protocol_version: h.protocol_version,
            data_hash: h.data_hash,
            tick_hz: h.tick_hz,
            player_count: h.players.len(),
        };
        assert_eq!(h.check_host(&host), Ok(()));
        let cases: [(HostField, HostIdentity); 5] = [
            (
                HostField::SimVersion,
                HostIdentity {
                    sim_version: 99,
                    ..host
                },
            ),
            (
                HostField::ProtocolVersion,
                HostIdentity {
                    protocol_version: 99,
                    ..host
                },
            ),
            (
                HostField::DataHash,
                HostIdentity {
                    data_hash: 99,
                    ..host
                },
            ),
            (
                HostField::TickHz,
                HostIdentity {
                    tick_hz: 99,
                    ..host
                },
            ),
            (
                HostField::PlayerCount,
                HostIdentity {
                    player_count: 99,
                    ..host
                },
            ),
        ];
        for (field, other) in cases {
            let err = h.check_host(&other).unwrap_err();
            assert_eq!(err.field, field);
            assert_eq!(err.host, 99);
            assert_ne!(err.recording, 99);
            assert!(err.to_string().contains(&format!("{field:?}")));
        }
    }

    proptest::proptest! {
        // AC-1 / security: a sealed header around an arbitrary body and count, plus fully arbitrary bytes.
        // A named error or a recording; never a panic, never more intents than the body could hold.
        #[test]
        fn prop_decode_never_panics_on_arbitrary_bytes(
            body in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..512),
            count in proptest::prelude::any::<u64>(),
            raw in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..256),
        ) {
            if let Ok(rec) = decode(&sealed(&header(), &body, count)) {
                proptest::prop_assert_eq!(rec.intents.len() as u64, count);
                proptest::prop_assert!(rec.intents.len() <= body.len() / 18);
            }
            let _ = decode(&raw);
        }

        // Mutations of a valid recording reach every later check. Whatever decodes is canonical: the builder
        // accepts its intents and re-encodes it to the same bytes.
        #[test]
        fn prop_mutated_recordings_are_rejected_or_canonical(
            edits in proptest::collection::vec(
                (0u8..3, proptest::prelude::any::<usize>(), proptest::prelude::any::<u8>()),
                1..4,
            ),
        ) {
            let mut bytes = encode(&header(), &every_kind());
            for (op, at, value) in edits {
                let at = at % (bytes.len() + 1);
                match op {
                    0 if at < bytes.len() => bytes[at] ^= value | 1,
                    1 => bytes.truncate(at),
                    _ => bytes.insert(at, value),
                }
            }
            if let Ok(rec) = decode(&bytes) {
                let mut b = RecordingBuilder::new(&rec.header).expect("decoded header is valid");
                for i in &rec.intents {
                    b.push(i).expect("decoded intent is valid");
                }
                proptest::prop_assert_eq!(b.finish(), bytes);
            }
        }
    }
}

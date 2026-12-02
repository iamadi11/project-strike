//! Join handshake rules: what a host decides when a client says `Hello`.
//!
//! Transport- and encoding-independent (contract: `docs/contracts/join-handshake.yaml`). `strike-net` owns
//! sockets and the wire format; this module owns the decision, so every host (phone, PC, headless) admits
//! players the same way (AGENTS.md invariants 2, 5 and 6).
//!
//! Notes for the encoding task (strike-net):
//! - `Hello::protocol_version` and the `ProtocolMismatch` reject (code 0 + host/client `u32`) must keep the
//!   same layout **forever**, or a mismatched client cannot even read why it was rejected. Every other
//!   reason travels as its [`RejectReason::code`]; unknown codes decode to [`RejectReason::Unknown`].
//! - The decoder must enforce every byte cap here (`MAX_CONTENT_ENTRIES`, `MAX_CONTENT_ID_BYTES`,
//!   `MAX_NAME_BYTES`, `MAX_PASSWORD_BYTES`) **before allocating**. The checks in [`decide`] run on an
//!   already-decoded `Hello`, so on their own they do not prevent memory-exhaustion DoS.

use std::collections::BTreeMap;
use std::fmt;

/// Room size limit (PRODUCT.md: up to 8 players).
pub const MAX_PLAYERS: u8 = 8;
/// Most content entries a `Hello` may carry; also the most a room may require.
pub const MAX_CONTENT_ENTRIES: usize = 64;
/// Longest content id, in bytes.
pub const MAX_CONTENT_ID_BYTES: usize = 64;
/// Longest player name. Names are ASCII-only in v1, so bytes == chars.
pub const MAX_NAME_BYTES: usize = 16;
/// Longest room password, in bytes. A longer client password is a `MalformedHello`.
pub const MAX_PASSWORD_BYTES: usize = 64;

/// Gameplay-critical content id, e.g. `"map.depot@3"`.
pub type ContentId = String;
/// 32-byte content hash (BLAKE3 or SHA-256, ARCHITECTURE.md §8).
pub type ContentHash = [u8; 32];
/// Player slot in a room, `0..capacity`.
pub type PlayerId = u8;
/// Host-chosen match identifier.
pub type MatchId = u64;
/// Simulation tick. ponytail: mirrors `strike_sim::Tick`; use that once strike-proto depends on strike-sim.
pub type Tick = u64;

/// App version (SemVer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AppVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl AppVersion {
    /// v1 rule: major.minor must match, patch may differ (NETWORKING.md §3 compares major.minor;
    /// ARCHITECTURE.md §8 leaves the app rule open). This is safe only because the things that actually
    /// decide compatibility are checked exactly and separately: wire (`protocol_version`), gameplay rules
    /// (`sim_version`, which any gameplay-affecting code change must bump) and data (`gameplay_data_version`).
    pub fn compatible_with(&self, other: &AppVersion) -> bool {
        self.major == other.major && self.minor == other.minor
    }
}

impl fmt::Display for AppVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Client → host: first message of a join. Untrusted input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    pub protocol_version: u32,
    pub app_version: AppVersion,
    /// `strike_sim::SIM_VERSION` of the client build; must equal the host's.
    pub sim_version: u32,
    /// Content hash of the bundled gameplay data (`strike_data::bundled_hash()`, FNV-1a 64 over
    /// `assets/data/**`); must equal the host's. NOT `strike_data::DATA_VERSION`, which is only the schema
    /// number of the data files: two builds with the same schema but different values must not match.
    pub gameplay_data_version: u64,
    /// Content the client has installed, id → hash. May include more than the host requires.
    pub content: BTreeMap<ContentId, ContentHash>,
    /// Guest player name (no accounts on LAN).
    pub player_name: String,
}

/// Host → client: you're in. Snapshot payload comes with the wire format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accept {
    pub match_id: MatchId,
    pub assigned_player_id: PlayerId,
    pub server_tick: Tick,
}

/// Host → client: you're not in, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reject {
    pub reason: RejectReason,
}

/// Why a join was refused. Each variant has a frozen wire [`code`](Self::code); precedence is in [`decide`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RejectReason {
    ProtocolMismatch {
        host: u32,
        client: u32,
    },
    /// Hello exceeds the size bounds; probably a bug or abuse.
    MalformedHello,
    AppVersionMismatch {
        host: AppVersion,
        client: AppVersion,
    },
    /// No numbers: the data version is a hash, meaningless to players.
    DataVersionMismatch,
    /// Required content the client doesn't have (host ids, sorted).
    MissingContent {
        ids: Vec<ContentId>,
    },
    /// Required content the client has with a different hash (host ids, sorted).
    ContentMismatch {
        ids: Vec<ContentId>,
    },
    RoomFull,
    WrongPassword,
    InvalidName,
    SimVersionMismatch {
        host: u32,
        client: u32,
    },
    /// The host's own `RoomState` failed [`RoomState::validate`]; fail closed.
    HostMisconfigured,
    /// A code this build doesn't know (sent by a newer host).
    Unknown {
        code: u16,
    },
}

impl RejectReason {
    /// Frozen wire code. Never renumber; new reasons take the next free number.
    pub fn code(&self) -> u16 {
        match self {
            Self::ProtocolMismatch { .. } => 0,
            Self::MalformedHello => 1,
            Self::AppVersionMismatch { .. } => 2,
            Self::DataVersionMismatch => 3,
            Self::MissingContent { .. } => 4,
            Self::ContentMismatch { .. } => 5,
            Self::RoomFull => 6,
            Self::WrongPassword => 7,
            Self::InvalidName => 8,
            Self::SimVersionMismatch { .. } => 9,
            Self::HostMisconfigured => 10,
            Self::Unknown { code } => *code,
        }
    }

    /// Player-facing text: what went wrong and what to do next.
    pub fn user_message(&self) -> String {
        match self {
            Self::ProtocolMismatch { host, client } => format!(
                "Host uses network protocol v{host}, you have v{client} — update both to the latest version."
            ),
            Self::MalformedHello => {
                "The host couldn't read your join request — update both to the latest version and try again."
                    .into()
            }
            Self::AppVersionMismatch { host, client } => {
                format!("Host is on {host}, you're on {client} — update both to the latest version.")
            }
            Self::SimVersionMismatch { host, client } => format!(
                "Host runs game rules v{host}, you have v{client} — update both to the latest version."
            ),
            Self::DataVersionMismatch => {
                "Your game data doesn't match the host's — update both to the latest version.".into()
            }
            Self::MissingContent { ids } => format!(
                "You're missing content this match needs ({}) — download it, then join again.",
                ids.join(", ")
            ),
            Self::ContentMismatch { ids } => format!(
                "Your copy of {} differs from the host's — update both or re-download it, then join again.",
                ids.join(", ")
            ),
            Self::RoomFull => "This room is full — wait for a free slot or join another room.".into(),
            Self::WrongPassword => "Wrong room password — check it with the host and try again.".into(),
            Self::InvalidName => format!(
                "That player name can't be used — use 1–{MAX_NAME_BYTES} characters from A–Z, a–z, 0–9, \
                 space, - _ . that start and end with a letter or digit, with no double spaces."
            ),
            Self::HostMisconfigured => {
                "The host's room settings are invalid — ask the host to close and recreate the room.".into()
            }
            Self::Unknown { code } => format!(
                "The host refused the join for a reason this version doesn't know (code {code}) — \
                 update to the latest version."
            ),
        }
    }
}

/// Host-side state the decision needs. Built by the host; checked by [`RoomState::validate`].
///
/// Everything here except `password` is effectively public (like a LAN discovery advert): the reject
/// reasons reveal versions, required content ids and whether the room is full to anyone who asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomState {
    pub protocol_version: u32,
    pub app_version: AppVersion,
    pub sim_version: u32,
    /// The host's `strike_data::bundled_hash()` (see [`Hello::gameplay_data_version`]).
    pub gameplay_data_version: u64,
    /// Gameplay-critical content every player must match (invariant 5).
    pub required_content: BTreeMap<ContentId, ContentHash>,
    /// Slots offered, `1..=MAX_PLAYERS`.
    pub capacity: u8,
    /// Player ids already in the room: unique, each `< capacity`.
    pub players: Vec<PlayerId>,
    /// `None` and `Some("")` both mean "no password".
    pub password: Option<String>,
    pub match_id: MatchId,
    pub tick: Tick,
}

/// Why a [`RoomState`] is unusable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomError {
    CapacityOutOfRange,
    TooManyRequiredContent,
    ContentIdTooLong,
    PasswordTooLong,
    PlayerIdOutOfRange,
    DuplicatePlayer,
}

impl RoomState {
    /// Rejects states that would make [`decide`] wrong: requirements no client could send, slots beyond
    /// 8, or a player list that lets extra players in. The host should call this when it builds the room;
    /// `decide` calls it again and fails closed.
    pub fn validate(&self) -> Result<(), RoomError> {
        if !(1..=MAX_PLAYERS).contains(&self.capacity) {
            return Err(RoomError::CapacityOutOfRange);
        }
        if self.required_content.len() > MAX_CONTENT_ENTRIES {
            return Err(RoomError::TooManyRequiredContent);
        }
        if self
            .required_content
            .keys()
            .any(|id| id.len() > MAX_CONTENT_ID_BYTES)
        {
            return Err(RoomError::ContentIdTooLong);
        }
        if self
            .password
            .as_ref()
            .is_some_and(|p| p.len() > MAX_PASSWORD_BYTES)
        {
            return Err(RoomError::PasswordTooLong);
        }
        // Terminates within capacity + 1 entries: one more must be out of range or a duplicate.
        for (i, id) in self.players.iter().enumerate() {
            if *id >= self.capacity {
                return Err(RoomError::PlayerIdOutOfRange);
            }
            if self.players[..i].contains(id) {
                return Err(RoomError::DuplicatePlayer);
            }
        }
        Ok(())
    }
}

/// Decides whether `hello` may join `room`. Pure and deterministic; never panics.
///
/// Precedence (first failing check wins):
/// 1. host room invalid → `HostMisconfigured` (fail closed, nothing below is trustworthy);
/// 2. protocol (nothing else in the hello can be trusted to mean the same thing);
/// 3. size bounds incl. password bytes → `MalformedHello` (stop work on oversized input early);
/// 4. name (the client's own input, a fix in the join dialog);
/// 5. app version, sim version, data version (need an update);
/// 6. missing content, then mismatched content (need a download);
/// 7. capacity;
/// 8. password — **last**, so a correct password can only ever produce a real, visible join. If any check
///    came after it, "right password → that check's reason, wrong password → `WrongPassword`" would let
///    anyone confirm the password without joining. Consequence: room metadata (versions, required content
///    ids, full or not) is public, like a LAN discovery advert.
///
/// ponytail: plain `==` on the password. LAN is friends mode; rate-limit join attempts in strike-net, and
/// use a constant-time compare if passwords ever guard anything online.
pub fn decide(
    room: &RoomState,
    hello: &Hello,
    password: Option<&str>,
) -> Result<Accept, RejectReason> {
    if room.validate().is_err() {
        return Err(RejectReason::HostMisconfigured);
    }
    if hello.protocol_version != room.protocol_version {
        return Err(RejectReason::ProtocolMismatch {
            host: room.protocol_version,
            client: hello.protocol_version,
        });
    }
    let oversized = hello.content.len() > MAX_CONTENT_ENTRIES
        || hello
            .content
            .keys()
            .any(|id| id.len() > MAX_CONTENT_ID_BYTES)
        || password.is_some_and(|p| p.len() > MAX_PASSWORD_BYTES);
    if oversized {
        return Err(RejectReason::MalformedHello);
    }
    if !is_valid_player_name(&hello.player_name) {
        return Err(RejectReason::InvalidName);
    }
    if !room.app_version.compatible_with(&hello.app_version) {
        return Err(RejectReason::AppVersionMismatch {
            host: room.app_version,
            client: hello.app_version,
        });
    }
    if hello.sim_version != room.sim_version {
        return Err(RejectReason::SimVersionMismatch {
            host: room.sim_version,
            client: hello.sim_version,
        });
    }
    if hello.gameplay_data_version != room.gameplay_data_version {
        return Err(RejectReason::DataVersionMismatch);
    }

    let (mut missing, mut mismatched) = (Vec::new(), Vec::new());
    for (id, hash) in &room.required_content {
        match hello.content.get(id) {
            None => missing.push(id.clone()),
            Some(theirs) if theirs != hash => mismatched.push(id.clone()),
            Some(_) => {}
        }
    }
    if !missing.is_empty() {
        return Err(RejectReason::MissingContent { ids: missing });
    }
    if !mismatched.is_empty() {
        return Err(RejectReason::ContentMismatch { ids: mismatched });
    }

    let Some(slot) = (0..room.capacity).find(|id| !room.players.contains(id)) else {
        return Err(RejectReason::RoomFull);
    };
    // `None` == `Some("")` on both sides.
    let expected = room.password.as_deref().unwrap_or("");
    if !expected.is_empty() && password.unwrap_or("") != expected {
        return Err(RejectReason::WrongPassword);
    }
    Ok(Accept {
        match_id: room.match_id,
        assigned_player_id: slot,
        server_tick: room.tick,
    })
}

/// v1 rule: 1..=16 chars from `A-Z a-z 0-9`, space, `-`, `_`, `.`; first and last char a letter or digit;
/// no two consecutive spaces.
///
/// ponytail: ASCII only. Unicode names need general-category data and normalisation (invisible fillers,
/// stacked combining marks, look-alikes) that std doesn't have — a future ADR. If non-ASCII names are ever
/// allowed, the UI must render them with bidi isolation.
pub fn is_valid_player_name(name: &str) -> bool {
    let b = name.as_bytes();
    if b.len() > MAX_NAME_BYTES {
        return false;
    }
    let (Some(first), Some(last)) = (b.first(), b.last()) else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && last.is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b' ' | b'-' | b'_' | b'.'))
        && !name.contains("  ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn hash(b: u8) -> ContentHash {
        [b; 32]
    }

    fn v(major: u32, minor: u32, patch: u32) -> AppVersion {
        AppVersion {
            major,
            minor,
            patch,
        }
    }

    /// Host requirements: protocol 1, app 1.2.0, sim 4, data 7, map.depot=1s, rules.tdm=2s, 8 slots,
    /// no password.
    fn room() -> RoomState {
        RoomState {
            protocol_version: 1,
            app_version: v(1, 2, 0),
            sim_version: 4,
            gameplay_data_version: 7,
            required_content: [("map.depot".into(), hash(1)), ("rules.tdm".into(), hash(2))].into(),
            capacity: 8,
            players: vec![],
            password: None,
            match_id: 42,
            tick: 1_000,
        }
    }

    /// Written out literally (not derived from `room()`) so expectations come from the spec.
    fn hello() -> Hello {
        Hello {
            protocol_version: 1,
            app_version: v(1, 2, 0),
            sim_version: 4,
            gameplay_data_version: 7,
            content: [("map.depot".into(), hash(1)), ("rules.tdm".into(), hash(2))].into(),
            player_name: "Ava".into(),
        }
    }

    fn accept(slot: PlayerId) -> Result<Accept, RejectReason> {
        Ok(Accept {
            match_id: 42,
            assigned_player_id: slot,
            server_tick: 1_000,
        })
    }

    #[test]
    fn ac1_matching_hello_is_accepted_with_lowest_free_slot() {
        assert_eq!(decide(&room(), &hello(), None), accept(0));
        let r = RoomState {
            players: vec![0, 1, 3],
            ..room()
        };
        assert_eq!(decide(&r, &hello(), None), accept(2));
        let r = RoomState {
            players: vec![6, 0, 5, 1, 4, 2, 3],
            ..room()
        };
        assert_eq!(decide(&r, &hello(), None), accept(7));
    }

    #[test]
    fn ac2_protocol_must_match_exactly() {
        for client in [0, 2, u32::MAX] {
            let h = Hello {
                protocol_version: client,
                ..hello()
            };
            assert_eq!(
                decide(&room(), &h, None),
                Err(RejectReason::ProtocolMismatch { host: 1, client })
            );
        }
    }

    #[test]
    fn ac3_app_major_minor_must_match_patch_may_differ() {
        for client in [v(2, 2, 0), v(0, 2, 0), v(1, 3, 0), v(1, 1, 9)] {
            let h = Hello {
                app_version: client,
                ..hello()
            };
            assert_eq!(
                decide(&room(), &h, None),
                Err(RejectReason::AppVersionMismatch {
                    host: v(1, 2, 0),
                    client
                })
            );
        }
        for patch in [1, 7, u32::MAX] {
            let h = Hello {
                app_version: v(1, 2, patch),
                ..hello()
            };
            assert_eq!(decide(&room(), &h, None), accept(0), "patch {patch}");
        }
    }

    #[test]
    fn ac4_data_version_must_match() {
        // 7 is the room's value; the high-bit cases differ from it only above bit 31 (full 64-bit compare).
        for data in [6, 8, 0, 7 | (1 << 32), 7 | (1 << 63), u64::MAX] {
            let h = Hello {
                gameplay_data_version: data,
                ..hello()
            };
            assert_eq!(
                decide(&room(), &h, None),
                Err(RejectReason::DataVersionMismatch)
            );
        }
    }

    #[test]
    fn ac5_missing_and_mismatched_content_are_distinct() {
        let missing = |ids: &[&str]| {
            Err(RejectReason::MissingContent {
                ids: ids.iter().map(|s| s.to_string()).collect(),
            })
        };
        let mut h = hello();
        h.content.remove("map.depot");
        assert_eq!(decide(&room(), &h, None), missing(&["map.depot"]));

        let mut h = hello();
        h.content.insert("rules.tdm".into(), {
            let mut x = hash(2);
            x[31] ^= 1; // one bit off
            x
        });
        assert_eq!(
            decide(&room(), &h, None),
            Err(RejectReason::ContentMismatch {
                ids: vec!["rules.tdm".into()]
            })
        );

        // Missing wins over mismatch.
        h.content.remove("map.depot");
        assert_eq!(decide(&room(), &h, None), missing(&["map.depot"]));

        // All missing ids, sorted.
        let h = Hello {
            content: BTreeMap::new(),
            ..hello()
        };
        assert_eq!(
            decide(&room(), &h, None),
            missing(&["map.depot", "rules.tdm"])
        );

        // Extra (optional) client content is ignored.
        let mut h = hello();
        h.content.insert("skin.desert".into(), hash(9));
        assert_eq!(decide(&room(), &h, None), accept(0));
    }

    #[test]
    fn ac6_full_room_rejects() {
        let full = |capacity, players: Vec<PlayerId>| RoomState {
            capacity,
            players,
            ..room()
        };
        assert_eq!(
            decide(&full(8, (0..8).collect()), &hello(), None),
            Err(RejectReason::RoomFull)
        );
        assert_eq!(
            decide(&full(4, vec![3, 1, 0, 2]), &hello(), None),
            Err(RejectReason::RoomFull)
        );
        assert_eq!(decide(&full(1, vec![]), &hello(), None), accept(0));
    }

    #[test]
    fn ac7_password_is_checked_last_and_empty_means_none() {
        let locked = RoomState {
            password: Some("sesame".into()),
            ..room()
        };
        for wrong in [None, Some(""), Some("Sesame"), Some("sesame ")] {
            assert_eq!(
                decide(&locked, &hello(), wrong),
                Err(RejectReason::WrongPassword),
                "{wrong:?}"
            );
        }
        assert_eq!(decide(&locked, &hello(), Some("sesame")), accept(0));

        // No password (None or Some("")) ignores whatever the client sends, including None and "".
        for open in [None, Some(String::new())] {
            let r = RoomState {
                password: open,
                ..room()
            };
            for given in [None, Some(""), Some("anything")] {
                assert_eq!(decide(&r, &hello(), given), accept(0), "{given:?}");
            }
        }

        // No oracle: with any other failure present, right and wrong passwords give the same answer.
        let bad_name = Hello {
            player_name: String::new(),
            ..hello()
        };
        let bad_app = Hello {
            app_version: v(9, 9, 9),
            ..hello()
        };
        let full_locked = RoomState {
            players: (0..8).collect(),
            ..locked.clone()
        };
        for (r, h) in [
            (&locked, &bad_name),
            (&locked, &bad_app),
            (&full_locked, &hello()),
        ] {
            assert_eq!(
                decide(r, h, Some("sesame")),
                decide(r, h, Some("wrong")),
                "{h:?}"
            );
        }
    }

    #[test]
    fn ac8_invalid_names_are_rejected() {
        let seventeen = "a".repeat(17);
        let huge = "a".repeat(1 << 20);
        let bad = [
            "",
            " ",
            ".",
            "-",
            "_",
            " Ava",
            "Ava ",
            "-Ava",
            "Ava-",
            "_Ava",
            "Ava_",
            ".Ava",
            "Ava.",
            "Mi  Na",
            seventeen.as_str(),
            huge.as_str(),
            "Ava\n",
            "Ava\0",
            "Av\u{7f}a",
            "A\u{202E}va",            // bidi override
            "Ava\u{200B}",            // zero-width space
            "a\u{301}",               // combining acute
            "A\u{3164}a",             // Hangul filler
            "A\u{FFA0}a",             // halfwidth Hangul filler
            "\u{115F}",               // Hangul choseong filler
            "A\u{345}",               // combining ypogegrammeni
            "A\u{64B}\u{64B}\u{64B}", // stacked fathatan
            "\u{410}va",              // Cyrillic А look-alike
            "Ev\u{430}",              // Cyrillic а look-alike
            "Zoë",
            "<b>Ava</b>",
            "Ava😀",
        ];
        for name in bad {
            let h = Hello {
                player_name: name.into(),
                ..hello()
            };
            assert_eq!(
                decide(&room(), &h, None),
                Err(RejectReason::InvalidName),
                "{:?}",
                name.chars().take(20).collect::<String>()
            );
        }
        let sixteen = "a".repeat(16);
        for name in [
            "Ava",
            "A",
            "7",
            sixteen.as_str(),
            "Ravi_99",
            "Dr. K-9",
            "Mi Na",
            "a.b_c-d e",
        ] {
            let h = Hello {
                player_name: name.into(),
                ..hello()
            };
            assert_eq!(decide(&room(), &h, None), accept(0), "{name:?}");
        }
    }

    #[test]
    fn ac9_oversized_hello_is_malformed() {
        let with_extra = |n: usize| {
            let mut h = hello();
            for i in 0..n {
                h.content.insert(format!("extra.{i}"), hash(0));
            }
            h
        };
        // 2 required + 62 extra = 64 entries: at the limit, fine.
        assert_eq!(decide(&room(), &with_extra(62), None), accept(0));
        assert_eq!(
            decide(&room(), &with_extra(63), None),
            Err(RejectReason::MalformedHello)
        );

        let mut h = hello();
        h.content.insert("x".repeat(64), hash(0));
        assert_eq!(decide(&room(), &h, None), accept(0));
        h.content.insert("y".repeat(65), hash(0));
        assert_eq!(decide(&room(), &h, None), Err(RejectReason::MalformedHello));

        // Client password over MAX_PASSWORD_BYTES, even on a room without a password.
        let pw64 = "p".repeat(64);
        let pw65 = "p".repeat(65);
        assert_eq!(decide(&room(), &hello(), Some(&pw64)), accept(0));
        assert_eq!(
            decide(&room(), &hello(), Some(&pw65)),
            Err(RejectReason::MalformedHello)
        );

        // Size bounds are checked before content comparison...
        let mut h = Hello {
            content: (0..100).map(|i| (format!("junk.{i}"), hash(0))).collect(),
            ..hello()
        };
        assert_eq!(decide(&room(), &h, None), Err(RejectReason::MalformedHello));
        // ...but after the protocol check.
        h.protocol_version = 9;
        assert_eq!(
            decide(&room(), &h, None),
            Err(RejectReason::ProtocolMismatch { host: 1, client: 9 })
        );
    }

    #[test]
    fn ac10_precedence_order() {
        // Everything wrong; fix one thing at a time and the next reason in the documented order appears.
        let mut r = RoomState {
            capacity: 0,
            players: vec![0, 1],
            password: Some("sesame".into()),
            ..room()
        };
        let mut h = Hello {
            protocol_version: 2,
            app_version: v(1, 1, 0),
            sim_version: 3,
            gameplay_data_version: 8,
            content: (0..65).map(|i| (format!("junk.{i}"), hash(0))).collect(),
            player_name: String::new(),
        };
        let mut pw = Some("open");
        assert_eq!(decide(&r, &h, pw), Err(RejectReason::HostMisconfigured));
        r.capacity = 2;
        assert_eq!(
            decide(&r, &h, pw),
            Err(RejectReason::ProtocolMismatch { host: 1, client: 2 })
        );
        h.protocol_version = 1;
        assert_eq!(decide(&r, &h, pw), Err(RejectReason::MalformedHello));
        h.content = [("rules.tdm".to_string(), hash(3))].into();
        assert_eq!(decide(&r, &h, pw), Err(RejectReason::InvalidName));
        h.player_name = "Ava".into();
        assert_eq!(
            decide(&r, &h, pw),
            Err(RejectReason::AppVersionMismatch {
                host: v(1, 2, 0),
                client: v(1, 1, 0)
            })
        );
        h.app_version = v(1, 2, 0);
        assert_eq!(
            decide(&r, &h, pw),
            Err(RejectReason::SimVersionMismatch { host: 4, client: 3 })
        );
        h.sim_version = 4;
        assert_eq!(decide(&r, &h, pw), Err(RejectReason::DataVersionMismatch));
        h.gameplay_data_version = 7;
        assert_eq!(
            decide(&r, &h, pw),
            Err(RejectReason::MissingContent {
                ids: vec!["map.depot".into()]
            })
        );
        h.content.insert("map.depot".into(), hash(1));
        assert_eq!(
            decide(&r, &h, pw),
            Err(RejectReason::ContentMismatch {
                ids: vec!["rules.tdm".into()]
            })
        );
        h.content.insert("rules.tdm".into(), hash(2));
        assert_eq!(decide(&r, &h, pw), Err(RejectReason::RoomFull));
        r.players = vec![1];
        assert_eq!(decide(&r, &h, pw), Err(RejectReason::WrongPassword));
        pw = Some("sesame");
        assert_eq!(decide(&r, &h, pw), accept(0));
    }

    fn all_reasons() -> Vec<RejectReason> {
        vec![
            RejectReason::ProtocolMismatch { host: 3, client: 2 },
            RejectReason::MalformedHello,
            RejectReason::AppVersionMismatch {
                host: v(1, 2, 0),
                client: v(1, 1, 4),
            },
            RejectReason::DataVersionMismatch,
            RejectReason::MissingContent {
                ids: vec!["map.depot".into(), "rules.tdm".into()],
            },
            RejectReason::ContentMismatch {
                ids: vec!["map.depot".into()],
            },
            RejectReason::RoomFull,
            RejectReason::WrongPassword,
            RejectReason::InvalidName,
            RejectReason::SimVersionMismatch { host: 5, client: 6 },
            RejectReason::HostMisconfigured,
            RejectReason::Unknown { code: 777 },
        ]
    }

    #[test]
    fn ac12_messages_name_versions_and_next_step() {
        let expected: [&[&str]; 12] = [
            &["v3", "v2", "update"],
            &["update"],
            &["1.2.0", "1.1.4", "update"],
            &["data", "update"],
            &["map.depot", "rules.tdm", "download"],
            &["map.depot", "re-download"],
            &["full", "another room"],
            &["password", "try again"],
            &[
                "name",
                "1–16",
                "A–Z",
                "a–z",
                "0–9",
                "- _ .",
                "start and end",
                "double spaces",
            ],
            &["v5", "v6", "update"],
            &["host", "recreate"],
            &["777", "update to the latest version"],
        ];
        for (reason, needles) in all_reasons().iter().zip(expected) {
            let msg = reason.user_message();
            for needle in needles {
                assert!(msg.contains(needle), "{reason:?}: {msg:?} lacks {needle:?}");
            }
            for banned in ["PUBG", "Call of Duty", "Mini Militia"] {
                assert!(!msg.contains(banned), "{msg:?}");
            }
        }
    }

    #[test]
    fn ac13_sim_version_must_match_exactly() {
        for client in [3, 5, 0, u32::MAX] {
            let h = Hello {
                sim_version: client,
                ..hello()
            };
            assert_eq!(
                decide(&room(), &h, None),
                Err(RejectReason::SimVersionMismatch { host: 4, client })
            );
        }
    }

    #[test]
    fn ac14_invalid_room_fails_closed() {
        let cases = [
            (
                RoomState {
                    required_content: (0..66).map(|i| (format!("c.{i}"), hash(1))).collect(),
                    ..room()
                },
                RoomError::TooManyRequiredContent,
            ),
            (
                RoomState {
                    players: (10..18).collect(),
                    ..room()
                },
                RoomError::PlayerIdOutOfRange,
            ),
            (
                RoomState {
                    players: vec![0, 1, 1],
                    ..room()
                },
                RoomError::DuplicatePlayer,
            ),
            (
                RoomState {
                    capacity: 0,
                    ..room()
                },
                RoomError::CapacityOutOfRange,
            ),
            (
                RoomState {
                    capacity: 9,
                    ..room()
                },
                RoomError::CapacityOutOfRange,
            ),
            (
                RoomState {
                    required_content: [("z".repeat(65), hash(1))].into(),
                    ..room()
                },
                RoomError::ContentIdTooLong,
            ),
            (
                RoomState {
                    password: Some("p".repeat(65)),
                    ..room()
                },
                RoomError::PasswordTooLong,
            ),
        ];
        for (r, err) in cases {
            assert_eq!(r.validate(), Err(err));
            assert_eq!(
                decide(&r, &hello(), None),
                Err(RejectReason::HostMisconfigured),
                "{err:?}"
            );
        }
        assert_eq!(room().validate(), Ok(()));
        let edge = RoomState {
            required_content: (0..64).map(|i| (format!("c.{i}"), hash(1))).collect(),
            capacity: 8,
            players: vec![7, 0, 3],
            password: Some("p".repeat(64)),
            ..room()
        };
        assert_eq!(edge.validate(), Ok(()));
    }

    #[test]
    fn ac15_reason_codes_are_frozen() {
        let codes: Vec<u16> = all_reasons().iter().map(RejectReason::code).collect();
        assert_eq!(codes, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 777]);
    }

    // ---- property tests ----

    fn arb_version() -> impl Strategy<Value = AppVersion> {
        (0u32..3, 0u32..3, 0u32..3).prop_map(|(a, b, c)| v(a, b, c))
    }

    fn arb_id() -> impl Strategy<Value = String> {
        prop_oneof!["map\\.[a-c]", "\\PC{0,70}", "[a-z]{60,70}"]
    }

    /// Names that satisfy the v1 rule, with inner spaces and punctuation (max 15 chars).
    fn arb_valid_name() -> impl Strategy<Value = String> {
        "[A-Za-z0-9](( ?[A-Za-z0-9._-]){0,6} ?[A-Za-z0-9])?"
    }

    /// Any room, usually invalid.
    fn arb_room() -> impl Strategy<Value = RoomState> {
        (
            (0u32..3, arb_version(), 0u32..3, 0u64..3),
            proptest::collection::btree_map(arb_id(), any::<ContentHash>(), 0..10),
            any::<u8>(),
            proptest::collection::vec(any::<u8>(), 0..12),
            proptest::option::of("\\PC{0,8}"),
            any::<u64>(),
            any::<u64>(),
        )
            .prop_map(
                |((p, a, s, d), required_content, capacity, players, password, match_id, tick)| {
                    RoomState {
                        protocol_version: p,
                        app_version: a,
                        sim_version: s,
                        gameplay_data_version: d,
                        required_content,
                        capacity,
                        players,
                        password,
                        match_id,
                        tick,
                    }
                },
            )
    }

    fn arb_hello() -> impl Strategy<Value = Hello> {
        (
            (0u32..3, arb_version(), 0u32..3, 0u64..3),
            proptest::collection::btree_map(arb_id(), any::<ContentHash>(), 0..80),
            prop_oneof![
                any::<String>(),
                "[A-Za-z0-9 ._-]{0,20}",
                "\\PC{0,40}",
                arb_valid_name()
            ],
        )
            .prop_map(|((p, a, s, d), content, player_name)| Hello {
                protocol_version: p,
                app_version: a,
                sim_version: s,
                gameplay_data_version: d,
                content,
                player_name,
            })
    }

    /// A valid room, a hello matching all its requirements, the right password, and the slot the join
    /// must get: by construction every slot below `free` is taken, `free` is not.
    fn arb_matching() -> impl Strategy<Value = (RoomState, Hello, Option<String>, PlayerId)> {
        (1u8..=MAX_PLAYERS)
            .prop_flat_map(|capacity| (Just(capacity), 0..capacity))
            .prop_flat_map(|(capacity, free)| {
                (
                    Just((capacity, free)),
                    (
                        any::<u32>(),
                        any::<(u32, u32, u32)>(),
                        any::<u32>(),
                        any::<u64>(),
                    ),
                    proptest::collection::btree_map("[a-z.]{1,20}", any::<ContentHash>(), 2..10),
                    any::<u8>(),
                    proptest::option::of("[ -~]{0,12}"),
                    arb_valid_name(),
                    any::<u32>(),
                )
            })
            .prop_map(
                |(
                    (capacity, free),
                    (p, (ma, mi, pa), s, d),
                    required,
                    mask,
                    password,
                    name,
                    patch,
                )| {
                    let above = (free + 1..capacity).filter(|i| mask & (1 << i) != 0);
                    let players = (0..free).chain(above).rev().collect();
                    let room = RoomState {
                        protocol_version: p,
                        app_version: v(ma, mi, pa),
                        sim_version: s,
                        gameplay_data_version: d,
                        required_content: required.clone(),
                        capacity,
                        players,
                        password: password.clone(),
                        match_id: u64::from(p) << 7,
                        tick: d,
                    };
                    let hello = Hello {
                        protocol_version: p,
                        app_version: v(ma, mi, patch),
                        sim_version: s,
                        gameplay_data_version: d,
                        content: required,
                        player_name: name,
                    };
                    (room, hello, password, free)
                },
            )
    }

    proptest! {
        #[test]
        fn decide_never_panics_and_is_deterministic(room in arb_room(), hello in arb_hello(),
                                                    pw in proptest::option::of(any::<String>())) {
            let first = decide(&room, &hello, pw.as_deref());
            prop_assert_eq!(&first, &decide(&room, &hello, pw.as_deref()));
            if let Err(reason) = first {
                prop_assert!(!reason.user_message().is_empty());
            }
        }

        #[test]
        fn matching_hello_accepted_while_capacity((room, hello, pw, free) in arb_matching()) {
            prop_assert_eq!(room.validate(), Ok(()));
            prop_assert_eq!(decide(&room, &hello, pw.as_deref()), Ok(Accept {
                match_id: room.match_id,
                assigned_player_id: free,
                server_tick: room.tick,
            }));
        }

        #[test]
        fn single_flip_gives_specific_reason((room, mut hello, pw, _) in arb_matching(), which in 0usize..8,
                                             pick in any::<prop::sample::Index>(), bit in 0usize..256) {
            let id = pick.get(&room.required_content.keys().cloned().collect::<Vec<_>>()).clone();
            let host_app = room.app_version;
            let expected = match which {
                0 => {
                    hello.protocol_version = hello.protocol_version.wrapping_add(1);
                    RejectReason::ProtocolMismatch { host: room.protocol_version, client: hello.protocol_version }
                }
                1 | 2 => {
                    if which == 1 { hello.app_version.major ^= 1 } else { hello.app_version.minor ^= 1 }
                    RejectReason::AppVersionMismatch { host: host_app, client: hello.app_version }
                }
                3 => {
                    hello.gameplay_data_version ^= 1;
                    RejectReason::DataVersionMismatch
                }
                4 => {
                    hello.content.remove(&id);
                    RejectReason::MissingContent { ids: vec![id] }
                }
                5 => {
                    hello.content.get_mut(&id).unwrap()[bit / 8] ^= 1 << (bit % 8);
                    RejectReason::ContentMismatch { ids: vec![id] }
                }
                6 => {
                    hello.sim_version ^= 1;
                    RejectReason::SimVersionMismatch { host: room.sim_version, client: hello.sim_version }
                }
                _ => {
                    // A control char makes any otherwise valid name invalid.
                    hello.player_name.push('\u{7}');
                    RejectReason::InvalidName
                }
            };
            prop_assert_eq!(decide(&room, &hello, pw.as_deref()), Err(expected));
        }

        #[test]
        fn precedence_holds_for_any_mismatch_set(flags in any::<[bool; 11]>()) {
            let [host, protocol, oversized, name, app, sim, data, missing, mismatch, full, password] = flags;
            let r = RoomState {
                capacity: if host { 0 } else { 2 },
                players: if full { vec![0, 1] } else { vec![0] },
                password: Some("sesame".into()),
                ..room()
            };
            let mut h = hello();
            if protocol { h.protocol_version = 2; }
            // 64 junk + 2 required stays oversized (65) even when `missing` removes one.
            if oversized { h.content.extend((0..64).map(|i| (format!("junk.{i}"), hash(0)))); }
            if name { h.player_name = String::new(); }
            if app { h.app_version = v(1, 3, 0); }
            if sim { h.sim_version = 5; }
            if data { h.gameplay_data_version = 8; }
            if missing { h.content.remove("map.depot"); }
            if mismatch { h.content.insert("rules.tdm".into(), hash(5)); }
            let pw = if password { Some("open") } else { Some("sesame") };

            // The documented order, written independently of decide().
            let order = [
                (host, RejectReason::HostMisconfigured),
                (protocol, RejectReason::ProtocolMismatch { host: 1, client: 2 }),
                (oversized, RejectReason::MalformedHello),
                (name, RejectReason::InvalidName),
                (app, RejectReason::AppVersionMismatch { host: v(1, 2, 0), client: v(1, 3, 0) }),
                (sim, RejectReason::SimVersionMismatch { host: 4, client: 5 }),
                (data, RejectReason::DataVersionMismatch),
                (missing, RejectReason::MissingContent { ids: vec!["map.depot".into()] }),
                (mismatch, RejectReason::ContentMismatch { ids: vec!["rules.tdm".into()] }),
                (full, RejectReason::RoomFull),
                (password, RejectReason::WrongPassword),
            ];
            let expected = order.into_iter().find(|(set, _)| *set).map(|(_, reason)| reason);
            match expected {
                Some(reason) => prop_assert_eq!(decide(&r, &h, pw), Err(reason)),
                None => prop_assert_eq!(decide(&r, &h, pw), accept(1)),
            }
        }

        /// A correct password reveals nothing beyond a real join: right and wrong passwords give the same
        /// answer unless the right one is accepted.
        #[test]
        fn password_is_no_oracle((mut room, matching, _, _) in arb_matching(), other in arb_hello(),
                                 use_other in any::<bool>(), fill in any::<bool>(),
                                 secret in "[!-~]{1,12}", guess in "[ -~]{0,12}") {
            prop_assume!(guess != secret);
            room.password = Some(secret.clone());
            if fill { room.players = (0..room.capacity).collect(); }
            let hello = if use_other { other } else { matching };
            let right = decide(&room, &hello, Some(&secret));
            let wrong = decide(&room, &hello, Some(&guess));
            if right.is_ok() {
                prop_assert_eq!(wrong, Err(RejectReason::WrongPassword));
            } else {
                prop_assert_eq!(right, wrong);
            }
        }

        #[test]
        fn version_messages_contain_both_versions(host in any::<u32>(), client in any::<u32>(),
                                                  ha in any::<(u32, u32, u32)>(), ca in any::<(u32, u32, u32)>()) {
            for reason in [RejectReason::ProtocolMismatch { host, client },
                           RejectReason::SimVersionMismatch { host, client }] {
                let msg = reason.user_message();
                prop_assert!(msg.contains(&format!("v{host}")) && msg.contains(&format!("v{client}")), "{}", msg);
            }
            let (host, client) = (v(ha.0, ha.1, ha.2), v(ca.0, ca.1, ca.2));
            let msg = RejectReason::AppVersionMismatch { host, client }.user_message();
            prop_assert!(msg.contains(&host.to_string()) && msg.contains(&client.to_string()), "{}", msg);
        }
    }
}

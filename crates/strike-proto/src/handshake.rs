//! Join handshake rules: what a host decides when a client says `Hello`.
//!
//! Transport- and encoding-independent (contract: `docs/contracts/join-handshake.yaml`). `strike-net` owns
//! sockets and the wire format; this module owns the decision, so every host (phone, PC, headless) admits
//! players the same way (AGENTS.md invariants 2, 5 and 6).
//!
//! Wire note for the encoding task: `Hello::protocol_version` and the `ProtocolMismatch` reject must be
//! encoded in a layout that never changes between protocol versions, or a mismatched client cannot even
//! read why it was rejected.

use std::collections::BTreeMap;
use std::fmt;

/// Room size limit (PRODUCT.md: up to 8 players).
pub const MAX_PLAYERS: u8 = 8;
/// Most content entries a `Hello` may carry. The host must require at most this many.
pub const MAX_CONTENT_ENTRIES: usize = 64;
/// Longest content id, in bytes, a `Hello` may carry.
pub const MAX_CONTENT_ID_BYTES: usize = 64;
/// Longest player name, in chars (Unicode scalar values).
pub const MAX_NAME_CHARS: usize = 16;

/// Gameplay-critical content id, e.g. `"map.depot@3"`.
pub type ContentId = String;
/// 32-byte content hash (BLAKE3 or SHA-256, ARCHITECTURE.md §8).
pub type ContentHash = [u8; 32];
/// Player slot in a room, `0..MAX_PLAYERS`.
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
    /// v1 rule: major.minor must match, patch may differ. ARCHITECTURE.md §8 leaves the app rule open;
    /// NETWORKING.md §3 compares major.minor. A patch that changes the wire or gameplay data is still caught
    /// by the exact protocol and data version checks.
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
    /// Hash-derived version of `assets/data/**`; must equal the host's.
    pub gameplay_data_version: u32,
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

/// Why a join was refused. Variants are listed in decision precedence order (see [`decide`]).
#[derive(Debug, Clone, PartialEq, Eq)]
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
}

impl RejectReason {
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
                "That player name can't be used — pick 1–{MAX_NAME_CHARS} letters or numbers \
                 (spaces, - _ . allowed inside)."
            ),
        }
    }
}

/// Host-side state the decision needs. Trusted (built by the host itself).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomState {
    pub protocol_version: u32,
    pub app_version: AppVersion,
    pub gameplay_data_version: u32,
    /// Gameplay-critical content every player must match (invariant 5). At most `MAX_CONTENT_ENTRIES`.
    pub required_content: BTreeMap<ContentId, ContentHash>,
    /// Slots offered; values above `MAX_PLAYERS` are clamped to it.
    pub capacity: u8,
    /// Player ids already in the room.
    pub players: Vec<PlayerId>,
    pub password: Option<String>,
    pub match_id: MatchId,
    pub tick: Tick,
}

/// Decides whether `hello` may join `room`. Pure and deterministic; never panics.
///
/// Precedence (first failing check wins), from "can't talk at all" to "fix it in the join dialog", so the
/// player always sees the costliest fix first and never fixes a cheap problem only to hit an expensive one:
/// protocol (nothing else in the hello can be trusted to mean the same thing) → size bounds (stop work on
/// oversized input early) → app version → data version (both need a store update) → missing content →
/// mismatched content (need a download) → capacity (try later) → password → name (typo-level fixes).
/// Capacity before password also means a full room is no password oracle.
///
/// ponytail: plain `==` on the password. LAN is friends mode; rate-limit join attempts in strike-net, and
/// use a constant-time compare if passwords ever guard anything online.
pub fn decide(
    room: &RoomState,
    hello: &Hello,
    password: Option<&str>,
) -> Result<Accept, RejectReason> {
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
            .any(|id| id.len() > MAX_CONTENT_ID_BYTES);
    if oversized {
        return Err(RejectReason::MalformedHello);
    }
    if !room.app_version.compatible_with(&hello.app_version) {
        return Err(RejectReason::AppVersionMismatch {
            host: room.app_version,
            client: hello.app_version,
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

    let capacity = room.capacity.min(MAX_PLAYERS);
    let Some(slot) = (0..capacity).find(|id| !room.players.contains(id)) else {
        return Err(RejectReason::RoomFull);
    };
    if room.password.is_some() && password != room.password.as_deref() {
        return Err(RejectReason::WrongPassword);
    }
    if !is_valid_player_name(&hello.player_name) {
        return Err(RejectReason::InvalidName);
    }
    Ok(Accept {
        match_id: room.match_id,
        assigned_player_id: slot,
        server_tick: room.tick,
    })
}

/// 1..=16 chars of letters/digits (any script), space, `-`, `_`, `.`; no leading/trailing space.
/// The allowlist keeps out control chars and invisible/bidi format chars used for spoofing.
pub fn is_valid_player_name(name: &str) -> bool {
    // A 16-char name is at most 64 bytes, so huge strings exit before any scan.
    if name.is_empty() || name.len() > MAX_NAME_CHARS * 4 {
        return false;
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        return false;
    }
    name.chars().count() <= MAX_NAME_CHARS
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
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

    /// Host requirements: protocol 1, app 1.2.0, data 7, map.depot=1s, rules.tdm=2s, 8 slots, no password.
    fn room() -> RoomState {
        RoomState {
            protocol_version: 1,
            app_version: v(1, 2, 0),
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
            players: vec![0, 1, 2, 3, 4, 5, 6],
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
        for data in [6, 8, 0] {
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
    fn ac6_full_room_rejects_and_capacity_is_clamped_to_8() {
        let full = |capacity, players: Vec<PlayerId>| RoomState {
            capacity,
            players,
            ..room()
        };
        let eight: Vec<PlayerId> = (0..8).collect();
        assert_eq!(
            decide(&full(8, eight.clone()), &hello(), None),
            Err(RejectReason::RoomFull)
        );
        assert_eq!(
            decide(&full(4, vec![0, 1, 2, 3]), &hello(), None),
            Err(RejectReason::RoomFull)
        );
        assert_eq!(
            decide(&full(200, eight), &hello(), None),
            Err(RejectReason::RoomFull),
            "a 9th player never fits"
        );
        assert_eq!(
            decide(&full(0, vec![]), &hello(), None),
            Err(RejectReason::RoomFull)
        );
        assert_eq!(decide(&full(200, vec![]), &hello(), None), accept(0));
    }

    #[test]
    fn ac7_password() {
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
        assert_eq!(decide(&room(), &hello(), Some("anything")), accept(0));
    }

    #[test]
    fn ac8_invalid_names_are_rejected() {
        let seventeen = "a".repeat(17);
        let huge = "a".repeat(1 << 20);
        let bad = [
            "",
            " ",
            " Ava",
            "Ava ",
            seventeen.as_str(),
            huge.as_str(),
            "Ava\n",
            "Ava\0",
            "Av\u{7f}a",
            "A\u{202E}va", // bidi override
            "Ava\u{200B}", // zero-width space
            "a\u{301}",    // lone combining mark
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
        let sixteen_wide = "é".repeat(16);
        for name in [
            "Ava",
            "A",
            sixteen.as_str(),
            sixteen_wide.as_str(),
            "Zoë",
            "Ravi_99",
            "Dr. K-9",
            "Mi Na",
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
            capacity: 2,
            players: vec![0, 1],
            password: Some("sesame".into()),
            ..room()
        };
        let mut h = Hello {
            protocol_version: 2,
            app_version: v(1, 1, 0),
            gameplay_data_version: 8,
            content: (0..65).map(|i| (format!("junk.{i}"), hash(0))).collect(),
            player_name: String::new(),
        };
        let mut pw = None;
        assert_eq!(
            decide(&r, &h, pw),
            Err(RejectReason::ProtocolMismatch { host: 1, client: 2 })
        );
        h.protocol_version = 1;
        assert_eq!(decide(&r, &h, pw), Err(RejectReason::MalformedHello));
        h.content = [("rules.tdm".to_string(), hash(3))].into();
        assert_eq!(
            decide(&r, &h, pw),
            Err(RejectReason::AppVersionMismatch {
                host: v(1, 2, 0),
                client: v(1, 1, 0)
            })
        );
        h.app_version = v(1, 2, 0);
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
        assert_eq!(decide(&r, &h, pw), Err(RejectReason::InvalidName));
        h.player_name = "Ava".into();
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
        ]
    }

    #[test]
    fn ac12_messages_name_versions_and_next_step() {
        let expected: [&[&str]; 9] = [
            &["v3", "v2", "update"],
            &["update"],
            &["1.2.0", "1.1.4", "update"],
            &["data", "update"],
            &["map.depot", "rules.tdm", "download"],
            &["map.depot", "re-download"],
            &["full", "another room"],
            &["password", "try again"],
            &["name", "16"],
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

    // ---- property tests ----

    fn arb_version() -> impl Strategy<Value = AppVersion> {
        (0u32..3, 0u32..3, 0u32..3).prop_map(|(a, b, c)| v(a, b, c))
    }

    fn arb_id() -> impl Strategy<Value = String> {
        prop_oneof!["map\\.[a-c]", "\\PC{0,70}", "[a-z]{60,70}"]
    }

    fn arb_room() -> impl Strategy<Value = RoomState> {
        (
            (0u32..3, arb_version(), 0u32..3),
            proptest::collection::btree_map(arb_id(), any::<ContentHash>(), 0..10),
            any::<u8>(),
            proptest::collection::vec(any::<u8>(), 0..12),
            proptest::option::of("\\PC{0,8}"),
            any::<u64>(),
            any::<u64>(),
        )
            .prop_map(
                |((p, a, d), required_content, capacity, players, password, match_id, tick)| {
                    RoomState {
                        protocol_version: p,
                        app_version: a,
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
            (0u32..3, arb_version(), 0u32..3),
            proptest::collection::btree_map(arb_id(), any::<ContentHash>(), 0..80),
            prop_oneof![any::<String>(), "[A-Za-z0-9 ._-]{0,20}", "\\PC{0,40}"],
        )
            .prop_map(|((p, a, d), content, player_name)| Hello {
                protocol_version: p,
                app_version: a,
                gameplay_data_version: d,
                content,
                player_name,
            })
    }

    /// A valid room with at least one free slot and a hello matching all its requirements.
    fn arb_matching() -> impl Strategy<Value = (RoomState, Hello, Option<String>)> {
        (
            (any::<u32>(), any::<(u32, u32, u32)>(), any::<u32>()),
            proptest::collection::btree_map("[a-z.]{1,20}", any::<ContentHash>(), 2..10),
            1u8..=MAX_PLAYERS,
            any::<u8>(),
            proptest::option::of("[ -~]{1,12}"),
            "[A-Za-z0-9_]{1,16}",
            any::<u32>(),
        )
            .prop_map(
                |((p, (ma, mi, pa), d), required, capacity, mask, password, name, client_patch)| {
                    // Occupy slots from a bit mask, always leaving slot `capacity - 1` free.
                    let players = (0..capacity - 1).filter(|i| mask & (1 << i) != 0).collect();
                    let room = RoomState {
                        protocol_version: p,
                        app_version: v(ma, mi, pa),
                        gameplay_data_version: d,
                        required_content: required.clone(),
                        capacity,
                        players,
                        password: password.clone(),
                        match_id: u64::from(p) << 7,
                        tick: u64::from(d),
                    };
                    let hello = Hello {
                        protocol_version: p,
                        app_version: v(ma, mi, client_patch),
                        gameplay_data_version: d,
                        content: required,
                        player_name: name,
                    };
                    (room, hello, password)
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
        fn matching_hello_accepted_while_capacity((room, hello, pw) in arb_matching()) {
            let got = decide(&room, &hello, pw.as_deref());
            let lowest_free = (0..room.capacity).find(|i| !room.players.contains(i)).unwrap();
            prop_assert_eq!(got, Ok(Accept {
                match_id: room.match_id,
                assigned_player_id: lowest_free,
                server_tick: room.tick,
            }));
        }

        #[test]
        fn single_flip_gives_specific_reason((room, mut hello, pw) in arb_matching(), which in 0usize..7,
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
                _ => {
                    // Name flip: a control char makes any otherwise valid name invalid.
                    hello.player_name.push('\u{7}');
                    RejectReason::InvalidName
                }
            };
            prop_assert_eq!(decide(&room, &hello, pw.as_deref()), Err(expected));
        }

        #[test]
        fn precedence_holds_for_any_mismatch_set(flags in any::<[bool; 9]>()) {
            let [protocol, oversized, app, data, missing, mismatch, full, password, name] = flags;
            let r = RoomState {
                capacity: 2,
                players: if full { vec![0, 1] } else { vec![0] },
                password: Some("sesame".into()),
                ..room()
            };
            let mut h = hello();
            if protocol { h.protocol_version = 2; }
            // 64 junk + 2 required stays oversized (65) even when `missing` removes one.
            if oversized { h.content.extend((0..64).map(|i| (format!("junk.{i}"), hash(0)))); }
            if app { h.app_version = v(1, 3, 0); }
            if data { h.gameplay_data_version = 8; }
            if missing { h.content.remove("map.depot"); }
            if mismatch { h.content.insert("rules.tdm".into(), hash(5)); }
            let pw = if password { Some("open") } else { Some("sesame") };
            if name { h.player_name = String::new(); }

            // The documented order, written independently of decide().
            let order = [
                (protocol, RejectReason::ProtocolMismatch { host: 1, client: 2 }),
                (oversized, RejectReason::MalformedHello),
                (app, RejectReason::AppVersionMismatch { host: v(1, 2, 0), client: v(1, 3, 0) }),
                (data, RejectReason::DataVersionMismatch),
                (missing, RejectReason::MissingContent { ids: vec!["map.depot".into()] }),
                (mismatch, RejectReason::ContentMismatch { ids: vec!["rules.tdm".into()] }),
                (full, RejectReason::RoomFull),
                (password, RejectReason::WrongPassword),
                (name, RejectReason::InvalidName),
            ];
            let expected = order.into_iter().find(|(set, _)| *set).map(|(_, reason)| reason);
            match expected {
                Some(reason) => prop_assert_eq!(decide(&r, &h, pw), Err(reason)),
                None => prop_assert_eq!(decide(&r, &h, pw), accept(1)),
            }
        }

        #[test]
        fn version_messages_contain_both_versions(host in any::<u32>(), client in any::<u32>(),
                                                  ha in any::<(u32, u32, u32)>(), ca in any::<(u32, u32, u32)>()) {
            let msg = RejectReason::ProtocolMismatch { host, client }.user_message();
            prop_assert!(msg.contains(&format!("v{host}")) && msg.contains(&format!("v{client}")), "{}", msg);
            let (host, client) = (v(ha.0, ha.1, ha.2), v(ca.0, ca.1, ca.2));
            let msg = RejectReason::AppVersionMismatch { host, client }.user_message();
            prop_assert!(msg.contains(&host.to_string()) && msg.contains(&client.to_string()), "{}", msg);
        }
    }
}

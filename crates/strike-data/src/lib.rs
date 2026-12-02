//! Gameplay data schemas loaded from RON and validated (contract: `docs/contracts/gameplay-data.yaml`).
//!
//! The files live in `assets/data/`. This crate does no IO: callers pass the file's path (relative to
//! `assets/data/`, `/`-separated) and its text, and get strongly typed values back, already checked by
//! strike-sim's own `validate()`. Errors always name the file, and the entry id where there is one.

use std::collections::HashSet;
use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use strike_sim::movement::{MovementSpec, MovementSpecError};
use strike_sim::weapon::{SpecError, WeaponSpec};

/// Schema version of the gameplay data files under `assets/data/`. Every file starts with
/// `data_version: N`; any other value is rejected (AGENTS.md invariant 6). Bump on any schema change.
pub const DATA_VERSION: u32 = 1;

/// One weapon entry of `weapons.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Weapon {
    /// Stable identifier (`a-z`, `0-9`, `_`), unique within the file.
    pub id: String,
    /// Display name. Fictional: no real gun-maker trademarks (AGENTS.md §10).
    pub name: String,
    #[serde(with = "WeaponSpecDef")]
    pub spec: WeaponSpec,
}

/// Field-for-field mirror of [`WeaponSpec`] (serde remote derive): strike-sim stays serde-free, and a field
/// added to or renamed in the sim spec is a compile error here instead of a silently defaulted value.
#[derive(Serialize, Deserialize)]
#[serde(remote = "WeaponSpec", deny_unknown_fields)]
struct WeaponSpecDef {
    rounds_per_minute: u32,
    base_damage: f32,
    falloff_start_m: f32,
    falloff_end_m: f32,
    min_damage_frac: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WeaponsFile {
    // Checked by the header pass in `parse_file`; listed so the strict pass accepts the field.
    #[serde(rename = "data_version")]
    _data_version: u32,
    weapons: Vec<Weapon>,
}

/// One movement entry of `movement.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Movement {
    /// Stable identifier (`a-z`, `0-9`, `_`), unique within the file.
    pub id: String,
    #[serde(with = "MovementSpecDef")]
    pub spec: MovementSpec,
}

/// Field-for-field mirror of [`MovementSpec`]; see [`WeaponSpecDef`].
#[derive(Serialize, Deserialize)]
#[serde(remote = "MovementSpec", deny_unknown_fields)]
struct MovementSpecDef {
    walk_speed: f32,
    sprint_speed: f32,
    crouch_speed: f32,
    ground_accel: f32,
    ground_decel: f32,
    gravity: f32,
    jump_speed: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MovementFile {
    #[serde(rename = "data_version")]
    _data_version: u32,
    movement: Vec<Movement>,
}

/// Lenient first pass: only `data_version`, other fields ignored, so a file from another schema version is
/// reported as a version problem rather than as unknown or missing fields.
#[derive(Deserialize)]
struct Header {
    data_version: u32,
}

/// Why a gameplay data file was rejected. `file` is the path the caller passed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataError {
    /// Not valid RON, a wrong type, or a missing or repeated field. `message` has ron's `line:column`.
    Malformed { file: String, message: String },
    /// A field the schema does not define (a typo, or newer data without a `data_version` bump).
    UnknownField {
        file: String,
        field: String,
        message: String,
    },
    /// `data_version` is not [`DATA_VERSION`].
    UnsupportedVersion {
        file: String,
        found: u32,
        expected: u32,
    },
    /// An id that is empty or has characters other than `a-z`, `0-9`, `_`.
    InvalidId { file: String, id: String },
    /// Two entries in one file share an id.
    DuplicateId { file: String, id: String },
    /// A weapon whose spec fails [`WeaponSpec::validate`].
    InvalidWeapon {
        file: String,
        id: String,
        error: SpecError,
    },
    /// A movement entry whose spec fails [`MovementSpec::validate`].
    InvalidMovement {
        file: String,
        id: String,
        error: MovementSpecError,
    },
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { file, message } => write!(f, "{file}: malformed data: {message}"),
            Self::UnknownField { file, message, .. } => write!(f, "{file}: {message}"),
            Self::UnsupportedVersion {
                file,
                found,
                expected,
            } => write!(
                f,
                "{file}: data_version {found} is not supported (this build reads {expected})"
            ),
            Self::InvalidId { file, id } => {
                write!(f, "{file}: invalid id {id:?} (use only a-z, 0-9 and _)")
            }
            Self::DuplicateId { file, id } => write!(f, "{file}: duplicate id {id:?}"),
            Self::InvalidWeapon { file, id, error } => {
                write!(f, "{file}: weapon {id:?} is invalid: {error:?}")
            }
            Self::InvalidMovement { file, id, error } => {
                write!(f, "{file}: movement {id:?} is invalid: {error:?}")
            }
        }
    }
}

impl std::error::Error for DataError {}

/// Parses `weapons.ron`. Checks, in this order: RON syntax, `data_version`, the schema (unknown fields
/// rejected), then each entry in file order: id, uniqueness, [`WeaponSpec::validate`]. Returns the first error.
pub fn parse_weapons(file: &str, text: &str) -> Result<Vec<Weapon>, DataError> {
    let parsed: WeaponsFile = parse_file(file, text)?;
    let mut ids = HashSet::new();
    for w in &parsed.weapons {
        check_id(file, &w.id, &mut ids)?;
        w.spec
            .validate()
            .map_err(|error| DataError::InvalidWeapon {
                file: file.to_owned(),
                id: w.id.clone(),
                error,
            })?;
    }
    Ok(parsed.weapons)
}

/// Parses `movement.ron`, with the same checks and order as [`parse_weapons`] ([`MovementSpec::validate`]).
pub fn parse_movement(file: &str, text: &str) -> Result<Vec<Movement>, DataError> {
    let parsed: MovementFile = parse_file(file, text)?;
    let mut ids = HashSet::new();
    for m in &parsed.movement {
        check_id(file, &m.id, &mut ids)?;
        m.spec
            .validate()
            .map_err(|error| DataError::InvalidMovement {
                file: file.to_owned(),
                id: m.id.clone(),
                error,
            })?;
    }
    Ok(parsed.movement)
}

fn parse_file<T: DeserializeOwned>(file: &str, text: &str) -> Result<T, DataError> {
    let header: Header = ron::from_str(text).map_err(|e| ron_error(file, e))?;
    if header.data_version != DATA_VERSION {
        return Err(DataError::UnsupportedVersion {
            file: file.to_owned(),
            found: header.data_version,
            expected: DATA_VERSION,
        });
    }
    ron::from_str(text).map_err(|e| ron_error(file, e))
}

fn ron_error(file: &str, e: ron::error::SpannedError) -> DataError {
    let message = e.to_string();
    match e.code {
        ron::Error::NoSuchStructField { found, .. } => DataError::UnknownField {
            file: file.to_owned(),
            field: found,
            message,
        },
        _ => DataError::Malformed {
            file: file.to_owned(),
            message,
        },
    }
}

fn check_id<'a>(file: &str, id: &'a str, seen: &mut HashSet<&'a str>) -> Result<(), DataError> {
    let well_formed = !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !well_formed {
        return Err(DataError::InvalidId {
            file: file.to_owned(),
            id: id.to_owned(),
        });
    }
    if !seen.insert(id) {
        return Err(DataError::DuplicateId {
            file: file.to_owned(),
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Stable 64-bit hash of a set of gameplay data files: `(path relative to assets/data/, raw bytes)`.
///
/// For the join-handshake compatibility check (ARCHITECTURE.md §8: hash of `assets/data/**` must match the
/// host). It catches accidental mismatches only and is NOT a security measure: anyone can forge a collision.
///
/// Definition (stable across platforms, builds and Rust versions): FNV-1a 64 over the files sorted by
/// `(path, bytes)`, each fed as `path.len()` (u64 LE), path bytes, `bytes.len()` (u64 LE), bytes. The length
/// prefixes keep path/content boundaries unambiguous; sorting makes the input order irrelevant. Bytes are
/// hashed as given: `.gitattributes` keeps data files LF so every checkout hashes the same.
pub fn data_hash(files: &[(&str, &[u8])]) -> u64 {
    let mut sorted = files.to_vec();
    sorted.sort_unstable();
    let mut h = FNV_OFFSET;
    for (path, bytes) in sorted {
        for part in [path.as_bytes(), bytes] {
            h = fnv1a(h, &(part.len() as u64).to_le_bytes());
            h = fnv1a(h, part);
        }
    }
    h
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv1a(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const WEAPONS: &str = include_str!("../../../assets/data/weapons.ron");
    const MOVEMENT: &str = include_str!("../../../assets/data/movement.ron");
    /// Every file in assets/data (AC-11 checks the directory has nothing else).
    const COMMITTED: [(&str, &str); 2] = [("movement.ron", MOVEMENT), ("weapons.ron", WEAPONS)];

    /// The M0 example rifle, written from the spec (weapon.rs tests), not from the data file.
    fn m0_rifle() -> WeaponSpec {
        WeaponSpec {
            rounds_per_minute: 600,
            base_damage: 30.0,
            falloff_start_m: 20.0,
            falloff_end_m: 60.0,
            min_damage_frac: 0.5,
        }
    }

    /// Provisional Spike A movement, written from the contract (= strike-sim movement test spec).
    fn provisional_movement() -> MovementSpec {
        MovementSpec {
            walk_speed: 4.5,
            sprint_speed: 6.5,
            crouch_speed: 2.0,
            ground_accel: 30.0,
            ground_decel: 20.0,
            gravity: 9.81,
            jump_speed: 5.0,
        }
    }

    const MOVE_SPEC: &str = "(walk_speed: 4.5, sprint_speed: 6.5, crouch_speed: 2.0, ground_accel: 30.0, \
        ground_decel: 20.0, gravity: 9.81, jump_speed: 5.0)";

    fn movement_file(entries: &str) -> String {
        format!("(data_version: 1, movement: [{entries}])")
    }

    fn movement_entry(id: &str, spec: &str) -> String {
        format!("(id: {id:?}, spec: {spec}),")
    }

    fn weapons_file(entries: &str) -> String {
        format!("(data_version: 1, weapons: [{entries}])")
    }

    const RIFLE_SPEC: &str = "(rounds_per_minute: 600, base_damage: 30.0, falloff_start_m: 20.0, \
        falloff_end_m: 60.0, min_damage_frac: 0.5)";

    fn weapon_entry(id: &str, spec: &str) -> String {
        format!("(id: {id:?}, name: \"Test\", spec: {spec}),")
    }

    #[test]
    fn ac1_committed_weapons_file_is_the_m0_rifle() {
        let weapons =
            parse_weapons("weapons.ron", WEAPONS).expect("committed weapons.ron must load");
        assert_eq!(weapons.len(), 1);
        assert_eq!(weapons[0].id, "tern_ar");
        assert_eq!(weapons[0].spec, m0_rifle());
        assert_eq!(weapons[0].spec.validate(), Ok(()));
    }

    #[test]
    fn ac2_committed_movement_file_is_the_provisional_default() {
        let movement =
            parse_movement("movement.ron", MOVEMENT).expect("committed movement.ron must load");
        assert_eq!(movement.len(), 1);
        assert_eq!(movement[0].id, "default");
        assert_eq!(movement[0].spec, provisional_movement());
        assert_eq!(movement[0].spec.validate(), Ok(()));
    }

    fn assert_unknown_field(result: Result<Vec<Weapon>, DataError>, want: &str) {
        match result {
            Err(DataError::UnknownField { file, field, .. }) => {
                assert_eq!(file, "w.ron");
                assert_eq!(field, want);
            }
            other => panic!("expected UnknownField({want}), got {other:?}"),
        }
    }

    #[test]
    fn ac3_unknown_fields_are_rejected_at_every_level() {
        let top = format!(
            "(data_version: 1, weapons: [{}], extra: 1)",
            weapon_entry("a", RIFLE_SPEC)
        );
        assert_unknown_field(parse_weapons("w.ron", &top), "extra");
        let entry = weapons_file(&format!(
            "(id: \"a\", name: \"A\", colour: \"red\", spec: {RIFLE_SPEC}),"
        ));
        assert_unknown_field(parse_weapons("w.ron", &entry), "colour");
        let spec = RIFLE_SPEC.replace("min_damage_frac", "recoil: 1.0, min_damage_frac");
        assert_unknown_field(
            parse_weapons("w.ron", &weapons_file(&weapon_entry("a", &spec))),
            "recoil",
        );
        let move_spec = MOVE_SPEC.replace("gravity", "air_control: 1.0, gravity");
        match parse_movement("m.ron", &movement_file(&movement_entry("a", &move_spec))) {
            Err(DataError::UnknownField { file, field, .. }) => {
                assert_eq!((file.as_str(), field.as_str()), ("m.ron", "air_control"));
            }
            other => panic!("expected UnknownField(air_control), got {other:?}"),
        }
        let move_top = "(data_version: 1, movement: [], weapons: [])";
        assert!(matches!(
            parse_movement("m.ron", move_top),
            Err(DataError::UnknownField { field, .. }) if field == "weapons"
        ));
    }

    #[test]
    fn ac4_duplicate_ids_are_rejected() {
        let text = weapons_file(&format!(
            "{}{}{}",
            weapon_entry("a", RIFLE_SPEC),
            weapon_entry("b", RIFLE_SPEC),
            weapon_entry("a", RIFLE_SPEC)
        ));
        assert_eq!(
            parse_weapons("w.ron", &text),
            Err(DataError::DuplicateId {
                file: "w.ron".into(),
                id: "a".into()
            })
        );
        let text = movement_file(&format!(
            "{}{}",
            movement_entry("default", MOVE_SPEC),
            movement_entry("default", MOVE_SPEC)
        ));
        assert_eq!(
            parse_movement("m.ron", &text),
            Err(DataError::DuplicateId {
                file: "m.ron".into(),
                id: "default".into()
            })
        );
    }

    #[test]
    fn ac5_specs_failing_sim_validation_are_rejected() {
        let cases = [
            (
                "rounds_per_minute: 600",
                "rounds_per_minute: 0",
                SpecError::ZeroFireRate,
            ),
            (
                "base_damage: 30.0",
                "base_damage: -1.0",
                SpecError::NonPositiveDamage,
            ),
            (
                "falloff_end_m: 60.0",
                "falloff_end_m: 10.0",
                SpecError::BadFalloffRange,
            ),
            (
                "min_damage_frac: 0.5",
                "min_damage_frac: 1.5",
                SpecError::MinDamageFracOutOfRange,
            ),
        ];
        for (from, to, error) in cases {
            let text = weapons_file(&format!(
                "{}{}",
                weapon_entry("ok", RIFLE_SPEC),
                weapon_entry("bad", &RIFLE_SPEC.replace(from, to))
            ));
            assert_eq!(
                parse_weapons("w.ron", &text),
                Err(DataError::InvalidWeapon {
                    file: "w.ron".into(),
                    id: "bad".into(),
                    error
                }),
                "{to}"
            );
        }
        let move_cases = [
            (
                "crouch_speed: 2.0",
                "crouch_speed: 5.0",
                MovementSpecError::BadSpeeds,
            ), // crouch > walk
            (
                "ground_decel: 20.0",
                "ground_decel: 0.0",
                MovementSpecError::BadAccel,
            ),
            (
                "gravity: 9.81",
                "gravity: -9.81",
                MovementSpecError::BadGravity,
            ),
            (
                "jump_speed: 5.0",
                "jump_speed: 0.0",
                MovementSpecError::BadJump,
            ),
        ];
        for (from, to, error) in move_cases {
            let text = movement_file(&format!(
                "{}{}",
                movement_entry("ok", MOVE_SPEC),
                movement_entry("bad", &MOVE_SPEC.replace(from, to))
            ));
            assert_eq!(
                parse_movement("m.ron", &text),
                Err(DataError::InvalidMovement {
                    file: "m.ron".into(),
                    id: "bad".into(),
                    error
                }),
                "{to}"
            );
        }
    }

    #[test]
    fn ac6_other_data_versions_are_rejected_before_schema() {
        for found in [0, 2, u32::MAX] {
            // A future file may have fields this build doesn't know: still a version error, not UnknownField.
            let text = format!("(data_version: {found}, weapons: [], new_thing: 1)");
            assert_eq!(
                parse_weapons("w.ron", &text),
                Err(DataError::UnsupportedVersion {
                    file: "w.ron".into(),
                    found,
                    expected: 1
                })
            );
        }
        assert_eq!(
            parse_movement("m.ron", "(data_version: 2, movement: [])"),
            Err(DataError::UnsupportedVersion {
                file: "m.ron".into(),
                found: 2,
                expected: 1
            })
        );
        // Every committed file carries the current version.
        for (path, text) in COMMITTED {
            assert!(text.contains("data_version: 1,"), "{path}");
        }
        assert_eq!(DATA_VERSION, 1);
    }

    #[test]
    fn ac7_malformed_text_is_rejected_with_position() {
        let cases = [
            ("", "empty"),
            ("(data_version: 1, weapons: [", "unclosed"),
            ("(weapons: [])", "missing data_version"),
            ("(data_version: \"1\", weapons: [])", "wrong type"),
            ("(data_version: 1)", "missing weapons"),
            (
                "(data_version: 1, data_version: 1, weapons: [])",
                "repeated field",
            ),
            (
                "(data_version: 1, weapons: [(id: \"a\", name: \"A\")])",
                "missing spec",
            ),
            (
                &weapons_file(&weapon_entry("a", &RIFLE_SPEC.replace("600", "-600"))),
                "negative rpm",
            ),
        ];
        for (text, why) in cases {
            match parse_weapons("w.ron", text) {
                Err(DataError::Malformed { file, message }) => {
                    assert_eq!(file, "w.ron", "{why}");
                    // ron's span prefix: `line:col` or `line:col-line:col`, then ": ".
                    let span = message.split(": ").next().unwrap_or_default();
                    assert!(
                        span.contains(':')
                            && span.split(['-', ':']).all(|p| p.parse::<usize>().is_ok()),
                        "{why}: no position in {message:?}"
                    );
                }
                other => panic!("{why}: expected Malformed, got {other:?}"),
            }
        }
    }

    #[test]
    fn ac8_bad_ids_are_rejected() {
        for id in ["", "Tern", "tern-ar", "tern ar", "térn", "a.b"] {
            let text = weapons_file(&weapon_entry(id, RIFLE_SPEC));
            assert_eq!(
                parse_weapons("w.ron", &text),
                Err(DataError::InvalidId {
                    file: "w.ron".into(),
                    id: id.into()
                }),
                "{id:?}"
            );
        }
        let ok = weapons_file(&weapon_entry("a_9", RIFLE_SPEC));
        assert!(parse_weapons("w.ron", &ok).is_ok());
    }

    #[test]
    fn errors_name_file_and_id() {
        let e = DataError::InvalidWeapon {
            file: "weapons.ron".into(),
            id: "tern_ar".into(),
            error: SpecError::ZeroFireRate,
        };
        let text = e.to_string();
        assert!(
            text.contains("weapons.ron") && text.contains("tern_ar"),
            "{text}"
        );
    }

    #[test]
    fn ac9_committed_files_round_trip() {
        for w in parse_weapons("weapons.ron", WEAPONS).unwrap() {
            let text = ron::to_string(&w).unwrap();
            assert_eq!(ron::from_str::<Weapon>(&text).unwrap(), w);
        }
        for m in parse_movement("movement.ron", MOVEMENT).unwrap() {
            let text = ron::to_string(&m).unwrap();
            assert_eq!(ron::from_str::<Movement>(&text).unwrap(), m);
        }
    }

    fn committed_hash() -> u64 {
        let files: Vec<(&str, &[u8])> = COMMITTED.iter().map(|(p, t)| (*p, t.as_bytes())).collect();
        data_hash(&files)
    }

    /// Pinned: computed independently (Python FNV-1a over the definition in `data_hash`'s doc) for the
    /// committed files. Any data change must update this value on purpose, in review.
    #[test]
    fn ac10_data_hash_is_pinned_for_committed_files() {
        assert_eq!(committed_hash(), 0x19a0_29c3_778c_3f51);
        let reversed: Vec<(&str, &[u8])> = COMMITTED
            .iter()
            .rev()
            .map(|(p, t)| (*p, t.as_bytes()))
            .collect();
        assert_eq!(data_hash(&reversed), 0x19a0_29c3_778c_3f51);
        // One byte different anywhere -> different hash.
        let edited = WEAPONS.replace("600", "601");
        assert_ne!(
            data_hash(&[
                ("movement.ron", MOVEMENT.as_bytes()),
                ("weapons.ron", edited.as_bytes())
            ]),
            committed_hash()
        );
    }

    #[test]
    fn ac11_every_data_file_is_covered() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/data");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .expect("assets/data exists")
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        on_disk.sort();
        let covered: Vec<&str> = COMMITTED.iter().map(|(p, _)| *p).collect();
        assert_eq!(
            on_disk, covered,
            "new data file: parse it in a test and add it to COMMITTED"
        );
        for (path, text) in COMMITTED {
            let on_disk = std::fs::read_to_string(format!("{dir}/{path}")).unwrap();
            assert_eq!(on_disk, text, "{path} changed since compile");
        }
        // And each one is parsed by its loader.
        assert!(parse_movement("movement.ron", MOVEMENT).is_ok());
        assert!(parse_weapons("weapons.ron", WEAPONS).is_ok());
    }

    /// Official FNV-1a 64 test vectors (http://www.isthe.com/chongo/tech/comp/fnv/).
    #[test]
    fn ac10_data_hash_matches_fnv1a_reference_vectors() {
        assert_eq!(fnv1a(FNV_OFFSET, b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(FNV_OFFSET, b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(FNV_OFFSET, b"foobar"), 0x8594_4171_f739_67e8);
        assert_eq!(data_hash(&[]), 0xcbf2_9ce4_8422_2325);
        // One file = FNV-1a of the stream from the doc comment, built by hand here.
        let mut stream = Vec::new();
        stream.extend_from_slice(&2u64.to_le_bytes());
        stream.extend_from_slice(b"ab");
        stream.extend_from_slice(&3u64.to_le_bytes());
        stream.extend_from_slice(b"xyz");
        assert_eq!(data_hash(&[("ab", b"xyz")]), fnv1a(FNV_OFFSET, &stream));
    }

    #[test]
    fn ac10_data_hash_separates_path_and_content() {
        // Same concatenated bytes, different split: must not collide (length prefixes).
        assert_ne!(data_hash(&[("ab", b"c")]), data_hash(&[("a", b"bc")]));
        assert_ne!(
            data_hash(&[("a", b"x"), ("b", b"")]),
            data_hash(&[("a", b""), ("b", b"x")])
        );
        // Adding an empty file is a change.
        assert_ne!(
            data_hash(&[("a", b"x")]),
            data_hash(&[("a", b"x"), ("e", b"")])
        );
    }

    fn arb_spec() -> impl Strategy<Value = WeaponSpec> {
        (
            1u32..=2_000,
            0.1f32..500.0,
            0.0f32..100.0,
            0.1f32..200.0,
            0.0f32..=1.0,
        )
            .prop_map(|(rpm, dmg, start, span, frac)| WeaponSpec {
                rounds_per_minute: rpm,
                base_damage: dmg,
                falloff_start_m: start,
                falloff_end_m: start + span,
                min_damage_frac: frac,
            })
    }

    fn arb_movement() -> impl Strategy<Value = MovementSpec> {
        (
            0.1f32..10.0,
            0.0f32..5.0,
            0.0f32..5.0,
            0.1f32..100.0,
            0.1f32..100.0,
            0.1f32..30.0,
            0.1f32..20.0,
        )
            .prop_map(
                |(crouch, walk_extra, sprint_extra, accel, decel, gravity, jump)| MovementSpec {
                    crouch_speed: crouch,
                    walk_speed: crouch + walk_extra,
                    sprint_speed: crouch + walk_extra + sprint_extra,
                    ground_accel: accel,
                    ground_decel: decel,
                    gravity,
                    jump_speed: jump,
                },
            )
    }

    fn arb_files() -> impl Strategy<Value = Vec<(String, Vec<u8>)>> {
        proptest::collection::btree_map(
            "[a-z/._]{1,12}",
            proptest::collection::vec(any::<u8>(), 0..64),
            1..6,
        )
        .prop_map(|m| m.into_iter().collect())
    }

    fn hash_of(files: &[(String, Vec<u8>)]) -> u64 {
        let refs: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(p, b)| (p.as_str(), b.as_slice()))
            .collect();
        data_hash(&refs)
    }

    proptest! {
        #[test]
        fn weapon_round_trip(spec in arb_spec(), id in "[a-z0-9_]{1,16}", name in ".{0,24}") {
            let w = Weapon { id, name, spec };
            let file = format!("(data_version: 1, weapons: [{}])", ron::to_string(&w).unwrap());
            prop_assert_eq!(parse_weapons("w.ron", &file), Ok(vec![w]));
        }

        #[test]
        fn movement_round_trip(spec in arb_movement(), id in "[a-z0-9_]{1,16}") {
            let m = Movement { id, spec };
            let file = format!("(data_version: 1, movement: [{}])", ron::to_string(&m).unwrap());
            prop_assert_eq!(parse_movement("m.ron", &file), Ok(vec![m]));
        }

        #[test]
        fn parse_never_panics(text in ".{0,200}") {
            let _ = parse_weapons("w.ron", &text);
            let _ = parse_movement("m.ron", &text);
        }

        #[test]
        fn data_hash_ignores_order(files in arb_files(), seed in any::<u64>()) {
            let mut shuffled = files.clone();
            // Deterministic rotation + reversal as the permutation.
            let n = shuffled.len();
            shuffled.rotate_left((seed as usize) % n);
            if seed & 1 == 1 { shuffled.reverse(); }
            prop_assert_eq!(hash_of(&files), hash_of(&shuffled));
        }

        #[test]
        fn data_hash_changes_on_any_byte_flip(files in arb_files(), pick in any::<usize>(), bit in 0u8..8) {
            let before = hash_of(&files);
            let mut changed = files.clone();
            let n = changed.len();
            let (path, bytes) = &mut changed[pick % n];
            let at = (pick / n) % (path.len() + bytes.len());
            if at < path.len() {
                // Flip a path byte, staying ASCII (and so valid UTF-8): toggle a low bit of the letter.
                let mut p = path.clone().into_bytes();
                p[at] ^= 1 << (bit % 7);
                *path = String::from_utf8(p).unwrap();
            } else {
                bytes[at - path.len()] ^= 1 << bit;
            }
            prop_assert_ne!(before, hash_of(&changed));
        }
    }
}

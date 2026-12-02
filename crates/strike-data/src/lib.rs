//! Gameplay data schemas loaded from RON and validated (contract: `docs/contracts/gameplay-data.yaml`).
//!
//! The files live in `assets/data/` and are compiled into the build ([`FILES`]), so the core install needs no
//! IO to load them and the bytes that are hashed ([`bundled_hash`]) are exactly the bytes that are parsed
//! ([`bundled_weapons`], [`bundled_movement`]). [`parse_weapons`] / [`parse_movement`] take any text, for
//! tests and tools. Values come back strongly typed and already checked by strike-sim's own `validate()`.
//! Errors always name the file, and the entry id where there is one.
//!
//! Two different "versions" exist, do not mix them up:
//! - [`DATA_VERSION`]: the schema number written in every file (`data_version: 1`). Files with another number
//!   are rejected. It does not change when values change.
//! - [`bundled_hash`]: the content hash of all data files. This is what the join handshake compares
//!   (`strike_proto::handshake::Hello::gameplay_data_version`), so builds whose values differ can't play together.

use std::collections::HashSet;
use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use strike_sim::movement::{MovementSpec, MovementSpecError};
use strike_sim::weapon::{SpecError, WeaponSpec};

/// Schema version of the gameplay data files under `assets/data/`. Every file starts with
/// `data_version: N`; any other value is rejected (AGENTS.md invariant 6). Bump on any schema change.
/// NOT the join-handshake value: that is [`bundled_hash`].
pub const DATA_VERSION: u32 = 1;

const MOVEMENT: (&str, &str) = (
    "movement.ron",
    include_str!("../../../assets/data/movement.ron"),
);
const WEAPONS: (&str, &str) = (
    "weapons.ron",
    include_str!("../../../assets/data/weapons.ron"),
);

/// Every gameplay data file of this build: (path relative to `assets/data/`, text), sorted by path.
/// A test checks this matches the `assets/data` directory exactly.
pub const FILES: &[(&str, &str)] = &[MOVEMENT, WEAPONS];

/// [`data_hash`] of [`FILES`]: the value this build sends and expects in the join handshake.
pub fn bundled_hash() -> u64 {
    let files: Vec<(&str, &[u8])> = FILES.iter().map(|(p, t)| (*p, t.as_bytes())).collect();
    data_hash(&files)
}

/// The bundled `weapons.ron` (the same bytes [`bundled_hash`] covers), parsed and validated.
pub fn bundled_weapons() -> Result<Vec<Weapon>, DataError> {
    parse_weapons(WEAPONS.0, WEAPONS.1)
}

/// The bundled `movement.ron` (the same bytes [`bundled_hash`] covers), parsed and validated.
pub fn bundled_movement() -> Result<Vec<Movement>, DataError> {
    parse_movement(MOVEMENT.0, MOVEMENT.1)
}

/// The movement entry every `movement.ron` must have.
pub const DEFAULT_MOVEMENT_ID: &str = "default";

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
/// Renamed so error messages say `WeaponSpec`, not this internal name.
#[derive(Serialize, Deserialize)]
#[serde(remote = "WeaponSpec", rename = "WeaponSpec", deny_unknown_fields)]
struct WeaponSpecDef {
    rounds_per_minute: u32,
    base_damage: f32,
    falloff_start_m: f32,
    falloff_end_m: f32,
    min_damage_frac: f32,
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
#[serde(remote = "MovementSpec", rename = "MovementSpec", deny_unknown_fields)]
struct MovementSpecDef {
    walk_speed: f32,
    sprint_speed: f32,
    crouch_speed: f32,
    ground_accel: f32,
    ground_decel: f32,
    gravity: f32,
    jump_speed: f32,
}

// Top-level structs. Each file has a lenient header (only `data_version`, other fields ignored) read first,
// so a file from another schema version is reported as a version problem rather than as unknown or missing
// fields, and a strict one. Header and strict struct share a name, so an optional RON struct name
// (`WeaponsData(...)`) is accepted or rejected the same way by both passes.

#[derive(Deserialize)]
#[serde(rename = "WeaponsData")]
struct WeaponsHeader {
    data_version: u32,
}

#[derive(Deserialize)]
#[serde(rename = "WeaponsData", deny_unknown_fields)]
struct WeaponsData {
    // Checked by the header pass; listed so the strict pass accepts the field.
    #[serde(rename = "data_version")]
    _data_version: u32,
    weapons: Vec<Weapon>,
}

#[derive(Deserialize)]
#[serde(rename = "MovementData")]
struct MovementHeader {
    data_version: u32,
}

#[derive(Deserialize)]
#[serde(rename = "MovementData", deny_unknown_fields)]
struct MovementData {
    #[serde(rename = "data_version")]
    _data_version: u32,
    movement: Vec<Movement>,
}

/// Why a gameplay data file was rejected. `file` is the path the caller passed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataError {
    /// Not valid RON, a wrong type, a missing or repeated field, or a leading UTF-8 BOM.
    /// `message` has ron's `line:column` where ron reported the problem.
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
    /// The file's entry list is empty.
    Empty { file: String },
    /// `movement.ron` has no entry with id [`DEFAULT_MOVEMENT_ID`].
    MissingDefault { file: String },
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

/// The rule behind each sim error, naming the data fields (strike-sim's errors carry no text).
fn weapon_rule(e: SpecError) -> &'static str {
    match e {
        SpecError::ZeroFireRate => "rounds_per_minute must be > 0",
        SpecError::NonPositiveDamage => "base_damage must be finite and > 0",
        SpecError::BadFalloffRange => {
            "falloff_start_m must be >= 0 and falloff_end_m > falloff_start_m (both finite)"
        }
        SpecError::MinDamageFracOutOfRange => "min_damage_frac must be in [0, 1]",
    }
}

fn movement_rule(e: MovementSpecError) -> &'static str {
    match e {
        MovementSpecError::BadSpeeds => {
            "crouch_speed, walk_speed and sprint_speed must be finite and > 0, with \
             crouch_speed <= walk_speed <= sprint_speed"
        }
        MovementSpecError::BadAccel => "ground_accel and ground_decel must be finite and > 0",
        MovementSpecError::BadGravity => "gravity must be finite and > 0",
        MovementSpecError::BadJump => "jump_speed must be finite and > 0",
    }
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
            Self::Empty { file } => write!(f, "{file}: has no entries"),
            Self::MissingDefault { file } => {
                write!(f, "{file}: needs an entry with id {DEFAULT_MOVEMENT_ID:?}")
            }
            Self::InvalidId { file, id } => {
                write!(f, "{file}: invalid id {id:?} (use only a-z, 0-9 and _)")
            }
            Self::DuplicateId { file, id } => write!(f, "{file}: duplicate id {id:?}"),
            Self::InvalidWeapon { file, id, error } => {
                write!(f, "{file}: weapon {id:?}: {}", weapon_rule(*error))
            }
            Self::InvalidMovement { file, id, error } => {
                write!(f, "{file}: movement {id:?}: {}", movement_rule(*error))
            }
        }
    }
}

impl std::error::Error for DataError {}

/// Parses `weapons.ron`. Checks, in this order: no BOM, RON syntax, `data_version`, the schema (unknown
/// fields rejected), a non-empty list, then each entry in file order: id, uniqueness,
/// [`WeaponSpec::validate`]. Returns the first error.
pub fn parse_weapons(file: &str, text: &str) -> Result<Vec<Weapon>, DataError> {
    check_text(file, text)?;
    check_version(file, de::<WeaponsHeader>(file, text)?.data_version)?;
    let weapons = de::<WeaponsData>(file, text)?.weapons;
    check_entries(file, &weapons, |w| {
        (
            w.id.as_str(),
            w.spec.validate().map_err(|error| DataError::InvalidWeapon {
                file: file.to_owned(),
                id: w.id.clone(),
                error,
            }),
        )
    })?;
    Ok(weapons)
}

/// Parses `movement.ron`, with the same checks and order as [`parse_weapons`] ([`MovementSpec::validate`]),
/// and finally requires an entry with id [`DEFAULT_MOVEMENT_ID`].
pub fn parse_movement(file: &str, text: &str) -> Result<Vec<Movement>, DataError> {
    check_text(file, text)?;
    check_version(file, de::<MovementHeader>(file, text)?.data_version)?;
    let movement = de::<MovementData>(file, text)?.movement;
    check_entries(file, &movement, |m| {
        (
            m.id.as_str(),
            m.spec
                .validate()
                .map_err(|error| DataError::InvalidMovement {
                    file: file.to_owned(),
                    id: m.id.clone(),
                    error,
                }),
        )
    })?;
    if !movement.iter().any(|m| m.id == DEFAULT_MOVEMENT_ID) {
        return Err(DataError::MissingDefault {
            file: file.to_owned(),
        });
    }
    Ok(movement)
}

/// A BOM would parse fine in some editors' eyes but changes the hashed bytes: reject it with a clear fix.
fn check_text(file: &str, text: &str) -> Result<(), DataError> {
    if text.starts_with('\u{feff}') {
        return Err(DataError::Malformed {
            file: file.to_owned(),
            message: "file starts with a UTF-8 BOM; save without BOM".to_owned(),
        });
    }
    Ok(())
}

fn check_version(file: &str, found: u32) -> Result<(), DataError> {
    if found != DATA_VERSION {
        return Err(DataError::UnsupportedVersion {
            file: file.to_owned(),
            found,
            expected: DATA_VERSION,
        });
    }
    Ok(())
}

fn de<T: DeserializeOwned>(file: &str, text: &str) -> Result<T, DataError> {
    ron::from_str(text).map_err(|e| {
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
    })
}

/// Non-empty list; per entry in order: well-formed id, unique id, then the entry's own validation.
fn check_entries<E>(
    file: &str,
    entries: &[E],
    id_and_validity: impl Fn(&E) -> (&str, Result<(), DataError>),
) -> Result<(), DataError> {
    if entries.is_empty() {
        return Err(DataError::Empty {
            file: file.to_owned(),
        });
    }
    let mut seen = HashSet::new();
    for e in entries {
        let (id, valid) = id_and_validity(e);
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
        valid?;
    }
    Ok(())
}

/// Stable 64-bit hash of a set of gameplay data files: `(path relative to assets/data/, raw bytes)`.
/// Use [`bundled_hash`] for this build's own data.
///
/// For the join-handshake compatibility check (ARCHITECTURE.md §8: hash of `assets/data/**` must match the
/// host). It catches accidental mismatches only and is NOT a security measure: anyone can forge a collision.
///
/// Definition (stable across platforms, builds and Rust versions): FNV-1a 64 over the files sorted by
/// `(path, bytes)`, each fed as `path.len()` (u64 LE), path bytes, `bytes.len()` (u64 LE), bytes. The length
/// prefixes keep path/content boundaries unambiguous; sorting makes the input order irrelevant. Bytes are
/// hashed as given: `.gitattributes` keeps data files LF so every checkout hashes the same.
///
/// # Panics
/// If the paths are not canonical (see [`is_canonical_path`]) or not unique: two spellings of one file
/// would otherwise hash differently.
pub fn data_hash(files: &[(&str, &[u8])]) -> u64 {
    let mut sorted = files.to_vec();
    sorted.sort_unstable();
    assert!(
        sorted.iter().all(|(p, _)| is_canonical_path(p)),
        "data_hash: non-canonical path in {:?}",
        sorted.iter().map(|(p, _)| *p).collect::<Vec<_>>()
    );
    assert!(
        sorted.windows(2).all(|w| w[0].0 != w[1].0),
        "data_hash: duplicate path"
    );
    let mut h = FNV_OFFSET;
    for (path, bytes) in sorted {
        for part in [path.as_bytes(), bytes] {
            h = fnv1a(h, &(part.len() as u64).to_le_bytes());
            h = fnv1a(h, part);
        }
    }
    h
}

/// A path relative to `assets/data/`: `/`-separated (no `\`), no leading `/`, and every component non-empty
/// and neither `.` nor `..`.
pub fn is_canonical_path(path: &str) -> bool {
    !path.contains('\\')
        && path
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != "..")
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
        let weapons = bundled_weapons().expect("committed weapons.ron must load");
        assert_eq!(weapons.len(), 1);
        assert_eq!(weapons[0].id, "tern_ar");
        assert_eq!(weapons[0].spec, m0_rifle());
        assert_eq!(weapons[0].spec.validate(), Ok(()));
    }

    #[test]
    fn ac2_committed_movement_file_is_the_provisional_default() {
        let movement = bundled_movement().expect("committed movement.ron must load");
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
        for (path, text) in FILES {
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
    fn ac9_committed_files_round_trip() {
        for w in bundled_weapons().unwrap() {
            let text = ron::to_string(&w).unwrap();
            assert_eq!(ron::from_str::<Weapon>(&text).unwrap(), w);
        }
        for m in bundled_movement().unwrap() {
            let text = ron::to_string(&m).unwrap();
            assert_eq!(ron::from_str::<Movement>(&text).unwrap(), m);
        }
    }

    const PINNED_HASH: u64 = 0x19a0_29c3_778c_3f51;

    /// Pinned: computed independently (Python FNV-1a over the definition in `data_hash`'s doc) for the
    /// committed files. Any data change must update this value on purpose, in review.
    #[test]
    fn ac10_bundled_hash_is_pinned_for_committed_files() {
        assert_eq!(bundled_hash(), PINNED_HASH);
        // The bundled helpers parse exactly the hashed bytes: same paths, same text as FILES.
        let weapons = FILES.iter().find(|(p, _)| *p == "weapons.ron").unwrap().1;
        let movement = FILES.iter().find(|(p, _)| *p == "movement.ron").unwrap().1;
        assert_eq!(bundled_weapons(), parse_weapons("weapons.ron", weapons));
        assert_eq!(bundled_movement(), parse_movement("movement.ron", movement));
        assert_eq!(WEAPONS, ("weapons.ron", weapons));
        assert_eq!(MOVEMENT, ("movement.ron", movement));
        // Order of the input does not matter; one byte different anywhere does.
        let reversed: Vec<(&str, &[u8])> = FILES
            .iter()
            .rev()
            .map(|(p, t)| (*p, t.as_bytes()))
            .collect();
        assert_eq!(data_hash(&reversed), PINNED_HASH);
        let edited = weapons.replace("600", "601");
        assert_ne!(
            data_hash(&[
                ("movement.ron", movement.as_bytes()),
                ("weapons.ron", edited.as_bytes())
            ]),
            PINNED_HASH
        );
    }

    #[test]
    fn ac11_files_match_the_data_directory() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/data");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .expect("assets/data exists")
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        on_disk.sort();
        let listed: Vec<&str> = FILES.iter().map(|(p, _)| *p).collect();
        assert_eq!(
            on_disk, listed,
            "every assets/data file must be in strike_data::FILES (sorted)"
        );
        for (path, text) in FILES {
            let bytes = std::fs::read_to_string(format!("{dir}/{path}")).unwrap();
            assert_eq!(&bytes, text, "{path} changed since compile");
        }
    }

    #[test]
    fn ac12_empty_lists_and_missing_default_are_rejected() {
        assert_eq!(
            parse_weapons("w.ron", "(data_version: 1, weapons: [])"),
            Err(DataError::Empty {
                file: "w.ron".into()
            })
        );
        assert_eq!(
            parse_movement("m.ron", "(data_version: 1, movement: [])"),
            Err(DataError::Empty {
                file: "m.ron".into()
            })
        );
        let no_default = movement_file(&movement_entry("heavy", MOVE_SPEC));
        assert_eq!(
            parse_movement("m.ron", &no_default),
            Err(DataError::MissingDefault {
                file: "m.ron".into()
            })
        );
        let with_default = movement_file(&format!(
            "{}{}",
            movement_entry("heavy", MOVE_SPEC),
            movement_entry("default", MOVE_SPEC)
        ));
        assert_eq!(
            parse_movement("m.ron", &with_default).map(|m| m.len()),
            Ok(2)
        );
    }

    #[test]
    fn ac13_leading_bom_is_rejected() {
        let weapons = format!("\u{feff}{}", WEAPONS.1);
        let movement = format!("\u{feff}{}", MOVEMENT.1);
        let want = |file: &str| DataError::Malformed {
            file: file.into(),
            message: "file starts with a UTF-8 BOM; save without BOM".into(),
        };
        assert_eq!(parse_weapons("w.ron", &weapons), Err(want("w.ron")));
        assert_eq!(parse_movement("m.ron", &movement), Err(want("m.ron")));
    }

    fn malformed_message(r: Result<Vec<Weapon>, DataError>) -> String {
        match r {
            Err(DataError::Malformed { message, .. } | DataError::UnknownField { message, .. }) => {
                message
            }
            other => panic!("expected a parse error, got {other:?}"),
        }
    }

    #[test]
    fn ac14_messages_use_schema_names_not_internal_ones() {
        // Missing spec field: ron names the struct.
        let spec = RIFLE_SPEC.replace("min_damage_frac: 0.5", "");
        let m = malformed_message(parse_weapons(
            "w.ron",
            &weapons_file(&weapon_entry("a", &spec)),
        ));
        assert!(m.contains("WeaponSpec") && !m.contains("Def"), "{m}");
        let spec = MOVE_SPEC.replace("jump_speed: 5.0", "");
        let r = parse_movement("m.ron", &movement_file(&movement_entry("default", &spec)));
        let m = match r {
            Err(DataError::Malformed { message, .. }) => message,
            other => panic!("{other:?}"),
        };
        assert!(m.contains("MovementSpec") && !m.contains("Def"), "{m}");
        // Named top-level struct: the right name is accepted, a wrong one gets the schema name, never an
        // internal one like Header.
        let named = format!(
            "WeaponsData{}",
            weapons_file(&weapon_entry("a", RIFLE_SPEC))
        );
        assert!(parse_weapons("w.ron", &named).is_ok());
        let wrong = format!("Weapons{}", weapons_file(&weapon_entry("a", RIFLE_SPEC)));
        let m = malformed_message(parse_weapons("w.ron", &wrong));
        assert!(m.contains("WeaponsData") && !m.contains("Header"), "{m}");
        let named = format!(
            "MovementData{}",
            movement_file(&movement_entry("default", MOVE_SPEC))
        );
        assert!(parse_movement("m.ron", &named).is_ok());
    }

    #[test]
    fn ac14_sim_errors_name_their_fields() {
        let weapon = [
            (SpecError::ZeroFireRate, &["rounds_per_minute"][..]),
            (SpecError::NonPositiveDamage, &["base_damage"]),
            (
                SpecError::BadFalloffRange,
                &["falloff_start_m", "falloff_end_m"],
            ),
            (
                SpecError::MinDamageFracOutOfRange,
                &["min_damage_frac", "[0, 1]"],
            ),
        ];
        for (error, fields) in weapon {
            let e = DataError::InvalidWeapon {
                file: "weapons.ron".into(),
                id: "tern_ar".into(),
                error,
            };
            let text = e.to_string();
            assert!(
                text.contains("weapons.ron") && text.contains("tern_ar"),
                "{text}"
            );
            for f in fields {
                assert!(text.contains(f), "{error:?}: {text}");
            }
        }
        let movement = [
            (
                MovementSpecError::BadSpeeds,
                &["crouch_speed", "walk_speed", "sprint_speed"][..],
            ),
            (
                MovementSpecError::BadAccel,
                &["ground_accel", "ground_decel"],
            ),
            (MovementSpecError::BadGravity, &["gravity"]),
            (MovementSpecError::BadJump, &["jump_speed"]),
        ];
        for (error, fields) in movement {
            let e = DataError::InvalidMovement {
                file: "movement.ron".into(),
                id: "default".into(),
                error,
            };
            let text = e.to_string();
            assert!(
                text.contains("movement.ron") && text.contains("default"),
                "{text}"
            );
            for f in fields {
                assert!(text.contains(f), "{error:?}: {text}");
            }
        }
    }

    #[test]
    fn ac15_data_hash_paths_must_be_canonical() {
        for ok in ["weapons.ron", "maps/arena.ron", "a/b/c"] {
            assert!(is_canonical_path(ok), "{ok}");
        }
        for bad in [
            "",
            "/weapons.ron",
            "maps\\arena.ron",
            "../x.ron",
            "a/../b",
            "./a",
            "a//b",
            "a/",
        ] {
            assert!(!is_canonical_path(bad), "{bad:?}");
        }
    }

    #[test]
    #[should_panic(expected = "duplicate path")]
    fn ac15_data_hash_rejects_duplicate_paths() {
        data_hash(&[("a.ron", b"x"), ("a.ron", b"y")]);
    }

    #[test]
    #[should_panic(expected = "non-canonical path")]
    fn ac15_data_hash_rejects_non_canonical_paths() {
        data_hash(&[("../a.ron", b"x")]);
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
            "[a-z_]{1,6}(/[a-z_]{1,6}){0,2}(\\.ron)?",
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
        fn movement_round_trip(spec in arb_movement()) {
            let m = Movement { id: DEFAULT_MOVEMENT_ID.into(), spec };
            let file = format!("(data_version: 1, movement: [{}])", ron::to_string(&m).unwrap());
            prop_assert_eq!(parse_movement("m.ron", &file), Ok(vec![m]));
        }

        #[test]
        fn parse_never_panics(text in ".{0,200}") {
            let _ = parse_weapons("w.ron", &text);
            let _ = parse_movement("m.ron", &text);
        }

        /// AC-7 on realistic input: the committed files with random byte flips, truncation and splicing.
        /// Never panics; anything accepted still satisfies the guarantees (valid specs, unique ids).
        #[test]
        fn mutated_committed_files_never_panic(
            a in 0..FILES.len(), b in 0..FILES.len(),
            flips in proptest::collection::vec((any::<usize>(), 0u8..8), 0..4),
            cut in any::<usize>(), splice_at in any::<usize>(), op in 0u8..3,
        ) {
            let base = FILES[a].1.as_bytes();
            let mut bytes = base.to_vec();
            match op {
                0 => for (at, bit) in &flips { let i = at % bytes.len(); bytes[i] ^= 1 << bit; },
                1 => bytes.truncate(cut % (bytes.len() + 1)),
                _ => {
                    let other = FILES[b].1.as_bytes();
                    bytes.truncate(cut % (bytes.len() + 1));
                    bytes.extend_from_slice(&other[splice_at % (other.len() + 1)..]);
                }
            }
            let text = String::from_utf8_lossy(&bytes);
            if let Ok(ws) = parse_weapons("w.ron", &text) {
                prop_assert!(!ws.is_empty() && ws.iter().all(|w| w.spec.validate().is_ok()));
                let ids: HashSet<&str> = ws.iter().map(|w| w.id.as_str()).collect();
                prop_assert_eq!(ids.len(), ws.len());
            }
            if let Ok(ms) = parse_movement("m.ron", &text) {
                prop_assert!(ms.iter().all(|m| m.spec.validate().is_ok()));
                prop_assert!(ms.iter().any(|m| m.id == DEFAULT_MOVEMENT_ID));
                let ids: HashSet<&str> = ms.iter().map(|m| m.id.as_str()).collect();
                prop_assert_eq!(ids.len(), ms.len());
            }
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
            // Paths must stay canonical and unique (data_hash's contract).
            prop_assume!(changed.iter().all(|(p, _)| is_canonical_path(p)));
            let mut paths: Vec<&str> = changed.iter().map(|(p, _)| p.as_str()).collect();
            paths.sort_unstable();
            paths.dedup();
            prop_assume!(paths.len() == changed.len());
            prop_assert_ne!(before, hash_of(&changed));
        }
    }
}

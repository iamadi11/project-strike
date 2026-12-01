//! Movement rules: kinematic ground movement, jumping, and the server's move validation.
//!
//! Flat world for now: the ground is the plane y = 0 and nothing else exists. Collision with real map
//! geometry is the engine's job (strike-game / avian). These rules decide speeds, accelerations and which
//! displacements are physically possible — the part the server needs to reject impossible client moves.
//! Values come from data (`strike-data`) in later milestones; nothing here is tuned for balance.

use crate::Vec3;

/// Data-driven movement parameters. Speeds in m/s, accelerations in m/s².
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MovementSpec {
    /// Ground speed cap when neither sprinting nor crouching.
    pub walk_speed: f32,
    /// Ground speed cap while sprinting. Also the cap on horizontal speed in the air.
    pub sprint_speed: f32,
    /// Ground speed cap while crouching (wins over sprint).
    pub crouch_speed: f32,
    /// Rate at which ground velocity approaches the wished velocity while there is input.
    pub ground_accel: f32,
    /// Rate at which ground velocity decays to rest with no input (ground friction).
    pub ground_decel: f32,
    /// Downward acceleration while airborne (positive number).
    pub gravity: f32,
    /// Upward speed given by a jump.
    pub jump_speed: f32,
}

/// Why a [`MovementSpec`] was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovementSpecError {
    /// A speed is non-finite or <= 0, or `crouch <= walk <= sprint` does not hold.
    BadSpeeds,
    BadAccel,
    BadGravity,
    BadJump,
}

impl MovementSpec {
    /// Rejects specs that would make the rules below meaningless. Data loading must call this.
    pub fn validate(&self) -> Result<(), MovementSpecError> {
        let positive = |v: f32| v.is_finite() && v > 0.0;
        let speeds_ok = positive(self.crouch_speed)
            && positive(self.walk_speed)
            && positive(self.sprint_speed)
            && self.crouch_speed <= self.walk_speed
            && self.walk_speed <= self.sprint_speed;
        if !speeds_ok {
            return Err(MovementSpecError::BadSpeeds);
        }
        if !(positive(self.ground_accel) && positive(self.ground_decel)) {
            return Err(MovementSpecError::BadAccel);
        }
        if !positive(self.gravity) {
            return Err(MovementSpecError::BadGravity);
        }
        if !positive(self.jump_speed) {
            return Err(MovementSpecError::BadJump);
        }
        Ok(())
    }

    /// Ground speed cap for the stance `input` asks for. Crouch wins over sprint.
    pub fn max_ground_speed(&self, input: &MoveInput) -> f32 {
        if input.crouch {
            self.crouch_speed
        } else if input.sprint {
            self.sprint_speed
        } else {
            self.walk_speed
        }
    }
}

/// One tick of player intent (from `strike-input`, untrusted on the server).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MoveInput {
    /// Wished direction on the ground plane as `[x, z]`. Longer than 1 is scaled down to 1 (analog sticks may
    /// ask for less); any non-finite component means "no input".
    pub wish: [f32; 2],
    pub sprint: bool,
    pub crouch: bool,
    pub jump: bool,
}

impl MoveInput {
    fn wish_dir(&self) -> Vec3 {
        let [x, z] = self.wish;
        let v = Vec3::new(x, 0.0, z);
        let len = v.length();
        if !len.is_finite() {
            Vec3::ZERO
        } else if len > 1.0 {
            v * (1.0 / len)
        } else {
            v
        }
    }
}

/// Kinematic state of one player. `grounded` means standing on the floor (y = 0).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MoveState {
    pub position: Vec3,
    pub velocity: Vec3,
    pub grounded: bool,
}

/// Advances `state` by one fixed step of `dt` seconds. `spec` must have passed [`MovementSpec::validate`].
///
/// Pure function: same arguments, same bits. `dt` is the server's fixed tick (not client data); a non-finite
/// or non-positive `dt` returns the state unchanged.
///
/// Horizontal: on the ground, velocity moves toward `wish * stance cap` by at most `ground_accel * dt`
/// (`ground_decel * dt` with no input), then is clamped to the stance cap. Position uses the new velocity
/// (semi-implicit Euler). Vertical: exact constant-gravity kinematics within the tick, landing on y = 0.
///
/// ponytail: changing stance on the ground clamps speed to the new cap instantly, and there is no air control
/// (airborne horizontal velocity is only clamped to `sprint_speed`). Smoothing/slide/air control is crouch
/// polish, out of scope for M1-2.
pub fn step(state: &MoveState, input: &MoveInput, spec: &MovementSpec, dt: f32) -> MoveState {
    if !(dt.is_finite() && dt > 0.0) {
        return *state;
    }
    // A grounded flag above the floor is inconsistent; treat it as airborne so it can never jump mid-air.
    let mut grounded = state.grounded && state.position.y <= 0.0;

    let mut horizontal = Vec3::new(state.velocity.x, 0.0, state.velocity.z);
    let cap = if grounded {
        let cap = spec.max_ground_speed(input);
        let wish = input.wish_dir();
        let (target, rate) = if wish == Vec3::ZERO {
            (Vec3::ZERO, spec.ground_decel)
        } else {
            (wish * cap, spec.ground_accel)
        };
        horizontal = move_towards(horizontal, target, rate * dt);
        cap
    } else {
        spec.sprint_speed
    };
    let horizontal = clamp_length(horizontal, cap);
    let mut position = state.position + horizontal * dt;

    // Nothing launches a player upward faster than a jump.
    let mut vy = state.velocity.y.min(spec.jump_speed);
    if grounded && input.jump {
        vy = spec.jump_speed;
        grounded = false;
    }
    if grounded {
        vy = 0.0;
    } else {
        position.y = state.position.y + vy * dt - 0.5 * spec.gravity * dt * dt;
        vy -= spec.gravity * dt;
        if position.y <= 0.0 {
            position.y = 0.0;
            vy = 0.0;
            grounded = true;
        }
    }

    MoveState {
        position,
        velocity: Vec3::new(horizontal.x, vy, horizontal.z),
        grounded,
    }
}

fn move_towards(current: Vec3, target: Vec3, max_delta: f32) -> Vec3 {
    let delta = target - current;
    let len = delta.length();
    if len <= max_delta {
        target
    } else {
        current + delta * (max_delta / len)
    }
}

fn clamp_length(v: Vec3, max: f32) -> Vec3 {
    let len = v.length();
    if len > max { v * (max / len) } else { v }
}

/// Why [`validate_move`] rejected a claimed move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveRejection {
    /// `dt` is non-finite or <= 0, or `tolerance` is non-finite or < 0.
    BadParams,
    NonFinite,
    /// Horizontal displacement or speed above `sprint_speed` (teleport / speed hack).
    TooFast,
    /// Rising, or upward speed, beyond what a jump allows (fly hack).
    TooHigh,
    /// Dropping, or downward speed, beyond free fall from the previous vertical speed.
    TooLow,
    BelowFloor,
    /// Claims to be standing on the floor while in the air (would allow infinite jumps).
    GroundedInAir,
}

/// Server-side check that `next` is reachable from the authoritative `prev` within `dt` seconds.
///
/// Accepts every output of [`step`] (with any `tolerance` covering float rounding, e.g. 1e-3). `tolerance`
/// is absolute slack added to every bound: metres for positions, m/s for velocities. Non-finite values are
/// rejected first and the remaining bounds are written to fail closed on NaN. The claimed velocity and `grounded` flag are checked too, because the
/// server uses `next` as the next tick's `prev`.
pub fn validate_move(
    prev: &MoveState,
    next: &MoveState,
    dt: f32,
    spec: &MovementSpec,
    tolerance: f32,
) -> Result<(), MoveRejection> {
    if !(dt.is_finite() && dt > 0.0 && tolerance.is_finite() && tolerance >= 0.0) {
        return Err(MoveRejection::BadParams);
    }
    let finite = prev.position.is_finite()
        && prev.velocity.is_finite()
        && next.position.is_finite()
        && next.velocity.is_finite();
    if !finite {
        return Err(MoveRejection::NonFinite);
    }

    let d = next.position - prev.position;
    let ground_distance = (d.x * d.x + d.z * d.z).sqrt();
    let ground_speed =
        (next.velocity.x * next.velocity.x + next.velocity.z * next.velocity.z).sqrt();
    let max_speed = spec.sprint_speed + tolerance;
    if !(ground_distance <= spec.sprint_speed * dt + tolerance && ground_speed <= max_speed) {
        return Err(MoveRejection::TooFast);
    }

    // Upward speed never exceeds jump_speed, and gravity only slows it.
    if !(d.y <= spec.jump_speed * dt + tolerance && next.velocity.y <= spec.jump_speed + tolerance)
    {
        return Err(MoveRejection::TooHigh);
    }

    // Fastest legal descent: free fall starting from the previous downward speed.
    let fall_speed = prev.velocity.y.min(0.0);
    let min_dy = fall_speed * dt - 0.5 * spec.gravity * dt * dt;
    let min_vy = fall_speed - spec.gravity * dt;
    if !(d.y >= min_dy - tolerance && next.velocity.y >= min_vy - tolerance) {
        return Err(MoveRejection::TooLow);
    }

    if next.position.y < -tolerance {
        return Err(MoveRejection::BelowFloor);
    }
    if next.grounded && next.position.y > tolerance {
        return Err(MoveRejection::GroundedInAir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const DT: f32 = 1.0 / 30.0;
    const TOL: f32 = 1e-3;

    fn spec() -> MovementSpec {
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

    fn standing() -> MoveState {
        MoveState {
            grounded: true,
            ..MoveState::default()
        }
    }

    fn walk(x: f32, z: f32) -> MoveInput {
        MoveInput {
            wish: [x, z],
            ..MoveInput::default()
        }
    }

    fn ground_speed(s: &MoveState) -> f32 {
        (s.velocity.x * s.velocity.x + s.velocity.z * s.velocity.z).sqrt()
    }

    fn run(mut s: MoveState, input: MoveInput, ticks: usize) -> MoveState {
        for _ in 0..ticks {
            s = step(&s, &input, &spec(), DT);
        }
        s
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() <= 1e-4
    }

    // AC-1
    #[test]
    fn sane_spec_is_valid() {
        assert_eq!(spec().validate(), Ok(()));
    }

    // AC-1
    #[test]
    fn invalid_specs_are_rejected() {
        use MovementSpecError::*;
        let s = spec();
        let cases = [
            (
                MovementSpec {
                    walk_speed: 0.0,
                    ..s
                },
                BadSpeeds,
            ),
            (
                MovementSpec {
                    crouch_speed: -1.0,
                    ..s
                },
                BadSpeeds,
            ),
            (
                MovementSpec {
                    sprint_speed: f32::NAN,
                    ..s
                },
                BadSpeeds,
            ),
            (
                MovementSpec {
                    sprint_speed: f32::INFINITY,
                    ..s
                },
                BadSpeeds,
            ),
            (
                MovementSpec {
                    sprint_speed: 4.0,
                    ..s
                },
                BadSpeeds,
            ), // sprint slower than walk
            (
                MovementSpec {
                    crouch_speed: 5.0,
                    ..s
                },
                BadSpeeds,
            ), // crouch faster than walk
            (
                MovementSpec {
                    ground_accel: 0.0,
                    ..s
                },
                BadAccel,
            ),
            (
                MovementSpec {
                    ground_decel: f32::NAN,
                    ..s
                },
                BadAccel,
            ),
            (MovementSpec { gravity: 0.0, ..s }, BadGravity),
            (
                MovementSpec {
                    gravity: -9.81,
                    ..s
                },
                BadGravity,
            ),
            (
                MovementSpec {
                    jump_speed: 0.0,
                    ..s
                },
                BadJump,
            ),
            (
                MovementSpec {
                    jump_speed: f32::INFINITY,
                    ..s
                },
                BadJump,
            ),
        ];
        for (spec, err) in cases {
            assert_eq!(spec.validate(), Err(err), "{spec:?}");
        }
    }

    // AC-2: accel 30 m/s² at 30 Hz adds exactly 1 m/s per tick; walk cap 4.5 is reached on tick 5.
    #[test]
    fn walk_accelerates_at_ground_accel_then_caps() {
        let mut s = standing();
        let mut expected_x = 0.0;
        for n in 1..=5 {
            s = step(&s, &walk(1.0, 0.0), &spec(), DT);
            let v = (n as f32).min(4.5);
            expected_x += v * DT; // semi-implicit Euler: position uses the new velocity
            assert!(close(s.velocity.x, v), "tick {n}: {}", s.velocity.x);
            assert!(
                close(s.position.x, expected_x),
                "tick {n}: {}",
                s.position.x
            );
        }
        // (1 + 2 + 3 + 4 + 4.5) / 30
        assert!(close(s.position.x, 14.5 / 30.0));
        let s = run(s, walk(1.0, 0.0), 60);
        assert!(close(s.velocity.x, 4.5) && s.velocity.z == 0.0 && s.velocity.y == 0.0);
        assert!(s.grounded && s.position.y == 0.0);
    }

    // AC-2
    #[test]
    fn stance_caps_and_crouch_beats_sprint() {
        let sprint = MoveInput {
            sprint: true,
            ..walk(0.0, 1.0)
        };
        let crouch = MoveInput {
            crouch: true,
            ..walk(0.0, 1.0)
        };
        let both = MoveInput {
            sprint: true,
            crouch: true,
            ..walk(0.0, 1.0)
        };
        let sprinting = run(standing(), sprint, 60);
        assert!(close(ground_speed(&sprinting), 6.5));
        assert!(close(ground_speed(&run(standing(), crouch, 60)), 2.0));
        assert!(close(ground_speed(&run(standing(), both, 60)), 2.0));
        // Sprint -> crouch on the ground: one tick later the crouch cap holds (instant clamp, see `step`).
        assert!(close(ground_speed(&run(sprinting, crouch, 1)), 2.0));
    }

    // AC-2
    #[test]
    fn diagonal_and_oversized_wish_is_not_faster() {
        let diag = run(standing(), walk(1.0, 1.0), 60);
        let component = 4.5 / 2.0f32.sqrt();
        assert!(close(diag.velocity.x, component) && close(diag.velocity.z, component));
        // (3, 4) has length 5 -> direction (0.6, 0.8) at walk speed.
        let big = run(standing(), walk(3.0, 4.0), 60);
        assert!(close(big.velocity.x, 2.7) && close(big.velocity.z, 3.6));
        // Half stick is half speed.
        assert!(close(
            ground_speed(&run(standing(), walk(0.5, 0.0), 60)),
            2.25
        ));
        // Mid-turn, an oversized wish steers exactly like its unit direction: walking +x at 4.5 and pushing
        // +z, velocity moves 1 m/s toward the target (0, 4.5), i.e. along (-1, 1)/sqrt(2).
        let moving = MoveState {
            velocity: Vec3::new(4.5, 0.0, 0.0),
            ..standing()
        };
        for wish in [[0.0, 1.0], [0.0, 3.0]] {
            let s = step(&moving, &walk(wish[0], wish[1]), &spec(), DT);
            let k = 1.0 / 2.0f32.sqrt();
            assert!(
                close(s.velocity.x, 4.5 - k) && close(s.velocity.z, k),
                "{wish:?}: {s:?}"
            );
        }
    }

    // AC-3: decel 20 m/s² removes 2/3 m/s per tick: 4.5 -> 0.5 after 6 ticks, rest on tick 7.
    #[test]
    fn released_input_decelerates_to_rest() {
        let mut s = MoveState {
            velocity: Vec3::new(4.5, 0.0, 0.0),
            ..standing()
        };
        for n in 1..=6 {
            s = step(&s, &MoveInput::default(), &spec(), DT);
            assert!(
                close(s.velocity.x, 4.5 - n as f32 * 20.0 / 30.0),
                "tick {n}"
            );
            assert_eq!(s.velocity.z, 0.0);
        }
        s = step(&s, &MoveInput::default(), &spec(), DT);
        assert_eq!(s.velocity, Vec3::ZERO);
    }

    // AC-4: y(t) = 5t - 9.81 t²/2. Apex 25/19.62 = 1.2742 m at t = 0.5097 s; airtime 10/9.81 = 1.0194 s,
    // i.e. still airborne after tick 30 (y = 0.095) and landed on tick 31.
    #[test]
    fn jump_follows_ballistic_arc_and_lands() {
        let jump = MoveInput {
            jump: true,
            ..MoveInput::default()
        };
        let mut s = step(&standing(), &jump, &spec(), DT);
        assert!(!s.grounded);
        let mut apex: f32 = s.position.y;
        for tick in 2..=30 {
            s = step(&s, &MoveInput::default(), &spec(), DT);
            let t = tick as f32 * DT;
            let y = 5.0 * t - 0.5 * 9.81 * t * t;
            assert!(
                (s.position.y - y).abs() < 1e-3,
                "tick {tick}: {} vs {y}",
                s.position.y
            );
            assert!(
                (s.velocity.y - (5.0 - 9.81 * t)).abs() < 1e-3,
                "tick {tick}"
            );
            assert!(!s.grounded, "tick {tick}");
            apex = apex.max(s.position.y);
        }
        assert!(apex <= 25.0 / 19.62 + 1e-4 && apex > 1.27, "apex {apex}");
        s = step(&s, &MoveInput::default(), &spec(), DT);
        assert!(s.grounded && s.position.y == 0.0 && s.velocity.y == 0.0);
    }

    // AC-4
    #[test]
    fn no_double_jump_and_air_keeps_horizontal_velocity() {
        let moving = MoveState {
            velocity: Vec3::new(4.5, 0.0, 0.0),
            ..standing()
        };
        let takeoff = MoveInput {
            jump: true,
            ..walk(1.0, 0.0)
        };
        let mut s = step(&moving, &takeoff, &spec(), DT);
        // Mid-air: jump held, stick pulled backwards. Neither re-jumps nor steers.
        let air = MoveInput {
            jump: true,
            ..walk(-1.0, 0.0)
        };
        for tick in 2..=10 {
            s = step(&s, &air, &spec(), DT);
            assert!(close(s.velocity.x, 4.5), "tick {tick}");
        }
        assert!(
            (s.velocity.y - (5.0 - 9.81 * 10.0 / 30.0)).abs() < 1e-3,
            "re-jumped"
        );
    }

    // AC-5
    #[test]
    fn corrupt_input_is_neutralised() {
        let moving = MoveState {
            velocity: Vec3::new(4.5, 0.0, 0.0),
            ..standing()
        };
        let released = step(&moving, &MoveInput::default(), &spec(), DT);
        for wish in [
            [f32::NAN, 1.0],
            [f32::INFINITY, 0.0],
            [0.0, f32::NEG_INFINITY],
        ] {
            assert_eq!(
                step(&moving, &walk(wish[0], wish[1]), &spec(), DT),
                released,
                "{wish:?} must count as no input"
            );
        }
        for dt in [f32::NAN, f32::INFINITY, 0.0, -DT] {
            assert_eq!(
                step(&moving, &walk(1.0, 0.0), &spec(), dt),
                moving,
                "dt {dt}"
            );
        }
    }

    // AC-6: at 30 Hz the sprint cap allows 6.5/30 = 0.2167 m per tick and a jump rises at most 5/30 = 0.1667 m.
    #[test]
    fn validate_accepts_legal_and_rejects_cheats() {
        use MoveRejection::*;
        let s = spec();
        let prev = standing();
        let check = |next: MoveState| validate_move(&prev, &next, DT, &s, TOL);
        let at = |x: f32, y: f32| MoveState {
            position: Vec3::new(x, y, 0.0),
            ..standing()
        };

        assert_eq!(check(step(&prev, &walk(1.0, 0.0), &s, DT)), Ok(()));
        assert_eq!(
            check(at(6.5 / 30.0, 0.0)),
            Ok(()),
            "exactly sprint speed is legal"
        );
        assert_eq!(check(at(10.0, 0.0)), Err(TooFast), "teleport");
        assert_eq!(check(at(1.5 * 6.5 / 30.0, 0.0)), Err(TooFast), "speed hack");
        let forged_speed = MoveState {
            velocity: Vec3::new(20.0, 0.0, 0.0),
            ..prev
        };
        assert_eq!(check(forged_speed), Err(TooFast));

        let air = |y: f32, vy: f32| MoveState {
            position: Vec3::new(0.0, y, 0.0),
            velocity: Vec3::new(0.0, vy, 0.0),
            grounded: false,
        };
        assert_eq!(check(air(1.0, 0.0)), Err(TooHigh), "fly hack");
        assert_eq!(check(air(0.1, 10.0)), Err(TooHigh), "forged launch speed");

        let high = air(10.0, 0.0);
        let drop = |next: MoveState| validate_move(&high, &next, DT, &s, TOL);
        assert_eq!(drop(air(5.0, 0.0)), Err(TooLow), "dropped 5 m in one tick");
        assert_eq!(drop(air(10.0, -100.0)), Err(TooLow), "forged fall speed");
        assert_eq!(drop(step(&high, &MoveInput::default(), &s, DT)), Ok(()));

        let falling = air(0.01, -3.0);
        assert_eq!(
            validate_move(&falling, &air(-0.05, -3.3), DT, &s, TOL),
            Err(BelowFloor)
        );
        let hover = air(0.1, 0.0);
        let claims_ground = MoveState {
            grounded: true,
            ..hover
        };
        assert_eq!(
            validate_move(&hover, &claims_ground, DT, &s, TOL),
            Err(GroundedInAir)
        );

        assert_eq!(check(at(f32::NAN, 0.0)), Err(NonFinite));
        assert_eq!(validate_move(&prev, &prev, 0.0, &s, TOL), Err(BadParams));
        assert_eq!(
            validate_move(&prev, &prev, DT, &s, f32::NAN),
            Err(BadParams)
        );
        assert_eq!(validate_move(&prev, &prev, DT, &s, -1.0), Err(BadParams));
    }

    fn valid_spec() -> impl Strategy<Value = MovementSpec> {
        (
            1.0f32..10.0,
            0.0f32..5.0,
            0.1f32..=1.0,
            (1.0f32..100.0, 1.0f32..100.0),
            1.0f32..30.0,
            0.5f32..15.0,
        )
            .prop_map(
                |(walk, extra, crouch_frac, (accel, decel), gravity, jump)| MovementSpec {
                    walk_speed: walk,
                    sprint_speed: walk + extra,
                    crouch_speed: walk * crouch_frac,
                    ground_accel: accel,
                    ground_decel: decel,
                    gravity,
                    jump_speed: jump,
                },
            )
    }

    /// Consistent states: grounded implies on the floor. Velocities may be anything (step clamps them).
    fn any_state() -> impl Strategy<Value = MoveState> {
        (
            (-1000.0f32..1000.0, 0.0f32..50.0, -1000.0f32..1000.0),
            (-50.0f32..50.0, -50.0f32..50.0, -50.0f32..50.0),
            any::<bool>(),
        )
            .prop_map(|((x, y, z), (vx, vy, vz), grounded)| MoveState {
                position: Vec3::new(x, if grounded { 0.0 } else { y }, z),
                velocity: Vec3::new(vx, vy, vz),
                grounded,
            })
    }

    fn any_input() -> impl Strategy<Value = MoveInput> {
        (-2.0f32..2.0, -2.0f32..2.0, any::<[bool; 3]>()).prop_map(
            |(x, z, [sprint, crouch, jump])| MoveInput {
                wish: [x, z],
                sprint,
                crouch,
                jump,
            },
        )
    }

    fn inputs() -> impl Strategy<Value = Vec<MoveInput>> {
        proptest::collection::vec(any_input(), 1..120)
    }

    proptest! {
        // AC-2
        #[test]
        fn max_speed_never_exceeded_per_stance(spec in valid_spec(), start in any_state(), inputs in inputs(), dt in 0.001f32..0.1) {
            let mut s = start;
            for input in inputs {
                let next = step(&s, &input, &spec, dt);
                let speed = ground_speed(&next);
                // Stance caps, computed independently of `max_ground_speed`.
                let stance_cap = if input.crouch { spec.crouch_speed } else if input.sprint { spec.sprint_speed } else { spec.walk_speed };
                prop_assert!(speed <= spec.sprint_speed * (1.0 + 1e-5), "{speed} > sprint {}", spec.sprint_speed);
                if s.grounded {
                    prop_assert!(speed <= stance_cap * (1.0 + 1e-5), "{speed} > stance cap {stance_cap} for {input:?}");
                }
                prop_assert!(next.position.y >= 0.0, "sank below the floor: {next:?}");
                s = next;
            }
        }

        // AC-5
        #[test]
        fn step_is_deterministic(spec in valid_spec(), start in any_state(), inputs in inputs()) {
            // Debug formatting of f32 round-trips exactly (and keeps -0.0), so equal strings mean equal bits.
            let trace = |mut s: MoveState| -> Vec<String> {
                inputs.iter().map(|i| { s = step(&s, i, &spec, DT); format!("{s:?}") }).collect()
            };
            prop_assert_eq!(trace(start), trace(start));
        }

        // AC-6
        #[test]
        fn step_output_passes_validation(spec in valid_spec(), start in any_state(), inputs in inputs(), dt in 0.001f32..0.1) {
            let mut s = start;
            for input in inputs {
                let next = step(&s, &input, &spec, dt);
                prop_assert_eq!(validate_move(&s, &next, dt, &spec, TOL), Ok(()), "{:?} -> {:?} via {:?}", s, next, input);
                s = next;
            }
        }

        // AC-6
        #[test]
        fn teleport_is_rejected(spec in valid_spec(), prev in any_state(), input in any_input(), angle in 0.0f32..std::f32::consts::TAU, extra in 0.01f32..1000.0) {
            let next = step(&prev, &input, &spec, DT);
            let reach = spec.sprint_speed * DT + TOL;
            let mut sideways = next;
            sideways.position = prev.position + Vec3::new(angle.cos(), 0.0, angle.sin()) * (reach + extra);
            sideways.position.y = next.position.y;
            prop_assert_eq!(validate_move(&prev, &sideways, DT, &spec, TOL), Err(MoveRejection::TooFast));
            let mut upward = next;
            upward.position.y = prev.position.y + spec.jump_speed * DT + TOL + extra;
            prop_assert_eq!(validate_move(&prev, &upward, DT, &spec, TOL), Err(MoveRejection::TooHigh));
        }

        // AC-5 / AC-6
        #[test]
        fn non_finite_input_never_panics(
            prev in any_state(),
            x in proptest::num::f32::ANY,
            z in proptest::num::f32::ANY,
            flags in any::<[bool; 3]>(),
            dt in proptest::num::f32::ANY,
            junk in proptest::num::f32::ANY,
        ) {
            let s = spec();
            let input = MoveInput { wish: [x, z], sprint: flags[0], crouch: flags[1], jump: flags[2] };
            let next = step(&prev, &input, &s, dt);
            if dt.is_finite() && dt > 0.0 && dt <= 1.0 {
                prop_assert!(next.position.is_finite() && next.velocity.is_finite(), "{next:?}");
                prop_assert_eq!(validate_move(&prev, &next, dt, &s, TOL), Ok(()));
            } else if !(dt.is_finite() && dt > 0.0) {
                prop_assert_eq!(next, prev);
            }
            let mut forged = next;
            forged.position.x = junk;
            forged.velocity.y = junk;
            let verdict = validate_move(&prev, &forged, dt, &s, TOL);
            if !junk.is_finite() {
                prop_assert!(verdict.is_err());
            }
        }
    }
}

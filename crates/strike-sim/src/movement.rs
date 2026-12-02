//! Movement rules: kinematic ground movement and jumping, simulated by the server from player inputs.
//!
//! Authority (ARCHITECTURE.md §4, NETWORKING.md §4): clients send [`MoveInput`]s; the server runs [`step`]
//! itself and never accepts a client-claimed position or velocity. Hostile input is sanitised inside `step`.
//! Collision is the engine's job (strike-game / avian): the caller reports the ground height under the
//! player each tick and these rules decide speeds, accelerations, jumping and landing on that height.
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

/// Server-owned kinematic state of one player. `grounded` means standing on the ground the engine reported.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MoveState {
    pub position: Vec3,
    pub velocity: Vec3,
    pub grounded: bool,
}

/// Advances `state` by one fixed step of `dt` seconds. `spec` must have passed [`MovementSpec::validate`].
///
/// `ground` is the height of walkable ground directly under the player, as resolved by the engine (which
/// handles walls, slopes and steps), or `None` over a void. The player stands only if it was grounded and
/// its feet are at or below that height; it lands when it falls to it. A non-finite height counts as `None`.
///
/// Pure function: same arguments, same bits. `dt` is the server's fixed tick (not client data); a non-finite
/// or non-positive `dt` returns the state unchanged.
///
/// Horizontal: on the ground, velocity moves toward `wish * stance cap` by at most `ground_accel * dt`
/// (`ground_decel * dt` with no input), then is clamped down to the stance cap. Position uses the new
/// velocity (semi-implicit Euler). Vertical: exact constant-gravity kinematics within the tick.
///
/// ponytail: changing stance on the ground clamps speed to the new cap instantly, there is no air control
/// (airborne horizontal velocity is only clamped to `sprint_speed`), and no step-down snapping (ground below
/// the feet means falling). Smoothing/slide/air control is crouch polish, out of scope for M1-2.
pub fn step(
    state: &MoveState,
    input: &MoveInput,
    ground: Option<f32>,
    spec: &MovementSpec,
    dt: f32,
) -> MoveState {
    if !(dt.is_finite() && dt > 0.0) {
        return *state;
    }
    let ground = ground.filter(|g| g.is_finite());
    // Walking off a ledge (no ground, or ground below the feet) ends contact.
    let standing_on = ground.filter(|&g| state.grounded && state.position.y <= g);

    let mut horizontal = Vec3::new(state.velocity.x, 0.0, state.velocity.z);
    let cap = if standing_on.is_some() {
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

    let (y, vy, grounded) = match standing_on {
        Some(g) if !input.jump => (g, 0.0, true),
        _ => {
            // Jump impulse only with ground contact; otherwise nothing launches a player upward faster
            // than a jump.
            let (y0, vy0) = match standing_on {
                Some(g) => (g, spec.jump_speed),
                None => (state.position.y, state.velocity.y.min(spec.jump_speed)),
            };
            let y = y0 + vy0 * dt - 0.5 * spec.gravity * dt * dt;
            match ground {
                Some(g) if y <= g => (g, 0.0, true),
                _ => (y, vy0 - spec.gravity * dt, false),
            }
        }
    };
    position.y = y;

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

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const DT: f32 = 1.0 / 30.0;
    /// Open flat ground at y = 0, as the engine would report it.
    const FLOOR: Option<f32> = Some(0.0);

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
            s = step(&s, &input, FLOOR, &spec(), DT);
        }
        s
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() <= 1e-4
    }

    fn jump() -> MoveInput {
        MoveInput {
            jump: true,
            ..MoveInput::default()
        }
    }

    /// Final state of `golden_trace_is_bit_exact` as `f32::to_bits` of position xyz then velocity xyz.
    const GOLDEN: [u32; 6] = [
        1086613142, 3213408969, 1086429019, 3221225472, 3230826236, 0,
    ];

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
            s = step(&s, &walk(1.0, 0.0), FLOOR, &spec(), DT);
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
            let s = step(&moving, &walk(wish[0], wish[1]), FLOOR, &spec(), DT);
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
            s = step(&s, &MoveInput::default(), FLOOR, &spec(), DT);
            assert!(
                close(s.velocity.x, 4.5 - n as f32 * 20.0 / 30.0),
                "tick {n}"
            );
            assert_eq!(s.velocity.z, 0.0);
        }
        s = step(&s, &MoveInput::default(), FLOOR, &spec(), DT);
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
        let mut s = step(&standing(), &jump, FLOOR, &spec(), DT);
        assert!(!s.grounded);
        let mut apex: f32 = s.position.y;
        for tick in 2..=30 {
            s = step(&s, &MoveInput::default(), FLOOR, &spec(), DT);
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
        s = step(&s, &MoveInput::default(), FLOOR, &spec(), DT);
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
        let mut s = step(&moving, &takeoff, FLOOR, &spec(), DT);
        // Mid-air: jump held, stick pulled backwards. Neither re-jumps nor steers.
        let air = MoveInput {
            jump: true,
            ..walk(-1.0, 0.0)
        };
        for tick in 2..=10 {
            s = step(&s, &air, FLOOR, &spec(), DT);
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
        let released = step(&moving, &MoveInput::default(), FLOOR, &spec(), DT);
        for wish in [
            [f32::NAN, 1.0],
            [f32::INFINITY, 0.0],
            [0.0, f32::NEG_INFINITY],
        ] {
            assert_eq!(
                step(&moving, &walk(wish[0], wish[1]), FLOOR, &spec(), DT),
                released,
                "{wish:?} must count as no input"
            );
        }
        for dt in [f32::NAN, f32::INFINITY, 0.0, -DT] {
            assert_eq!(
                step(&moving, &walk(1.0, 0.0), FLOOR, &spec(), dt),
                moving,
                "dt {dt}"
            );
        }
        // A corrupt ground height from the engine counts as no ground: fall, never snap or jump.
        let falling = step(&moving, &jump(), None, &spec(), DT);
        for g in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(step(&moving, &jump(), Some(g), &spec(), DT), falling, "{g}");
        }
        assert!(!falling.grounded && falling.velocity.y < 0.0);
    }

    // AC-4: ground comes from the engine. On a platform at y = 2 the player stands at 2, and a jump from it
    // follows y = 2 + 5t - 9.81 t²/2 (y = 3.27375 at t = 0.5 s) and lands back on 2 on tick 31.
    #[test]
    fn stands_and_jumps_on_platform() {
        let platform = Some(2.0);
        let mut s = MoveState {
            position: Vec3::new(0.0, 2.0, 0.0),
            ..standing()
        };
        for _ in 0..30 {
            s = step(&s, &MoveInput::default(), platform, &spec(), DT);
        }
        assert!(
            s.grounded && s.position.y == 2.0 && s.velocity.y == 0.0,
            "{s:?}"
        );
        s = step(&s, &jump(), platform, &spec(), DT);
        for tick in 2..=30 {
            s = step(&s, &MoveInput::default(), platform, &spec(), DT);
            assert!(!s.grounded, "tick {tick}");
            if tick == 15 {
                assert!((s.position.y - 3.27375).abs() < 1e-3, "{}", s.position.y);
            }
        }
        s = step(&s, &MoveInput::default(), platform, &spec(), DT);
        assert!(
            s.grounded && s.position.y == 2.0 && s.velocity.y == 0.0,
            "{s:?}"
        );

        // Dropped from y = 5 at rest onto it: 3 m takes sqrt(6 / 9.81) = 0.782 s = 23.5 ticks.
        let mut s = MoveState {
            position: Vec3::new(0.0, 5.0, 0.0),
            ..MoveState::default()
        };
        for _ in 0..23 {
            s = step(&s, &MoveInput::default(), platform, &spec(), DT);
        }
        assert!(!s.grounded && s.position.y > 2.0, "{s:?}");
        s = step(&s, &MoveInput::default(), platform, &spec(), DT);
        assert!(s.grounded && s.position.y == 2.0, "{s:?}");
    }

    // AC-4: walking off a ledge (no ground reported) starts a fall that keeps horizontal speed and cannot
    // jump; 10 ticks later y = -9.81/2 (1/3)² = -0.545. Ground 3 m down is reached after
    // sqrt(6 / 9.81) = 0.782 s, i.e. on tick 24. Ground below the feet (no step-down snapping) also falls.
    #[test]
    fn walking_off_ledge_falls_to_lower_ground() {
        let moving = MoveState {
            velocity: Vec3::new(4.5, 0.0, 0.0),
            ..standing()
        };
        let forward_jump = MoveInput {
            jump: true,
            ..walk(1.0, 0.0)
        };
        let mut s = moving;
        for tick in 1..=10 {
            s = step(&s, &forward_jump, None, &spec(), DT);
            assert!(
                !s.grounded && s.velocity.y < 0.0,
                "tick {tick}: jumped without ground"
            );
            assert!(close(s.velocity.x, 4.5), "tick {tick}");
        }
        assert!((s.position.y + 0.545).abs() < 1e-3, "{}", s.position.y);
        let lower = Some(-3.0);
        for _ in 11..=23 {
            s = step(&s, &MoveInput::default(), lower, &spec(), DT);
        }
        assert!(!s.grounded && s.position.y > -3.0, "{s:?}");
        s = step(&s, &MoveInput::default(), lower, &spec(), DT);
        assert!(s.grounded && s.position.y == -3.0, "{s:?}");

        let stepped_down = step(&moving, &jump(), Some(-1.0), &spec(), DT);
        assert!(
            !stepped_down.grounded && stepped_down.velocity.y < 0.0,
            "{stepped_down:?}"
        );
    }

    // AC-5: golden trace. The bits are pinned, not derived: the test fails if the rules change (bump
    // SIM_VERSION and re-pin deliberately) or if a target computes different floats, which CI catches when
    // it runs this on other targets (e.g. aarch64 vs x86_64).
    #[test]
    fn golden_trace_is_bit_exact() {
        let sprint = MoveInput {
            sprint: true,
            ..walk(0.6, 0.8)
        };
        let crouch = MoveInput {
            crouch: true,
            ..walk(-1.0, 0.0)
        };
        let mut script: Vec<(MoveInput, Option<f32>)> = Vec::new();
        script.extend([(walk(1.0, 0.0), FLOOR); 20]);
        script.extend([(sprint, FLOOR); 10]);
        script.push((jump(), FLOOR));
        script.extend([(sprint, FLOOR); 35]); // ~30.6 ticks of air, then sprinting again
        script.extend([(crouch, FLOOR); 10]);
        script.extend([(walk(0.0, -1.0), None); 10]);
        // Still falling toward ground at -1.5, so the final state has non-trivial bits everywhere.
        script.extend([(walk(0.3, -0.4), Some(-1.5)); 4]);
        let mut s = standing();
        for (input, ground) in &script {
            s = step(&s, input, *ground, &spec(), DT);
        }
        let (p, v) = (s.position, s.velocity);
        // Physics cross-check: 14 ticks of free fall since the ledge, no air control.
        let t = 14.0 * DT;
        assert!(
            (p.y + 0.5 * 9.81 * t * t).abs() < 1e-3 && (v.y + 9.81 * t).abs() < 1e-3,
            "{s:?}"
        );
        let bits = [p.x, p.y, p.z, v.x, v.y, v.z].map(f32::to_bits);
        assert_eq!((bits, s.grounded), (GOLDEN, false), "{s:?}");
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

    /// States standing on, or above, a ground at `g`. Velocities may be anything (step clamps them).
    fn any_state() -> impl Strategy<Value = (MoveState, f32)> {
        (
            (-1000.0f32..1000.0, 0.0f32..50.0, -1000.0f32..1000.0),
            (-50.0f32..50.0, -50.0f32..50.0, -50.0f32..50.0),
            any::<bool>(),
            -10.0f32..10.0,
        )
            .prop_map(|((x, h, z), (vx, vy, vz), grounded, g)| {
                let state = MoveState {
                    position: Vec3::new(x, if grounded { g } else { g + h }, z),
                    velocity: Vec3::new(vx, vy, vz),
                    grounded,
                };
                (state, g)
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

    /// Inputs with the ground the engine reports each tick: usually the same floor, sometimes a void or a
    /// different height (ledges, platforms).
    fn script() -> impl Strategy<Value = Vec<(MoveInput, Option<f32>)>> {
        let ground = prop_oneof![
            4 => Just(Some(0.0)),
            1 => Just(None),
            1 => (-10.0f32..10.0).prop_map(Some),
        ];
        proptest::collection::vec((any_input(), ground), 1..120)
    }

    proptest! {
        // AC-2 / AC-6: no input sequence beats the caps.
        #[test]
        fn max_speed_never_exceeded_per_stance(spec in valid_spec(), (start, g) in any_state(), script in script(), dt in 0.001f32..0.1) {
            let mut s = start;
            let mut ground = Some(g);
            for (input, next_ground) in script {
                // Stance contact and caps, computed independently of `step` / `max_ground_speed`.
                let standing = s.grounded && ground.is_some_and(|g| s.position.y <= g);
                let stance_cap = if input.crouch { spec.crouch_speed } else if input.sprint { spec.sprint_speed } else { spec.walk_speed };
                let next = step(&s, &input, ground, &spec, dt);
                let speed = ground_speed(&next);
                prop_assert!(speed <= spec.sprint_speed * (1.0 + 1e-5), "{speed} > sprint {}", spec.sprint_speed);
                if standing {
                    prop_assert!(speed <= stance_cap * (1.0 + 1e-5), "{speed} > stance cap {stance_cap} for {input:?}");
                }
                s = next;
                ground = next_ground;
            }
        }

        // AC-4 / AC-6: whatever the inputs, a player never ends below the reported ground and never gains
        // upward speed without ground contact.
        #[test]
        fn never_below_ground_and_no_jump_without_contact(spec in valid_spec(), (start, g) in any_state(), script in script(), dt in 0.001f32..0.1) {
            let mut s = start;
            let mut ground = Some(g);
            for (input, next_ground) in script {
                let standing = s.grounded && ground.is_some_and(|g| s.position.y <= g);
                let next = step(&s, &input, ground, &spec, dt);
                if let Some(g) = ground {
                    prop_assert!(next.position.y >= g, "below ground {g}: {next:?}");
                }
                if !standing {
                    prop_assert!(next.velocity.y <= s.velocity.y.max(0.0), "air jump: {s:?} -> {next:?}");
                }
                prop_assert!(next.velocity.y <= spec.jump_speed);
                prop_assert!(!next.grounded || ground == Some(next.position.y), "grounded off the ground: {next:?}");
                s = next;
                ground = next_ground;
            }
        }

        // AC-5 / AC-6
        #[test]
        fn non_finite_input_never_panics(
            (prev, _) in any_state(),
            x in proptest::num::f32::ANY,
            z in proptest::num::f32::ANY,
            flags in any::<[bool; 3]>(),
            ground in proptest::option::of(proptest::num::f32::ANY),
            dt in proptest::num::f32::ANY,
        ) {
            let s = spec();
            let input = MoveInput { wish: [x, z], sprint: flags[0], crouch: flags[1], jump: flags[2] };
            let next = step(&prev, &input, ground, &s, dt);
            if !(dt.is_finite() && dt > 0.0) {
                prop_assert_eq!(next, prev);
            } else if dt <= 1.0 && ground.is_none_or(|g| g.abs() < 1e6) {
                prop_assert!(next.position.is_finite() && next.velocity.is_finite(), "{next:?}");
                prop_assert!(ground_speed(&next) <= s.sprint_speed * (1.0 + 1e-5));
            }
        }
    }
}

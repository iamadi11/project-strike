//! Gyro aiming: the [`GyroSource`] platform interface, a [`MockGyro`] for desktop/tests, and the
//! [`GyroAimFilter`] that turns angular velocity into an aim delta (contract: docs/contracts/gyro-aim-pipeline.yaml).
//!
//! Client-side input only: the resulting aim delta becomes part of the player's input; the server decides hits.

use std::collections::VecDeque;

/// One gyroscope reading: angular velocity in rad/s in the device's natural (portrait) frame —
/// +x to the right edge, +y to the top edge, +z out of the screen; positive = counter-clockwise about the
/// axis (right-hand rule), as reported by both Android and iOS.
///
/// `t_s`: seconds on ONE monotonic clock for the life of the stream (arbitrary epoch). Android:
/// `SensorEvent.timestamp` (ns since boot) / 1e9; iOS: `CMLogItem.timestamp`. A jump of more than
/// [`STREAM_BREAK_S`] either way is treated as a new stream, never integrated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GyroSample {
    pub t_s: f64,
    pub rate: [f32; 3],
}

/// Platform gyro bridge (Android NDK sensors / iOS CoreMotion in part 2; [`MockGyro`] on desktop).
/// `Send` so it can live in an engine resource; sensors may deliver samples on another thread.
/// ponytail: no enable/disable yet — part 2 adds it with the real sensors (battery: stop the sensor in Off).
pub trait GyroSource: Send {
    /// Whether the device has a usable gyroscope.
    fn is_available(&self) -> bool;
    /// Appends all samples received since the previous call, oldest first (AC-1).
    fn drain(&mut self, out: &mut Vec<GyroSample>);
}

/// Scripted gyro for desktop builds and tests.
#[derive(Debug, Default)]
pub struct MockGyro {
    queue: VecDeque<GyroSample>,
    unavailable: bool,
}

impl MockGyro {
    pub fn new() -> Self {
        Self::default()
    }
    /// A source that reports no gyroscope (e.g. desktop without a mock script).
    pub fn unavailable() -> Self {
        Self {
            queue: VecDeque::new(),
            unavailable: true,
        }
    }
    pub fn push(&mut self, sample: GyroSample) {
        self.queue.push_back(sample);
    }
}

impl GyroSource for MockGyro {
    fn is_available(&self) -> bool {
        !self.unavailable
    }
    fn drain(&mut self, out: &mut Vec<GyroSample>) {
        out.extend(self.queue.drain(..));
    }
}

/// When gyro moves the camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GyroMode {
    Off,
    /// Only while aiming down sights.
    ScopeOnly,
    Always,
}

/// Landscape orientation the game is currently displayed in (the game is landscape-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    /// Top edge of the device to the player's left. Android `Surface.ROTATION_90`;
    /// iOS `UIDeviceOrientation.landscapeLeft` (= `UIInterfaceOrientation.landscapeRight`!).
    LandscapeLeft,
    /// Top edge of the device to the player's right. Android `Surface.ROTATION_270`;
    /// iOS `UIDeviceOrientation.landscapeRight` (= `UIInterfaceOrientation.landscapeLeft`!).
    LandscapeRight,
}

impl Orientation {
    /// Device-frame rates -> (yaw, pitch) rates in the player's view (yaw + = turn left, pitch + = look up).
    /// Landscape-left: device +x points up and +y left; the camera looks along -z. Rotating about +x swings
    /// -z toward +y (left): yaw = +x. Rotating about +y swings -z toward -x (down): pitch = -y.
    /// Landscape-right is landscape-left rotated 180° about z (x and y flip).
    /// Derived from the documented axes; to be confirmed on hardware with the part-2 bridges.
    fn view_rates(self, rate: [f32; 3]) -> [f32; 2] {
        match self {
            Orientation::LandscapeLeft => [rate[0], -rate[1]],
            Orientation::LandscapeRight => [-rate[0], rate[1]],
        }
    }
}

/// Player gyro settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GyroAimSettings {
    pub mode: GyroMode,
    /// Multiplier from device rotation to camera rotation, in (0, 10].
    pub sensitivity: f32,
    pub invert_y: bool,
    /// Rotation speed ignored as hand tremor/drift, rad/s, in [0, 1].
    pub deadzone_rad_s: f32,
    /// Low-pass time constant in seconds, in [0, 0.2]; 0 = no smoothing.
    pub smoothing_tau_s: f32,
}

impl Default for GyroAimSettings {
    fn default() -> Self {
        Self {
            mode: GyroMode::ScopeOnly,
            sensitivity: 1.0,
            invert_y: false,
            deadzone_rad_s: 0.02,
            smoothing_tau_s: 0.02,
        }
    }
}

/// Which setting was out of range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsError {
    Sensitivity,
    Deadzone,
    Smoothing,
}

impl GyroAimSettings {
    pub fn validate(&self) -> Result<(), SettingsError> {
        if !(self.sensitivity > 0.0 && self.sensitivity <= 10.0) {
            return Err(SettingsError::Sensitivity);
        }
        if !(0.0..=1.0).contains(&self.deadzone_rad_s) {
            return Err(SettingsError::Deadzone);
        }
        if !(0.0..=0.2).contains(&self.smoothing_tau_s) {
            return Err(SettingsError::Smoothing);
        }
        Ok(())
    }
}

/// Camera rotation to apply this frame, radians (yaw + = left, pitch + = up).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AimDelta {
    pub yaw_rad: f32,
    pub pitch_rad: f32,
}

/// A timestamp jump larger than this (forward: pause/stall; backward: clock rebase) starts a new stream:
/// the sample resets the clock and nothing is integrated across the jump. Smaller backward steps and
/// duplicate timestamps are dropped as reordering.
pub const STREAM_BREAK_S: f64 = 0.1;

/// Readings above this (per axis) are physically implausible for a handheld gyro (~2000 °/s full scale)
/// and are dropped, so a corrupt value can't poison the filter state.
pub const MAX_RATE_RAD_S: f32 = 40.0;

/// Converts gyro samples into an aim delta: orientation remap -> soft deadzone -> low-pass -> integrate ->
/// sensitivity / invert-Y. Holds no allocation; call [`process`](Self::process) once per frame.
#[derive(Debug, Clone)]
pub struct GyroAimFilter {
    settings: GyroAimSettings,
    orientation: Orientation,
    last_t: Option<f64>,
    smoothed: [f32; 2],
}

impl GyroAimFilter {
    pub fn new(settings: GyroAimSettings, orientation: Orientation) -> Result<Self, SettingsError> {
        settings.validate()?;
        Ok(Self {
            settings,
            orientation,
            last_t: None,
            smoothed: [0.0; 2],
        })
    }

    /// Apply new settings (from the settings UI) without losing the stream clock.
    pub fn set_settings(&mut self, settings: GyroAimSettings) -> Result<(), SettingsError> {
        settings.validate()?;
        self.settings = settings;
        self.smoothed = [0.0; 2];
        Ok(())
    }

    pub fn set_orientation(&mut self, orientation: Orientation) {
        self.orientation = orientation;
        self.smoothed = [0.0; 2];
    }

    /// Forget timing and smoothing state (e.g. after the app resumes).
    pub fn reset(&mut self) {
        self.last_t = None;
        self.smoothed = [0.0; 2];
    }

    /// Aim delta for this frame's samples. `aiming` = aiming down sights (for [`GyroMode::ScopeOnly`]).
    pub fn process(&mut self, samples: &[GyroSample], aiming: bool) -> AimDelta {
        let active = match self.settings.mode {
            GyroMode::Off => false,
            GyroMode::ScopeOnly => aiming,
            GyroMode::Always => true,
        };
        let mut yaw = 0.0f64;
        let mut pitch = 0.0f64;
        for s in samples {
            let valid = s.t_s.is_finite()
                && s.rate
                    .iter()
                    .all(|r| r.is_finite() && r.abs() <= MAX_RATE_RAD_S);
            if !valid {
                continue; // AC-7: corrupt or implausible reading
            }
            let dt = match self.last_t {
                None => 0.0,
                Some(t) => {
                    let dt = s.t_s - t;
                    if (-STREAM_BREAK_S..=0.0).contains(&dt) {
                        continue; // AC-7: reordered or duplicate sample
                    }
                    if dt.abs() > STREAM_BREAK_S {
                        // AC-7: stream break — restart the clock and smoothing; integrate nothing across it
                        self.smoothed = [0.0; 2];
                        0.0
                    } else {
                        dt
                    }
                }
            };
            self.last_t = Some(s.t_s);
            if !active {
                continue;
            }
            let target = self.deadzoned(self.orientation.view_rates(s.rate));
            let tau = f64::from(self.settings.smoothing_tau_s);
            let alpha = if tau <= 0.0 {
                1.0
            } else {
                1.0 - (-dt / tau).exp()
            } as f32;
            for i in 0..2 {
                self.smoothed[i] += alpha * (target[i] - self.smoothed[i]);
            }
            yaw += f64::from(self.smoothed[0]) * dt;
            pitch += f64::from(self.smoothed[1]) * dt;
        }
        if !active {
            self.smoothed = [0.0; 2]; // AC-2: gyro never moves the camera while gated off
            return AimDelta::default();
        }
        let s = f64::from(self.settings.sensitivity);
        let pitch_sign = if self.settings.invert_y { -1.0 } else { 1.0 };
        AimDelta {
            yaw_rad: (yaw * s) as f32,
            pitch_rad: (pitch * s * pitch_sign) as f32,
        }
    }

    /// Soft deadzone (AC-4): zero below the threshold, magnitude reduced by the threshold above it, so the
    /// output is continuous at the edge.
    fn deadzoned(&self, v: [f32; 2]) -> [f32; 2] {
        let m = v[0].hypot(v[1]);
        let dz = self.settings.deadzone_rad_s;
        if m <= dz {
            return [0.0; 2];
        }
        let k = (m - dz) / m;
        [v[0] * k, v[1] * k]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn settings(mode: GyroMode) -> GyroAimSettings {
        GyroAimSettings {
            mode,
            sensitivity: 1.0,
            invert_y: false,
            deadzone_rad_s: 0.0,
            smoothing_tau_s: 0.0,
        }
    }

    /// `n` samples at `hz` with a constant device-frame rate, starting at t = 0.
    fn steady(rate: [f32; 3], hz: f64, n: usize) -> Vec<GyroSample> {
        (0..n)
            .map(|i| GyroSample {
                t_s: i as f64 / hz,
                rate,
            })
            .collect()
    }

    #[test]
    fn mock_drains_in_order_and_reports_availability() {
        let mut g = MockGyro::new();
        g.push(GyroSample {
            t_s: 1.0,
            rate: [1.0, 0.0, 0.0],
        });
        g.push(GyroSample {
            t_s: 2.0,
            rate: [2.0, 0.0, 0.0],
        });
        let mut out = Vec::new();
        g.drain(&mut out);
        assert_eq!(
            out.iter().map(|s| s.t_s).collect::<Vec<_>>(),
            vec![1.0, 2.0]
        );
        g.drain(&mut out);
        assert_eq!(out.len(), 2, "second drain adds nothing");
        assert!(g.is_available());
        assert!(!MockGyro::unavailable().is_available());
    }

    #[test]
    fn always_mode_integrates_rate_over_time() {
        let mut f =
            GyroAimFilter::new(settings(GyroMode::Always), Orientation::LandscapeLeft).unwrap();
        // 1 rad/s yaw for 1 s at 100 Hz: the first sample only starts the clock -> 99 intervals of 10 ms.
        let d = f.process(&steady([1.0, 0.0, 0.0], 100.0, 100), false);
        assert!((d.yaw_rad - 0.99).abs() < 1e-4, "{d:?}");
        assert_eq!(d.pitch_rad, 0.0);
    }

    #[test]
    fn off_and_scope_only_gate_the_output() {
        // turn left + look up in landscape-left (device +x and -y)
        let samples = steady([1.0, -1.0, 0.0], 100.0, 10);
        let mut off =
            GyroAimFilter::new(settings(GyroMode::Off), Orientation::LandscapeLeft).unwrap();
        assert_eq!(off.process(&samples, true), AimDelta::default());
        let mut scope =
            GyroAimFilter::new(settings(GyroMode::ScopeOnly), Orientation::LandscapeLeft).unwrap();
        assert_eq!(scope.process(&samples, false), AimDelta::default());
        // continue the same stream (t = 0.10 .. 0.19) with ADS held
        let later: Vec<_> = samples
            .iter()
            .map(|s| GyroSample {
                t_s: s.t_s + 0.1,
                ..*s
            })
            .collect();
        let d = scope.process(&later, true);
        // The clock kept running while gated: the first ADS sample integrates its own 10 ms interval,
        // so 10 intervals x 10 ms x 1 rad/s = 0.1 rad. A clock reset on gating would give 0.09.
        assert!(
            (d.yaw_rad - 0.1).abs() < 1e-6 && (d.pitch_rad - 0.1).abs() < 1e-6,
            "{d:?}"
        );
    }

    #[test]
    fn deadzone_is_zero_below_and_continuous_above() {
        let s = GyroAimSettings {
            deadzone_rad_s: 0.5,
            ..settings(GyroMode::Always)
        };
        let run = |r: f32| {
            let mut f = GyroAimFilter::new(s, Orientation::LandscapeLeft).unwrap();
            f.process(&steady([r, 0.0, 0.0], 100.0, 11), false).yaw_rad
        };
        assert_eq!(run(0.4), 0.0);
        assert_eq!(run(0.5), 0.0);
        assert!(
            run(0.501) > 0.0 && run(0.501) < 1e-4,
            "no jump at the threshold"
        );
        assert!(
            (run(1.5) - 0.1).abs() < 1e-5,
            "magnitude reduced by the deadzone: (1.5-0.5) * 0.1 s"
        );
    }

    #[test]
    fn invert_y_flips_only_pitch() {
        let base = settings(GyroMode::Always);
        let samples = steady([0.3, 0.7, 0.0], 100.0, 20);
        let a = GyroAimFilter::new(base, Orientation::LandscapeLeft)
            .unwrap()
            .process(&samples, false);
        let b = GyroAimFilter::new(
            GyroAimSettings {
                invert_y: true,
                ..base
            },
            Orientation::LandscapeLeft,
        )
        .unwrap()
        .process(&samples, false);
        assert_eq!(a.yaw_rad, b.yaw_rad);
        assert_eq!(a.pitch_rad, -b.pitch_rad);
    }

    #[test]
    fn corrupt_and_out_of_order_samples_are_ignored() {
        let mut f =
            GyroAimFilter::new(settings(GyroMode::Always), Orientation::LandscapeLeft).unwrap();
        let samples = [
            GyroSample {
                t_s: 0.00,
                rate: [1.0, 0.0, 0.0],
            },
            GyroSample {
                t_s: 0.01,
                rate: [1.0, 0.0, 0.0],
            },
            GyroSample {
                t_s: 0.015,
                rate: [f32::NAN, 0.0, 0.0],
            },
            GyroSample {
                t_s: f64::INFINITY,
                rate: [1.0, 0.0, 0.0],
            },
            GyroSample {
                t_s: 0.005,
                rate: [100.0, 0.0, 0.0],
            }, // older than the last valid sample (0.01)
            GyroSample {
                t_s: 0.02,
                rate: [1.0, 0.0, 0.0],
            },
        ];
        let d = f.process(&samples, false);
        assert!((d.yaw_rad - 0.02).abs() < 1e-6, "{d:?}");
        assert!(d.yaw_rad.is_finite() && d.pitch_rad.is_finite());
    }

    fn sample(t_s: f64, rate: [f32; 3]) -> GyroSample {
        GyroSample { t_s, rate }
    }

    #[test]
    fn gaps_and_clock_jumps_start_a_new_stream() {
        let mut f =
            GyroAimFilter::new(settings(GyroMode::Always), Orientation::LandscapeLeft).unwrap();
        // forward gap (pause): nothing integrated across it, the stream continues afterwards
        let d = f.process(
            &[
                sample(0.0, [1.0, 0.0, 0.0]),
                sample(5.0, [1.0, 0.0, 0.0]),
                sample(5.01, [1.0, 0.0, 0.0]),
            ],
            false,
        );
        assert!((d.yaw_rad - 0.01).abs() < 1e-6, "{d:?}");
        // one bogus far-future timestamp must not disable gyro until real time catches up
        let d = f.process(
            &[
                sample(1e12, [1.0, 0.0, 0.0]),
                sample(5.02, [1.0, 0.0, 0.0]),
                sample(5.03, [1.0, 0.0, 0.0]),
            ],
            false,
        );
        assert!((d.yaw_rad - 0.01).abs() < 1e-6, "{d:?}");
        // backward clock rebase (bridge restart): resync, then integrate normally
        let d = f.process(
            &[sample(0.5, [1.0, 0.0, 0.0]), sample(0.51, [1.0, 0.0, 0.0])],
            false,
        );
        assert!((d.yaw_rad - 0.01).abs() < 1e-6, "{d:?}");
    }

    #[test]
    fn implausible_rates_are_dropped_and_never_poison_the_state() {
        let mut f =
            GyroAimFilter::new(settings(GyroMode::Always), Orientation::LandscapeLeft).unwrap();
        let d = f.process(
            &[
                sample(0.0, [1.0, 0.0, 0.0]),
                sample(0.01, [3e38, 3e38, 0.0]),
            ],
            false,
        );
        assert_eq!(d, AimDelta::default());
        let d = f.process(
            &[sample(0.02, [1.0, 0.0, 0.0]), sample(0.03, [1.0, 0.0, 0.0])],
            false,
        );
        // the dropped reading didn't advance the clock: 0.00 -> 0.02 -> 0.03 at 1 rad/s = 0.03 rad
        assert!((d.yaw_rad - 0.03).abs() < 1e-6, "{d:?}");
    }

    // AC-3 with expected values from physical rotations (not from the mapping under test). Device axes:
    // landscape-left: +x up, +y left; landscape-right: +x down, +y right; camera looks along -z.
    #[test]
    fn physical_rotations_map_to_the_right_view_direction() {
        let run = |o: Orientation, rate: [f32; 3]| {
            GyroAimFilter::new(settings(GyroMode::Always), o)
                .unwrap()
                .process(&steady(rate, 100.0, 11), false)
        };
        // turn left = counter-clockwise about world-up
        let d = run(Orientation::LandscapeLeft, [1.0, 0.0, 0.0]); // world-up = +x
        assert!(d.yaw_rad > 0.0 && d.pitch_rad == 0.0, "LL turn left: {d:?}");
        let d = run(Orientation::LandscapeRight, [-1.0, 0.0, 0.0]); // world-up = -x
        assert!(d.yaw_rad > 0.0 && d.pitch_rad == 0.0, "LR turn left: {d:?}");
        // look up = clockwise about the player's left axis (top of the screen tips away)
        let d = run(Orientation::LandscapeLeft, [0.0, -1.0, 0.0]); // left = +y
        assert!(d.pitch_rad > 0.0 && d.yaw_rad == 0.0, "LL look up: {d:?}");
        let d = run(Orientation::LandscapeRight, [0.0, 1.0, 0.0]); // left = -y
        assert!(d.pitch_rad > 0.0 && d.yaw_rad == 0.0, "LR look up: {d:?}");
        // roll about the screen normal does not aim
        assert_eq!(
            run(Orientation::LandscapeLeft, [0.0, 0.0, 1.0]),
            AimDelta::default()
        );
    }

    #[test]
    fn re_entering_ads_does_not_replay_old_smoothed_motion() {
        let s = GyroAimSettings {
            smoothing_tau_s: 0.2,
            ..settings(GyroMode::ScopeOnly)
        };
        let mut f = GyroAimFilter::new(s, Orientation::LandscapeLeft).unwrap();
        let fast: Vec<_> = (0..20)
            .map(|i| sample(i as f64 * 0.01, [5.0, 0.0, 0.0]))
            .collect();
        assert!(f.process(&fast, true).yaw_rad > 0.0);
        f.process(&[sample(0.20, [0.0; 3])], false); // ADS released
        let still: Vec<_> = (21..30)
            .map(|i| sample(i as f64 * 0.01, [0.0; 3]))
            .collect();
        assert_eq!(
            f.process(&still, true),
            AimDelta::default(),
            "stale velocity replayed"
        );
    }

    #[test]
    fn tiny_dt_and_duplicates_are_safe() {
        for tau in [0.0, 1e-6, 0.2] {
            let s = GyroAimSettings {
                smoothing_tau_s: tau,
                ..settings(GyroMode::Always)
            };
            let mut f = GyroAimFilter::new(s, Orientation::LandscapeLeft).unwrap();
            let mut v: Vec<_> = (0..1000)
                .map(|i| sample(i as f64 * 1e-9, [2.0, 0.0, 0.0]))
                .collect();
            v.push(sample(999e-9, [100.0, 0.0, 0.0])); // duplicate timestamp: dropped on purpose
            let d = f.process(&v, false);
            assert!(
                d.yaw_rad.is_finite() && d.yaw_rad >= 0.0,
                "tau {tau}: {d:?}"
            );
            assert!(
                d.yaw_rad <= 2.0 * 999e-9 * (1.0 + 1e-3),
                "tau {tau}: overshoot {d:?}"
            );
        }
    }

    #[test]
    fn set_settings_keeps_the_stream_clock() {
        let mut f =
            GyroAimFilter::new(settings(GyroMode::Always), Orientation::LandscapeLeft).unwrap();
        f.process(&[sample(0.0, [1.0, 0.0, 0.0])], false);
        f.set_settings(GyroAimSettings {
            sensitivity: 2.0,
            ..settings(GyroMode::Always)
        })
        .unwrap();
        let d = f.process(&[sample(0.01, [1.0, 0.0, 0.0])], false);
        assert!(
            (d.yaw_rad - 0.02).abs() < 1e-6,
            "first interval after the change is kept: {d:?}"
        );
        assert!(
            f.set_settings(GyroAimSettings {
                sensitivity: 0.0,
                ..GyroAimSettings::default()
            })
            .is_err()
        );
    }

    #[test]
    fn invalid_settings_are_rejected() {
        let ok = GyroAimSettings::default();
        assert_eq!(ok.validate(), Ok(()));
        for (bad, err) in [
            (
                GyroAimSettings {
                    sensitivity: 0.0,
                    ..ok
                },
                SettingsError::Sensitivity,
            ),
            (
                GyroAimSettings {
                    sensitivity: f32::NAN,
                    ..ok
                },
                SettingsError::Sensitivity,
            ),
            (
                GyroAimSettings {
                    sensitivity: 11.0,
                    ..ok
                },
                SettingsError::Sensitivity,
            ),
            (
                GyroAimSettings {
                    deadzone_rad_s: -0.1,
                    ..ok
                },
                SettingsError::Deadzone,
            ),
            (
                GyroAimSettings {
                    smoothing_tau_s: 0.5,
                    ..ok
                },
                SettingsError::Smoothing,
            ),
        ] {
            assert_eq!(bad.validate(), Err(err), "{bad:?}");
            assert!(GyroAimFilter::new(bad, Orientation::LandscapeLeft).is_err());
        }
    }

    fn rate() -> impl Strategy<Value = [f32; 3]> {
        [-10.0f32..10.0, -10.0f32..10.0, -10.0f32..10.0]
    }

    /// Any finite f32, including values far beyond MAX_RATE_RAD_S.
    fn wild_rate() -> impl Strategy<Value = [f32; 3]> {
        let f = any::<f32>().prop_filter("finite", |x| x.is_finite());
        [f.clone(), f.clone(), f]
    }

    fn any_settings() -> impl Strategy<Value = GyroAimSettings> {
        (0.01f32..10.0, any::<bool>(), 0.0f32..1.0, 0.0f32..0.2).prop_map(|(s, inv, dz, tau)| {
            GyroAimSettings {
                mode: GyroMode::Always,
                sensitivity: s,
                invert_y: inv,
                deadzone_rad_s: dz,
                smoothing_tau_s: tau,
            }
        })
    }

    proptest! {
        // AC-3 consistency only (the mapping's actual directions are pinned by
        // physical_rotations_map_to_the_right_view_direction): both orientations agree.
        #[test]
        fn orientation_remap_is_consistent(s in any_settings(), rates in proptest::collection::vec(rate(), 2..50)) {
            let left: Vec<_> = rates.iter().enumerate()
                .map(|(i, r)| GyroSample { t_s: i as f64 / 120.0, rate: *r }).collect();
            // landscape-right = landscape-left rotated 180° about z: device x and y readings flip sign
            let right: Vec<_> = left.iter().map(|g| GyroSample { rate: [-g.rate[0], -g.rate[1], g.rate[2]], ..*g }).collect();
            let a = GyroAimFilter::new(s, Orientation::LandscapeLeft).unwrap().process(&left, false);
            let b = GyroAimFilter::new(s, Orientation::LandscapeRight).unwrap().process(&right, false);
            prop_assert_eq!(a, b);
        }

        // AC-6: output is linear in sensitivity.
        #[test]
        fn output_scales_with_sensitivity(s in any_settings(), k in 0.1f32..1.0, rates in proptest::collection::vec(rate(), 2..50)) {
            let samples: Vec<_> = rates.iter().enumerate()
                .map(|(i, r)| GyroSample { t_s: i as f64 / 120.0, rate: *r }).collect();
            let base = GyroAimFilter::new(s, Orientation::LandscapeLeft).unwrap().process(&samples, false);
            let scaled_s = GyroAimSettings { sensitivity: s.sensitivity * k, ..s };
            let scaled = GyroAimFilter::new(scaled_s, Orientation::LandscapeLeft).unwrap().process(&samples, false);
            let tol = |x: f32| 1e-4 + x.abs() * 1e-4;
            prop_assert!((scaled.yaw_rad - base.yaw_rad * k).abs() <= tol(base.yaw_rad));
            prop_assert!((scaled.pitch_rad - base.pitch_rad * k).abs() <= tol(base.pitch_rad));
        }

        // AC-5: smoothing never overshoots a constant rotation and converges to it.
        #[test]
        fn smoothing_converges_without_overshoot(r in 0.5f32..10.0, tau in 0.001f32..0.2, hz in 60.0f64..400.0) {
            let s = GyroAimSettings { smoothing_tau_s: tau, deadzone_rad_s: 0.0, ..GyroAimSettings { mode: GyroMode::Always, ..GyroAimSettings::default() } };
            let mut f = GyroAimFilter::new(s, Orientation::LandscapeLeft).unwrap();
            let dt = 1.0 / hz;
            let n = ((10.0 * f64::from(tau)) / dt).ceil() as usize + 2;
            let mut last = 0.0f32;
            for i in 0..n {
                let d = f.process(&[GyroSample { t_s: i as f64 * dt, rate: [r, 0.0, 0.0] }], false);
                prop_assert!(d.yaw_rad <= r * dt as f32 * (1.0 + 1e-5) + 1e-7, "overshoot at step {}", i);
                last = d.yaw_rad;
            }
            prop_assert!((last - r * dt as f32).abs() <= r * dt as f32 * 0.01, "not converged: {} vs {}", last, r * dt as f32);
        }

        // AC-7 / robustness: finite input never produces non-finite output.
        #[test]
        fn output_is_always_finite(s in any_settings(), rates in proptest::collection::vec(wild_rate(), 0..50), aiming in any::<bool>()) {
            let samples: Vec<_> = rates.iter().enumerate()
                .map(|(i, r)| GyroSample { t_s: i as f64 * 0.004, rate: *r }).collect();
            let d = GyroAimFilter::new(s, Orientation::LandscapeLeft).unwrap().process(&samples, aiming);
            prop_assert!(d.yaw_rad.is_finite() && d.pitch_rad.is_finite());
        }
    }
}

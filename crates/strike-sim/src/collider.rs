//! Sim-owned analytic ground for parity scenarios (BACKLOG M1-4).
//!
//! `movement::step` takes `ground: Option<f32>` — the height of walkable ground under the player — and leaves
//! resolving it to the host. In a live match the host asks its physics engine. A parity scenario must not:
//! the engine's contact resolution is outside this crate's control, so its answer is not guaranteed to be the
//! same bits on every host. This module is the replacement for parity runs: an optional infinite horizontal
//! plane plus axis-aligned boxes whose tops are walkable, answered with comparisons and stored constants only
//! — no arithmetic on the returned height, so the height is *exactly* a scenario constant on every host.
//!
//! **What it models, honestly:** each box is a pillar whose top is the ground anywhere over its footprint,
//! at any feet height. `movement::step` stands a player on ground at or above its feet, so walking onto a
//! box of any height lifts the player onto its top in one tick. There are no walls, overhangs or slopes.
//! Parity scenarios use it for flat ground and low steps, where that is what an engine would do too; it is
//! not a level geometry model.
//!
//! The one thing that can differ between hosts is the player's `(x, z)`, which comes out of float movement.
//! Whether that point is inside a box's footprint is a decision on a float comparison, so every sample also
//! reports the relative margin of that decision ([`crate::relative_margin`]); the driver keeps the minimum
//! over the run (contract AC-7). A scenario whose path grazes a box edge shows a tiny margin and is fixed by
//! moving the box, never by a tolerance.

use crate::relative_margin;

/// A box whose top face is walkable. Footprint is the closed rectangle `min..=max` on the X/Z plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundBox {
    /// Footprint corner with the smaller `[x, z]`.
    pub min: [f32; 2],
    /// Footprint corner with the larger `[x, z]`.
    pub max: [f32; 2],
    /// Height of the walkable top face.
    pub top: f32,
}

/// Why a ground description was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundError {
    /// The plane height was not finite.
    NonFinitePlane,
    /// A box field was not finite.
    NonFiniteBox(usize),
    /// A box footprint was empty or inverted on some axis (`min >= max`).
    EmptyBox(usize),
}

impl core::fmt::Display for GroundError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NonFinitePlane => write!(f, "ground plane height is not finite"),
            Self::NonFiniteBox(i) => write!(f, "ground box {i} has a non-finite field"),
            Self::EmptyBox(i) => write!(f, "ground box {i} has an empty footprint"),
        }
    }
}

impl core::error::Error for GroundError {}

/// What lies under a point, and how close the point is to changing that answer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundSample {
    /// Highest walkable surface under the point, or `None` over a void. Always a stored constant.
    pub height: Option<f32>,
    /// Relative margin, in `0.0..=1.0`, of the footprint decisions that *could change* `height`: an inside
    /// box whose top is the unique highest candidate, or an outside box whose top would beat `height`. A
    /// seam between equal-height tiles, or a box under the plane, is not a hazard and does not count. 1.0
    /// when no decision matters; 0.0 when one sits exactly on an edge or the point is not finite.
    pub margin: f32,
}

/// An optional plane plus walkable boxes. Validated on construction.
#[derive(Debug, Clone, PartialEq)]
pub struct Ground {
    plane: Option<f32>,
    boxes: Vec<GroundBox>,
}

impl Ground {
    /// Builds a ground. Every value must be finite and every footprint non-empty on both axes.
    pub fn new(plane: Option<f32>, boxes: Vec<GroundBox>) -> Result<Self, GroundError> {
        if plane.is_some_and(|p| !p.is_finite()) {
            return Err(GroundError::NonFinitePlane);
        }
        // `-0.0` and `0.0` compare equal but are different bits; canonicalize so the returned height, and any
        // content hash over a ground, does not depend on how a scenario author spelled zero.
        let canon = |v: f32| if v == 0.0 { 0.0 } else { v };
        let plane = plane.map(canon);
        let mut boxes = boxes;
        for b in &mut boxes {
            b.top = canon(b.top);
        }
        for (i, b) in boxes.iter().enumerate() {
            let fields = [b.min[0], b.min[1], b.max[0], b.max[1], b.top];
            if fields.iter().any(|v| !v.is_finite()) {
                return Err(GroundError::NonFiniteBox(i));
            }
            if b.min[0] >= b.max[0] || b.min[1] >= b.max[1] {
                return Err(GroundError::EmptyBox(i));
            }
        }
        Ok(Self { plane, boxes })
    }

    /// A flat infinite plane at `height` and nothing else.
    pub fn plane(height: f32) -> Result<Self, GroundError> {
        Self::new(Some(height), Vec::new())
    }

    /// The walkable surface under `(x, z)`: the highest box top whose footprint contains the point, else the
    /// plane, else `None`. A non-finite coordinate is over nothing, with margin 0.
    pub fn sample(&self, x: f32, z: f32) -> GroundSample {
        if !(x.is_finite() && z.is_finite()) {
            return GroundSample {
                height: None,
                margin: 0.0,
            };
        }
        // Each footprint test is four comparisons. Inside needs all four, so it is only as robust as the
        // weakest; outside needs any one to fail, so it is as robust as the strongest failing one. A point far
        // outside on one axis is therefore not flagged just because it lines up with an edge.
        let decide = |b: &GroundBox| {
            let checks = [
                (x >= b.min[0], relative_margin(x, b.min[0])),
                (x <= b.max[0], relative_margin(x, b.max[0])),
                (z >= b.min[1], relative_margin(z, b.min[1])),
                (z <= b.max[1], relative_margin(z, b.max[1])),
            ];
            let inside = checks.iter().all(|&(holds, _)| holds);
            let margin = if inside {
                checks.iter().map(|&(_, m)| m).fold(1.0, f32::min)
            } else {
                checks
                    .iter()
                    .filter(|&&(holds, _)| !holds)
                    .map(|&(_, m)| m)
                    .fold(0.0, f32::max)
            };
            (inside, margin)
        };

        // Heights are canonical (no -0.0), so equal values are equal bits and `max` is order-independent.
        let mut height = self.plane;
        for b in &self.boxes {
            if decide(b).0 && height.is_none_or(|h| b.top > h) {
                height = Some(b.top);
            }
        }
        // How many candidates reach that height: an inside box at the top matters only if it is the only one.
        let at_top = |h: f32| {
            usize::from(self.plane == Some(h))
                + self
                    .boxes
                    .iter()
                    .filter(|b| b.top == h && decide(b).0)
                    .count()
        };
        let mut margin = 1.0f32;
        for b in &self.boxes {
            let (inside, m) = decide(b);
            let matters = match (inside, height) {
                (true, Some(h)) => b.top == h && at_top(h) == 1,
                (true, None) | (false, None) => true,
                (false, Some(h)) => b.top > h,
            };
            if matters {
                margin = margin.min(m);
            }
        }
        GroundSample { height, margin }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step_box() -> GroundBox {
        GroundBox {
            min: [2.0, -1.0],
            max: [4.0, 1.0],
            top: 0.5,
        }
    }

    #[test]
    fn analytic_ground_is_exact_and_uses_no_transcendental() {
        let tall = GroundBox {
            min: [3.0, -0.5],
            max: [5.0, 0.5],
            top: 1.234_567_8,
        };
        let g = Ground::new(Some(-0.25), vec![step_box(), tall]).unwrap();

        // Heights are the stored constants, bit for bit.
        let bits = |x, z| g.sample(x, z).height.map(f32::to_bits);
        assert_eq!(bits(0.0, 0.0), Some((-0.25f32).to_bits()), "plane");
        assert_eq!(bits(2.5, 0.9), Some(0.5f32.to_bits()), "step");
        assert_eq!(
            bits(3.5, 0.0),
            Some(1.234_567_8f32.to_bits()),
            "overlap takes the highest top"
        );
        assert_eq!(bits(4.5, 0.0), Some(1.234_567_8f32.to_bits()), "tall only");
        // The footprint is closed: an edge point is inside.
        assert_eq!(bits(2.0, -1.0), Some(0.5f32.to_bits()));
        assert_eq!(bits(4.0, 1.0), Some(0.5f32.to_bits()));
        // One ULP outside the edge is outside.
        assert_eq!(
            bits(f32::from_bits(2.0f32.to_bits() - 1), 0.9),
            Some((-0.25f32).to_bits())
        );

        // No plane: a void where no box is.
        let floating = Ground::new(None, vec![step_box()]).unwrap();
        assert_eq!(floating.sample(0.0, 0.0).height, None);
        assert_eq!(floating.sample(3.0, 0.0).height, Some(0.5));
        // A box below the plane does not lower it.
        let pit = Ground::new(
            Some(0.0),
            vec![GroundBox {
                min: [0.0, 0.0],
                max: [1.0, 1.0],
                top: -2.0,
            }],
        )
        .unwrap();
        assert_eq!(pit.sample(0.5, 0.5).height, Some(0.0));
        for bad in [f32::NAN, f32::INFINITY] {
            assert_eq!(
                g.sample(bad, 0.0),
                GroundSample {
                    height: None,
                    margin: 0.0
                }
            );
        }

        // Tripwire for this module; the crate-wide AC-3 scan is the driver's test.
        let source = include_str!("collider.rs");
        let cut = ["#[cfg(test)]\nmod ", "tests {"].concat();
        let production = source.split(cut.as_str()).next().unwrap();
        assert!(
            production.len() < source.len(),
            "test-module marker not found"
        );
        for name in [
            "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "exp", "exp2", "ln", "log",
            "log2", "log10", "powf", "powi", "hypot", "cbrt", "mul_add", "sqrt",
        ] {
            for call in [format!(".{name}("), format!("::{name}(")] {
                assert!(!production.contains(&call), "collider.rs calls {name}");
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
            assert!(!production.contains(api), "collider.rs uses {api}");
        }
    }

    #[test]
    fn the_footprint_margin_tracks_the_nearest_deciding_edge() {
        let g = Ground::new(Some(0.0), vec![step_box()]).unwrap();
        let margin = |x, z| g.sample(x, z).margin;
        // Exactly on an edge: no margin at all.
        assert_eq!(margin(2.0, 0.0), 0.0);
        assert_eq!(margin(3.0, 1.0), 0.0);
        // Inside: the nearest edge decides. At (3, 0) the nearest edges are x = 2 and x = 4, 1 m away; the
        // scale floor is 1 m below |x| = 3, so the margin is 1 / 4 (against the edge at 4).
        assert_eq!(margin(3.0, 0.0), relative_margin(3.0, 4.0));
        assert_eq!(margin(3.0, 0.0), 0.25);
        // Outside by a lot on one axis: lining up with an edge on the other axis is not a hazard.
        assert_eq!(margin(2.0, 50.0), relative_margin(50.0, 1.0));
        assert!(margin(2.0, 50.0) > 0.9);
        // Outside, near one edge only: that edge decides.
        let near = f32::from_bits(4.0f32.to_bits() + 4);
        assert!(margin(near, 0.0) < 1e-5);
        assert!(margin(near, 0.0) > 0.0);
        // No boxes: nothing to decide.
        assert_eq!(Ground::plane(0.0).unwrap().sample(123.0, -4.0).margin, 1.0);
    }

    #[test]
    fn only_decisions_that_could_change_the_height_count() {
        // Two tiles with equal tops meeting at x = 4: walking across the seam is not a hazard.
        let tile = |x0, x1| GroundBox {
            min: [x0, -1.0],
            max: [x1, 1.0],
            top: 0.5,
        };
        let seam = Ground::new(None, vec![tile(2.0, 4.0), tile(4.0, 6.0)]).unwrap();
        assert_eq!(seam.sample(4.0, 0.0).height, Some(0.5));
        assert!(seam.sample(4.0, 0.0).margin > 0.1, "seam flagged");
        // A box under the plane never changes the answer.
        let pit = Ground::new(
            Some(0.0),
            vec![GroundBox {
                min: [0.0, 0.0],
                max: [1.0, 1.0],
                top: -2.0,
            }],
        )
        .unwrap();
        assert_eq!(pit.sample(1.0, 0.5).margin, 1.0);
        // A low box fully covered by a higher one with the same footprint: its edges are irrelevant, and the
        // higher one's edges at x = 10 are what matter.
        let low = GroundBox {
            min: [0.0, 0.0],
            max: [10.0, 10.0],
            top: 0.2,
        };
        let high = GroundBox { top: 0.4, ..low };
        let stack = Ground::new(None, vec![low, high]).unwrap();
        assert_eq!(stack.sample(5.0, 5.0).height, Some(0.4));
        // An edge whose crossing would change the height is still caught, from either side.
        let step = Ground::new(Some(0.0), vec![step_box()]).unwrap();
        assert_eq!(step.sample(2.0, 0.0).margin, 0.0, "inside, on the edge");
        let just_out = f32::from_bits(2.0f32.to_bits() - 1);
        assert!(
            step.sample(just_out, 0.0).margin < 1e-6,
            "outside, at the edge"
        );
        // An outside box lower than the current ground cannot change it.
        let under = Ground::new(
            Some(1.0),
            vec![GroundBox {
                top: 0.5,
                ..step_box()
            }],
        )
        .unwrap();
        assert_eq!(under.sample(just_out, 0.0).margin, 1.0);
    }

    #[test]
    fn boxes_are_pillars_and_zero_is_canonical() {
        // A 10 m box is ground at its top for any feet height: the documented "pillar" model.
        let tower = Ground::new(
            Some(0.0),
            vec![GroundBox {
                top: 10.0,
                ..step_box()
            }],
        )
        .unwrap();
        assert_eq!(tower.sample(3.0, 0.0).height, Some(10.0));
        // -0.0 and 0.0 are the same ground, whichever is declared, down to the bits.
        let spelled = |plane: f32, top: f32| {
            Ground::new(Some(plane), vec![GroundBox { top, ..step_box() }]).unwrap()
        };
        for g in [spelled(0.0, -0.0), spelled(-0.0, 0.0), spelled(-0.0, -0.0)] {
            for x in [0.0, 3.0] {
                assert_eq!(g.sample(x, 0.0).height.map(f32::to_bits), Some(0));
            }
        }
        // A strictly higher box wins; an equal one changes nothing (pins `>` against `>=`), and its edge is
        // then irrelevant.
        let twin = Ground::new(Some(0.5), vec![step_box()]).unwrap();
        assert_eq!(twin.sample(3.0, 0.0).height, Some(0.5));
        assert_eq!(
            twin.sample(2.0, 0.0).margin,
            1.0,
            "equal top: edge irrelevant"
        );
        // A footprint spelled -0.0..0.0 is empty.
        let mut zero = step_box();
        zero.min[0] = -0.0;
        zero.max[0] = 0.0;
        assert_eq!(
            Ground::new(None, vec![zero]).map(|_| ()),
            Err(GroundError::EmptyBox(0))
        );
    }

    #[test]
    fn invalid_ground_is_refused() {
        assert_eq!(
            Ground::plane(f32::NAN).map(|_| ()),
            Err(GroundError::NonFinitePlane)
        );
        let mut b = step_box();
        b.top = f32::INFINITY;
        assert_eq!(
            Ground::new(None, vec![step_box(), b]).map(|_| ()),
            Err(GroundError::NonFiniteBox(1))
        );
        let mut flat = step_box();
        flat.max[1] = flat.min[1];
        assert_eq!(
            Ground::new(None, vec![flat]).map(|_| ()),
            Err(GroundError::EmptyBox(0))
        );
        let mut inverted = step_box();
        inverted.min[0] = 9.0;
        assert_eq!(
            Ground::new(None, vec![inverted]).map(|_| ()),
            Err(GroundError::EmptyBox(0))
        );
        for e in [
            GroundError::NonFinitePlane,
            GroundError::NonFiniteBox(0),
            GroundError::EmptyBox(0),
        ] {
            assert!(!e.to_string().is_empty());
        }
    }
}

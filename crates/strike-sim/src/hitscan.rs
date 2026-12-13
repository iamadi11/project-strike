//! Hitscan: a shot is a ray tested against player hitboxes; the nearest hit wins.
//!
//! The server decides hits (AGENTS.md §6.2). Hitbox positions come from the caller: animation poses and lag
//! compensation (rewinding hitboxes to the shooter's view tick) live in strike-game / strike-net. World
//! geometry occlusion is the engine's job too. Damage is `WeaponSpec::damage_at(hit.distance)`.

use crate::{PlayerId, Vec3, relative_margin};

/// Body region of a hitbox, for zone damage multipliers later. Declaration order is the tie-break priority
/// when a ray enters two hitboxes at the same distance: Head, then Body, then Limb.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Zone {
    Head,
    Body,
    Limb,
}

/// A capsule: every point within `radius` of the segment `a`–`b`. A sphere is a capsule with `a == b`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hitbox {
    pub owner: PlayerId,
    pub zone: Zone,
    pub a: Vec3,
    pub b: Vec3,
    pub radius: f32,
}

impl Hitbox {
    pub fn sphere(owner: PlayerId, zone: Zone, center: Vec3, radius: f32) -> Self {
        Self::capsule(owner, zone, center, center, radius)
    }

    pub fn capsule(owner: PlayerId, zone: Zone, a: Vec3, b: Vec3, radius: f32) -> Self {
        Self {
            owner,
            zone,
            a,
            b,
            radius,
        }
    }
}

/// The nearest hitbox a ray entered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// Metres along the ray from its origin to where it enters the hitbox (0 if the origin is inside).
    pub distance: f32,
    pub zone: Zone,
    pub owner: PlayerId,
    /// Index of the hit hitbox in the slice passed to [`raycast`].
    pub index: usize,
}

/// Casts a ray from `origin` along `direction` up to `max_range` metres (inclusive) and returns the nearest
/// hit, skipping hitboxes owned by `shooter`. Equal distances (e.g. a muzzle inside overlapping head and
/// body, both at 0) go to the higher-priority [`Zone`], then to the earlier hitbox in the slice, so the
/// result is deterministic.
///
/// Fails closed: a ray that is non-finite, zero-length, or whose squared length over- or underflows f32
/// (components beyond about 1e19 or all below about 1e-19), or a non-finite / negative range, hits nothing.
/// Corrupt hitboxes (non-finite, radius <= 0, or radius² not finite) are skipped.
///
/// ponytail: linear scan over every hitbox — fine for 8 players x a handful of boxes. Add a broad phase
/// (bounding sphere per player) if hitbox counts grow.
pub fn raycast(
    origin: Vec3,
    direction: Vec3,
    max_range: f32,
    shooter: PlayerId,
    hitboxes: &[Hitbox],
) -> Option<Hit> {
    let dir = unit_ray(origin, direction, max_range)?;
    nearest_hit(origin, dir, max_range, shooter, hitboxes)
}

/// The unit direction of a valid ray, or None for one [`raycast`] refuses.
fn unit_ray(origin: Vec3, direction: Vec3, max_range: f32) -> Option<Vec3> {
    let len = direction.length();
    let ray_ok = origin.is_finite()
        && len.is_finite()
        && len > 0.0
        && max_range.is_finite()
        && max_range >= 0.0;
    ray_ok.then(|| direction * (1.0 / len))
}

/// The nearest hitbox not owned by `shooter` entered within `max_range` along the unit ray `dir`.
fn nearest_hit(
    origin: Vec3,
    dir: Vec3,
    max_range: f32,
    shooter: PlayerId,
    hitboxes: &[Hitbox],
) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    for (index, hitbox) in hitboxes.iter().enumerate() {
        if hitbox.owner == shooter {
            continue;
        }
        let Some(t) = entry_distance(origin, dir, hitbox).t else {
            continue;
        };
        let better = |b: Hit| t < b.distance || (t == b.distance && hitbox.zone < b.zone);
        if t <= max_range && best.is_none_or(better) {
            best = Some(Hit {
                distance: t,
                zone: hitbox.zone,
                owner: hitbox.owner,
                index,
            });
        }
    }
    best
}

/// [`raycast`], plus the relative margin ([`crate::relative_margin`]) of the float decisions that could
/// change its result — what the match driver records for the decision log (contract AC-7). The hit is
/// identical to [`raycast`]'s: the same first pass picks it, and a second pass over the same arithmetic
/// collects the margin (plain [`raycast`] skips that pass).
///
/// A decision counts unless flipping it provably cannot change the result (which hitbox, or the distance).
/// With `cut` = the winner's distance, or `max_range` when nothing is hit:
/// * the origin-inside test, for every hitbox — whichever way the ray points: the outside path's rounding
///   need not agree with it at the surface (an oblique inward ray can even miss, `t` rounding below 0), and
///   two hitboxes "tied" at 0 can each flip. This margin also covers each part's `t >= 0` cut: `t` is near
///   0 only for a muzzle on that part's surface, which is the capsule's surface or inside it;
/// * grazing (the sign of `r² − miss²`) for the part the winner was entered through, and for the winner's
///   other parts that could be entered no later than `cut` (`approach − r/sqrt(qa) <= cut`, in front of the
///   muzzle, within the length for the side, and for an end sphere grazed beyond its end's plane): the
///   winner's entry moving from one of its parts to another is continuous, so only a part appearing out
///   of a graze outside the rest of the capsule can jump it;
/// * for every part of every other hitbox — entered or not — the condition under which it would be entered
///   before `cut`: `miss² <= r²` when its closest approach is no later than `cut`, else
///   `miss² <= r² − qa·(approach − cut)²`; skipped when no change of `miss²` can meet it (behind the
///   muzzle, too far beyond `cut`, or a cylinder side whose possible entries lie past the capsule's ends).
///   This includes an end sphere the ray only skims where it leaves the side through an end cap — the one
///   place the side's length clip is discontinuous;
/// * the near-parallel guard `qa <= f32::EPSILON`, on its own scale (`qa / EPSILON` against 1): when the
///   winner was entered through the cylinder side, or when it skipped a side the ray comes within the
///   radius of before `cut`;
/// * the range cut `t <= max_range` — for the winner, and for every entry when nothing is hit;
/// * the nearest-hit choice — each other entered hitbox within range against the winner.
///
/// Not counted: the side's length clip on its own (continuous where the end sphere is properly entered;
/// covered by that sphere's graze where it is only skimmed). A losing hitbox's entry distance is only as
/// precise as its own arithmetic, at worst `sqrt(ulp(r²) / qa)` near its tangent; a loser that close to the
/// winner already reports a small nearest-hit margin. An invalid ray or range is the worst case, 0; the
/// validity cut itself (a direction whose squared length over- or underflows) carries no margin, since aim
/// arrives as fixed-point unit vectors (strike_sim::recording) far from either limit.
pub fn raycast_with_margin(
    origin: Vec3,
    direction: Vec3,
    max_range: f32,
    shooter: PlayerId,
    hitboxes: &[Hitbox],
) -> (Option<Hit>, f32) {
    let Some(dir) = unit_ray(origin, direction, max_range) else {
        return (None, 0.0);
    };
    // Pass 1: the hit, exactly as raycast decides it.
    let best = nearest_hit(origin, dir, max_range, shooter, hitboxes);

    // Pass 2: the margin of every decision that could have changed it.
    let cut = best.map_or(max_range, |b| b.distance);
    let mut margin = 1.0f32;
    let targets = hitboxes.iter().enumerate();
    for (index, hitbox) in targets.filter(|(_, h)| h.owner != shooter) {
        let e = entry_distance(origin, dir, hitbox);
        let is_winner = best.is_some_and(|b| b.index == index);
        margin = margin.min(e.margin(cut, is_winner));
        let Some(t) = e.t else {
            continue;
        };
        match best {
            Some(_) if is_winner => margin = margin.min(relative_margin(t, max_range)),
            Some(b) => {
                // Beyond range it cannot beat a winner that is within range; within range it competes on
                // distance. A tie at 0 is decided by each side's inside test and `t >= 0`, counted above:
                // the loser cannot get below 0, so only the winner's own decisions can move it.
                if t <= max_range && !(t == 0.0 && b.distance == 0.0) {
                    margin = margin.min(relative_margin(t, b.distance));
                }
            }
            None => margin = margin.min(relative_margin(t, max_range)),
        }
    }
    (best, margin)
}

/// The outcome of the entry test for one hitbox, with what the margin pass needs to judge its decisions.
struct Entry {
    /// Distance along the ray at which it enters the hitbox, if it does.
    t: Option<f32>,
    /// Margin of the origin-inside test.
    inside_margin: f32,
    /// The end spheres and the cylinder side; `t` is the earliest of their entries.
    parts: [Candidate; 3],
    /// The near-parallel guard on the cylinder side.
    guard: Guard,
}

impl Entry {
    /// A corrupt hitbox: skipped, nothing decided on a float.
    const SKIPPED: Self = Self {
        t: None,
        inside_margin: 1.0,
        parts: [Candidate::NONE; 3],
        guard: Guard::NONE,
    };

    /// Smallest margin among this hitbox's own decisions that could change a result whose deciding
    /// distance is `cut` (see [`raycast_with_margin`]).
    fn margin(&self, cut: f32, is_winner: bool) -> f32 {
        let mut m = self.inside_margin;
        for (i, c) in self.parts.iter().enumerate() {
            let deciding = is_winner && c.t.is_some() && c.t == self.t;
            if deciding {
                m = m.min(c.graze);
            } else if is_winner {
                // The winner's own other parts: moving its entry from one part to another is continuous,
                // so only a part appearing out of a graze can jump it (a skimmed end sphere included), and
                // only if it could be entered no later than `cut`.
                let earliest = c.approach - (c.r2 / c.qa).sqrt();
                let can_reach = c.approach >= 0.0 && c.within && c.beyond_end && earliest <= cut;
                if c.approach.is_nan() || earliest.is_nan() || can_reach {
                    m = m.min(c.graze);
                }
            } else if let Some(flip) = c.undercut_margin(cut) {
                m = m.min(flip);
            }
            if deciding && i == SIDE {
                m = m.min(self.guard.margin);
            }
        }
        if self.guard.skipped && self.guard.could_reach(cut) {
            m = m.min(self.guard.margin);
        }
        m
    }
}

/// Index of the cylinder side in [`Entry::parts`].
const SIDE: usize = 2;

/// Distance along the unit ray `dir` at which it enters `hitbox`, if it does, with the decisions behind it.
fn entry_distance(origin: Vec3, dir: Vec3, hitbox: &Hitbox) -> Entry {
    let (a, r) = (hitbox.a, hitbox.radius);
    // A radius whose square overflows (e.g. 2e19) would make every ray start "inside": skip it.
    if !(a.is_finite() && hitbox.b.is_finite() && r > 0.0 && (r * r).is_finite()) {
        return Entry::SKIPPED;
    }
    let axis = hitbox.b - a;
    let len2 = axis.dot(axis);

    // Origin inside the capsule (closest point on the segment within the radius): hit at the muzzle.
    let s = if len2 > 0.0 {
        ((origin - a).dot(axis) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let to_axis = origin - (a + axis * s);
    let to_axis2 = to_axis.dot(to_axis);
    let inside_margin = relative_margin(to_axis2, r * r);
    if to_axis2 <= r * r {
        return Entry {
            t: Some(0.0),
            inside_margin,
            ..Entry::SKIPPED
        };
    }

    // From outside, the capsule (union of two end spheres and the cylinder between them) is entered at the
    // earliest entry into any of the three.
    let (side, guard) = if len2 > 0.0 {
        cylinder_entry(origin, dir, a, axis, len2, r)
    } else {
        (Candidate::NONE, Guard::NONE)
    };
    let mut parts = [
        sphere_entry(origin, dir, a, r),
        sphere_entry(origin, dir, hitbox.b, r),
        side,
    ];
    // Where does the ray graze each end sphere: beyond that end's plane, or inside the cylinder's extent?
    // Inside it, the ray is already in the capsule there (the side was entered earlier), so the sphere
    // appearing out of that graze cannot move the capsule's entry. Kept conservatively near the plane.
    if len2 > 0.0 {
        let slack = 1e-3 * len2;
        let along = |c: &Candidate| (origin + dir * c.approach - a).dot(axis);
        let (at_a, at_b) = (along(&parts[0]), along(&parts[1]));
        parts[0].beyond_end = at_a <= slack || at_a.is_nan();
        parts[1].beyond_end = at_b >= len2 - slack || at_b.is_nan();
    }
    Entry {
        t: parts.iter().filter_map(|c| c.t).reduce(f32::min),
        inside_margin,
        parts,
        guard,
    }
}

/// One part of a capsule's entry test and the decisions behind it.
#[derive(Clone, Copy)]
struct Candidate {
    /// Where the ray enters the part, if it does.
    t: Option<f32>,
    /// Margin of the grazing decision `r² − miss² >= 0`.
    graze: f32,
    /// Ray parameter of closest approach.
    approach: f32,
    /// Squared miss distance, radius², and `qa` (1 for a sphere): the entry is `approach − sqrt(h / qa)`
    /// with `h = r2 − miss2`.
    miss2: f32,
    r2: f32,
    qa: f32,
    /// Whether the stretch of ray where an entry could be lies within the part's extent (always, for a
    /// sphere; for the cylinder side, its length).
    within: bool,
    /// For an end sphere: whether its closest approach lies beyond (or at) its end's plane, outside the
    /// cylinder. Always true for the side and for a sphere hitbox.
    beyond_end: bool,
}

impl Candidate {
    /// A part that was not tested: no entry, nothing decided.
    const NONE: Self = Self {
        t: None,
        graze: 1.0,
        approach: f32::INFINITY,
        miss2: f32::INFINITY,
        r2: 0.0,
        qa: 1.0,
        within: false,
        beyond_end: true,
    };

    /// Margin of the decision that would let this part (not the winner's deciding part) change the result:
    /// being entered before `cut`. Entering at all needs `miss2 <= r2`; entering no later than `cut` when the
    /// closest approach lies beyond it needs `miss2 <= r2 − qa·(approach − cut)²`. None when no change of
    /// `miss2` can do it: the part is behind the muzzle, out of its extent, or too far beyond `cut`.
    fn undercut_margin(&self, cut: f32) -> Option<f32> {
        if self.approach.is_nan() || self.miss2.is_nan() {
            return Some(0.0);
        }
        if self.approach < 0.0 || !self.within {
            return None;
        }
        let beyond = self.approach - cut;
        let threshold = if beyond > 0.0 {
            self.r2 - self.qa * beyond * beyond
        } else {
            self.r2
        };
        (threshold > 0.0).then(|| relative_margin(self.miss2, threshold))
    }

    /// The part's decisions from its closest approach `t_closest`, squared miss distance `miss2`, radius²
    /// `r2` and `qa` (1 for a sphere): the entry is `t_closest − sqrt(h / qa)` with `h = r2 − miss2`.
    fn solve(t_closest: f32, miss2: f32, r2: f32, qa: f32) -> Self {
        let h = r2 - miss2;
        let half = (h / qa).sqrt(); // NaN on a miss, which fails the `t >= 0` test below
        let t = t_closest - half;
        Self {
            t: (t >= 0.0).then_some(t),
            graze: relative_margin(miss2, r2),
            approach: t_closest,
            miss2,
            r2,
            qa,
            within: true,
            beyond_end: true,
        }
    }
}

/// The near-parallel guard's decision: its margin, whether it skipped the side, and how close the ray can
/// get to the axis line (distance `perp` at the muzzle, changing by at most `drift` per metre of ray).
#[derive(Clone, Copy)]
struct Guard {
    margin: f32,
    skipped: bool,
    perp: f32,
    drift: f32,
    radius: f32,
}

impl Guard {
    const NONE: Self = Self {
        margin: 1.0,
        skipped: false,
        perp: f32::INFINITY,
        drift: 0.0,
        radius: 0.0,
    };

    /// Could the skipped side have been entered before `cut`? Conservative: NaN counts as yes.
    fn could_reach(&self, cut: f32) -> bool {
        let closest = self.perp - self.drift * cut;
        closest <= self.radius || closest.is_nan()
    }
}

/// Entry into a sphere the origin is outside of. The discriminant is computed from the perpendicular miss
/// distance, not as `b² - c`, which loses all precision for small heads at long range in f32.
fn sphere_entry(origin: Vec3, dir: Vec3, center: Vec3, r: f32) -> Candidate {
    let oc = origin - center;
    let t_closest = -oc.dot(dir);
    let miss = oc + dir * t_closest;
    let miss2 = miss.dot(miss);
    // `h / 1.0` is exactly `h` in IEEE, so this is bit-identical to the sphere's former `h.sqrt()`.
    Candidate::solve(t_closest, miss2, r * r, 1.0)
}

/// Entry through the side of the finite cylinder from `a` along `axis` (squared length `len2`).
///
/// ponytail: rays within ~0.02° of the axis skip the side (sub-millimetre error on a 2 m capsule); the end
/// spheres still catch them.
fn cylinder_entry(
    origin: Vec3,
    dir: Vec3,
    a: Vec3,
    axis: Vec3,
    len2: f32,
    r: f32,
) -> (Candidate, Guard) {
    // Project out the axial component and solve the 2D circle problem in the perpendicular plane.
    let oa = origin - a;
    let d_perp = dir - axis * (dir.dot(axis) / len2);
    let o_perp = oa - axis * (oa.dot(axis) / len2);
    let qa = d_perp.dot(d_perp);
    let skipped = qa <= f32::EPSILON;
    let guard = Guard {
        // On the decision's own scale: qa against EPSILON as a ratio against 1 (qa = sin² of the ray-axis
        // angle, so this is small only within a few EPSILONs of the threshold, about 0.02° off the axis).
        margin: relative_margin(qa / f32::EPSILON, 1.0),
        skipped,
        perp: o_perp.length(),
        drift: qa.sqrt(),
        radius: r,
    };
    if skipped {
        return (Candidate::NONE, guard);
    }
    let t_closest = -o_perp.dot(d_perp) / qa;
    let miss = o_perp + d_perp * t_closest;
    let miss2 = miss.dot(miss);
    let mut candidate = Candidate::solve(t_closest, miss2, r * r, qa);
    // A graze of the infinite cylinder beyond the capsule's ends cannot become a side entry: count it only
    // if the stretch of ray where any entry could be, `approach − r/sqrt(qa) ..= approach`, comes within
    // the axial extent (conservatively, as a symmetric band; NaN counts).
    let len = len2.sqrt();
    let centre = (oa + dir * t_closest).dot(axis) / len;
    let spread = (dir.dot(axis) / len).abs() * (r * r / qa).sqrt();
    candidate.within = !(centre + spread < 0.0 || centre - spread > len);
    // Within the finite cylinder? Not counted itself: where the side meets an end sphere the entry is
    // continuous unless the ray only skims that sphere, and the skimmed sphere's margin (its graze for the
    // winner, its undercut margin for another hitbox) is counted.
    if let Some(t) = candidate.t {
        let along = (oa + dir * t).dot(axis);
        if !(0.0..=len2).contains(&along) {
            candidate.t = None;
        }
    }
    (candidate, guard)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weapon::WeaponSpec;
    use proptest::prelude::*;

    const SHOOTER: PlayerId = 7;
    const FWD: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() <= 1e-4
    }

    fn ball(owner: PlayerId, center: Vec3, radius: f32) -> Hitbox {
        Hitbox::sphere(owner, Zone::Body, center, radius)
    }

    /// A standing enemy at depth `z`: body capsule y 0.2..1.3 (r 0.3, so it spans y -0.1..1.6), head sphere
    /// at y 1.75 (r 0.15) and an arm capsule at x 0.45, y 0.9..1.3 (r 0.08).
    fn enemy(owner: PlayerId, z: f32) -> [Hitbox; 3] {
        [
            Hitbox::capsule(
                owner,
                Zone::Body,
                Vec3::new(0.0, 0.2, z),
                Vec3::new(0.0, 1.3, z),
                0.3,
            ),
            Hitbox::sphere(owner, Zone::Head, Vec3::new(0.0, 1.75, z), 0.15),
            Hitbox::capsule(
                owner,
                Zone::Limb,
                Vec3::new(0.45, 0.9, z),
                Vec3::new(0.45, 1.3, z),
                0.08,
            ),
        ]
    }

    fn shoot(origin: Vec3, dir: Vec3, boxes: &[Hitbox]) -> Option<Hit> {
        raycast(origin, dir, 1000.0, SHOOTER, boxes)
    }

    fn dist(origin: Vec3, dir: Vec3, boxes: &[Hitbox]) -> f32 {
        shoot(origin, dir, boxes).expect("expected a hit").distance
    }

    // AC-7: entry = center distance minus radius when aimed at the center; offset by 0.3 into a 0.5 sphere
    // the chord half-length is sqrt(0.25 - 0.09) = 0.4.
    #[test]
    fn sphere_hit_distance_is_entry_point() {
        let target = [ball(1, Vec3::new(0.0, 0.0, 10.0), 0.5)];
        assert!(close(dist(Vec3::ZERO, FWD, &target), 9.5));
        assert!(
            close(dist(Vec3::ZERO, FWD * 5.0, &target), 9.5),
            "direction need not be unit"
        );
        let offset = [ball(1, Vec3::new(0.3, 0.0, 10.0), 0.5)];
        assert!(close(dist(Vec3::ZERO, FWD, &offset), 9.6));
        let diagonal = [ball(1, Vec3::new(10.0, 0.0, 10.0), 1.0)];
        let d = dist(Vec3::ZERO, Vec3::new(1.0, 0.0, 1.0), &diagonal);
        assert!(close(d, 200.0f32.sqrt() - 1.0), "{d}");
    }

    // AC-7: a 10 cm head 300 m away along an awkward direction, aimed dead centre, is entered at 299.9 m.
    #[test]
    fn long_range_center_shot_hits() {
        let dir = Vec3::new(1.0, 2.0, 3.0);
        let center = dir * (300.0 / dir.length());
        let head = [Hitbox::sphere(1, Zone::Head, center, 0.1)];
        let d = dist(Vec3::ZERO, dir, &head);
        assert!((d - 299.9).abs() < 1e-3, "{d}");
    }

    // AC-7: capsule axis x = 0, z = 10, y 0.2..1.4, radius 0.3.
    #[test]
    fn capsule_body_and_caps() {
        let cap = [Hitbox::capsule(
            1,
            Zone::Body,
            Vec3::new(0.0, 0.2, 10.0),
            Vec3::new(0.0, 1.4, 10.0),
            0.3,
        )];
        let up = Vec3::new(0.0, 1.0, 0.0);
        // Side of the cylinder, head-on and from the side.
        assert!(close(dist(Vec3::new(0.0, 1.0, 0.0), FWD, &cap), 9.7));
        assert!(close(
            dist(Vec3::new(-10.0, 1.0, 10.0), Vec3::new(1.0, 0.0, 0.0), &cap),
            9.7
        ));
        // Lateral offset 0.29: chord half-length sqrt(0.09 - 0.0841).
        assert!(close(
            dist(Vec3::new(0.29, 1.0, 0.0), FWD, &cap),
            10.0 - (0.09f32 - 0.0841).sqrt()
        ));
        assert_eq!(shoot(Vec3::new(0.31, 1.0, 0.0), FWD, &cap), None);
        // Along the axis (parallel to it): top cap at 1.7, bottom cap at -0.1.
        assert!(close(dist(Vec3::new(0.0, 5.0, 10.0), up * -1.0, &cap), 3.3));
        assert!(close(dist(Vec3::new(0.0, -5.0, 10.0), up, &cap), 4.9));
        // Through the top hemisphere 0.15 above its centre: sqrt(0.09 - 0.0225) short of z = 10.
        assert!(close(
            dist(Vec3::new(0.0, 1.55, 0.0), FWD, &cap),
            10.0 - (0.09f32 - 0.0225).sqrt()
        ));
    }

    // AC-7
    #[test]
    fn misses_return_none() {
        let target = [ball(1, Vec3::new(0.0, 0.0, 10.0), 0.5)];
        assert_eq!(
            shoot(Vec3::ZERO, FWD * -1.0, &target),
            None,
            "pointing away"
        );
        assert_eq!(
            shoot(Vec3::new(1.0, 0.0, 0.0), FWD, &target),
            None,
            "passes beside"
        );
        assert_eq!(
            shoot(Vec3::new(0.0, 0.0, 20.0), FWD, &target),
            None,
            "target behind"
        );
        assert_eq!(shoot(Vec3::ZERO, FWD, &[]), None);
    }

    // AC-7
    #[test]
    fn nearest_hit_wins_and_zone_is_reported() {
        let mut boxes = enemy(2, 20.0).to_vec();
        boxes.extend(enemy(1, 10.0));
        let torso = Vec3::new(0.0, 1.0, 0.0);
        let hit = shoot(torso, FWD, &boxes).unwrap();
        assert!(close(hit.distance, 9.7) && hit.zone == Zone::Body && hit.owner == 1);
        assert_eq!(hit.index, 3, "enemy 1's body follows enemy 2's three boxes");
        boxes.reverse();
        let hit = shoot(torso, FWD, &boxes).unwrap();
        assert!(
            close(hit.distance, 9.7) && hit.owner == 1 && hit.index == 2,
            "order-independent"
        );

        let head = shoot(Vec3::new(0.0, 1.75, 0.0), FWD, &boxes).unwrap();
        assert!(close(head.distance, 9.85) && head.zone == Zone::Head && head.owner == 1);
        let arm = shoot(Vec3::new(0.45, 1.1, 0.0), FWD, &boxes).unwrap();
        assert!(close(arm.distance, 9.92) && arm.zone == Zone::Limb && arm.owner == 1);
    }

    // AC-7: equal distances resolve by zone priority Head > Body > Limb, then by slice order.
    #[test]
    fn equal_distance_ties_prefer_head_then_slice_order() {
        let at = |owner, zone, z: f32, r| Hitbox::sphere(owner, zone, Vec3::new(0.0, 0.0, z), r);
        // Muzzle inside overlapping limb, body and head: all at distance 0.
        let overlapping = [
            at(1, Zone::Limb, 0.0, 1.0),
            at(1, Zone::Body, 0.0, 1.0),
            at(1, Zone::Head, 0.0, 0.5),
        ];
        let hit = shoot(Vec3::ZERO, FWD, &overlapping).unwrap();
        assert_eq!((hit.distance, hit.zone, hit.index), (0.0, Zone::Head, 2));
        // Identical spheres entered at exactly the same distance.
        let same = [at(1, Zone::Body, 10.0, 0.5), at(1, Zone::Head, 10.0, 0.5)];
        let hit = shoot(Vec3::ZERO, FWD, &same).unwrap();
        assert_eq!((hit.zone, hit.index), (Zone::Head, 1));
        let same = [at(1, Zone::Limb, 10.0, 0.5), at(1, Zone::Body, 10.0, 0.5)];
        assert_eq!(shoot(Vec3::ZERO, FWD, &same).unwrap().zone, Zone::Body);
        // Same zone: the earlier hitbox wins.
        let twins = [at(4, Zone::Body, 10.0, 0.5), at(5, Zone::Body, 10.0, 0.5)];
        let hit = shoot(Vec3::ZERO, FWD, &twins).unwrap();
        assert_eq!((hit.owner, hit.index), (4, 0));
    }

    // AC-7
    #[test]
    fn max_range_is_inclusive_limit() {
        let target = [ball(1, Vec3::new(0.0, 0.0, 50.5), 0.5)];
        assert_eq!(raycast(Vec3::ZERO, FWD, 49.9, SHOOTER, &target), None);
        assert!(raycast(Vec3::ZERO, FWD, 50.0, SHOOTER, &target).is_some());
        assert!(raycast(Vec3::ZERO, FWD, 60.0, SHOOTER, &target).is_some());
    }

    // AC-7
    #[test]
    fn origin_inside_enemy_hits_at_zero() {
        let hit = shoot(Vec3::new(0.0, 1.0, 10.0), FWD, &enemy(1, 10.0)).unwrap();
        assert_eq!((hit.distance, hit.owner), (0.0, 1));
    }

    // AC-8: the muzzle sits inside the shooter's own body and the shooter's arm is in front of it.
    #[test]
    fn own_hitboxes_are_ignored() {
        let mut boxes = enemy(SHOOTER, 0.0).to_vec();
        boxes.push(Hitbox::capsule(
            SHOOTER,
            Zone::Limb,
            Vec3::new(0.0, 1.0, 0.2),
            Vec3::new(0.0, 1.0, 0.8),
            0.08,
        ));
        boxes.extend(enemy(1, 10.0));
        let hit = shoot(Vec3::new(0.0, 1.0, 0.0), FWD, &boxes).unwrap();
        assert!(close(hit.distance, 9.7) && hit.owner == 1);
        assert_eq!(
            raycast(Vec3::new(0.0, 1.0, 0.0), FWD, 5.0, SHOOTER, &boxes),
            None
        );
    }

    // AC-9
    #[test]
    fn corrupt_ray_or_hitbox_is_safe() {
        let target = [ball(1, Vec3::new(0.0, 0.0, 10.0), 0.5)];
        let nan = Vec3::new(f32::NAN, 0.0, 1.0);
        assert_eq!(shoot(Vec3::ZERO, nan, &target), None);
        assert_eq!(shoot(Vec3::ZERO, Vec3::ZERO, &target), None);
        // Squared length over- or underflows f32: documented as a miss (safe), not a false hit.
        assert_eq!(shoot(Vec3::ZERO, Vec3::new(0.0, 0.0, 1e30), &target), None);
        assert_eq!(shoot(Vec3::ZERO, Vec3::new(0.0, 0.0, 1e-30), &target), None);
        assert_eq!(
            shoot(Vec3::new(0.0, 0.0, f32::INFINITY), FWD, &target),
            None
        );
        for range in [f32::NAN, f32::INFINITY, -1.0] {
            assert_eq!(raycast(Vec3::ZERO, FWD, range, SHOOTER, &target), None);
        }
        // Corrupt boxes in front are skipped; the valid one behind them is still hit.
        let near = Vec3::new(0.0, 0.0, 5.0);
        let boxes = [
            ball(2, near, f32::NAN),
            ball(2, near, 0.0),
            ball(2, near, -1.0),
            ball(2, near, f32::INFINITY),
            ball(2, Vec3::new(0.0, f32::NAN, 5.0), 0.5),
            Hitbox::capsule(2, Zone::Body, near, Vec3::new(f32::INFINITY, 0.0, 5.0), 0.5),
            target[0],
        ];
        let hit = shoot(Vec3::ZERO, FWD, &boxes).unwrap();
        assert!(close(hit.distance, 9.5) && hit.owner == 1);
    }

    // AC-9: radius 2e19 squares to infinity in f32, which would put every origin "inside". It is skipped.
    #[test]
    fn huge_radius_hitbox_is_skipped() {
        let huge = ball(2, Vec3::new(0.0, 100.0, 0.0), 2e19);
        assert_eq!(shoot(Vec3::ZERO, FWD, &[huge]), None);
        let target = ball(1, Vec3::new(0.0, 0.0, 10.0), 0.5);
        let hit = shoot(Vec3::ZERO, FWD, &[huge, target]).unwrap();
        assert!(close(hit.distance, 9.5) && hit.owner == 1 && hit.index == 1);
    }

    fn with_margin(origin: Vec3, dir: Vec3, range: f32, boxes: &[Hitbox]) -> (Option<Hit>, f32) {
        let (hit, m) = raycast_with_margin(origin, dir, range, SHOOTER, boxes);
        assert_eq!(
            hit,
            raycast(origin, dir, range, SHOOTER, boxes),
            "margin variant changed the hit"
        );
        (hit, m)
    }

    #[test]
    fn raycast_margin_covers_every_deciding_comparison() {
        let o = Vec3::ZERO;
        let target = [ball(1, Vec3::new(0.0, 0.0, 10.0), 0.5)];
        // Dead centre, well within range: nothing near a boundary.
        let (hit, m) = with_margin(o, FWD, 100.0, &target);
        assert_eq!(hit.map(|h| h.distance), Some(9.5));
        assert!(m > 0.2, "centre shot margin {m}");

        // Grazing: the line passes exactly one radius from the centre (miss² == r²).
        let (hit, m) = with_margin(Vec3::new(0.5, 0.0, 0.0), FWD, 100.0, &target);
        assert!(hit.is_some(), "a tangent ray touches the sphere");
        assert_eq!(m, 0.0, "tangent is on the hit/miss boundary");
        // The same graze missing by a hair is flagged too: the miss side counts.
        let past = Vec3::new(f32::from_bits(0.5f32.to_bits() + 1), 0.0, 0.0);
        let (hit, m) = with_margin(past, FWD, 100.0, &target);
        assert_eq!(hit, None);
        assert!(m < 1e-6, "near-miss margin {m}");

        // Range: entered exactly at max_range (inclusive) is on the boundary; beyond it, a miss that is close.
        assert_eq!(with_margin(o, FWD, 9.5, &target).1, 0.0);
        let (hit, m) = with_margin(o, FWD, f32::from_bits(9.5f32.to_bits() - 1), &target);
        assert_eq!(hit, None);
        assert!(m < 1e-6);

        // Nearest-hit choice: two targets entered at nearly the same distance.
        let close_pair = [
            ball(1, Vec3::new(0.0, 0.0, 10.0), 0.5),
            ball(2, Vec3::new(0.0, 0.0, 10.000_01), 0.5),
        ];
        let (hit, m) = with_margin(o, FWD, 100.0, &close_pair);
        assert_eq!(hit.map(|h| h.owner), Some(1));
        assert!(m < 1e-5, "near tie margin {m}");
        // A farther target the ray grazes does not matter: it cannot win.
        let behind = [
            ball(1, Vec3::new(0.0, 0.0, 10.0), 0.5),
            ball(2, Vec3::new(0.5, 0.0, 30.0), 0.5),
        ];
        let (hit, m) = with_margin(o, FWD, 100.0, &behind);
        assert_eq!(hit.map(|h| h.owner), Some(1));
        assert!(m > 0.2, "an irrelevant far graze was counted: {m}");
        // A muzzle well inside two overlapping hitboxes ties at exactly 0: only the inside tests decide it.
        let overlap = [
            ball(1, Vec3::new(0.0, 0.0, 0.1), 0.5),
            ball(1, Vec3::new(0.0, 0.0, 0.2), 0.5),
        ];
        let (hit, m) = with_margin(o, FWD, 100.0, &overlap);
        assert_eq!(hit, shoot(o, FWD, &overlap));
        assert!(m > 0.2, "deep-inside tie margin {m}");

        // The near-parallel guard is a decision too: a ray along a capsule's axis sits on it.
        let pole = [Hitbox::capsule(
            1,
            Zone::Body,
            Vec3::new(0.1, 0.0, 10.0),
            Vec3::new(0.1, 0.0, 12.0),
            0.3,
        )];
        let (hit, m) = with_margin(o, FWD, 100.0, &pole);
        assert!(
            hit.is_some(),
            "the end sphere still catches an axis-parallel ray"
        );
        // Exactly along the axis, qa = 0 is nowhere near the threshold: only the end sphere's graze shows.
        assert!(close(m, 0.08), "axis-parallel margin {m}");
        // Tilted so that qa sits right at the threshold: the guard is on its boundary.
        let tilt = Vec3::new(f32::EPSILON.sqrt(), 0.0, 1.0);
        let (hit, m) = with_margin(o, tilt, 100.0, &pole);
        assert!(hit.is_some());
        assert!(m < 1e-3, "parallel-guard margin {m}");
        // Shooting along a limb at 1°, well clear of the guard, is not flagged (scaled to EPSILON, not 1).
        let limb = [Hitbox::capsule(
            1,
            Zone::Body,
            Vec3::new(0.0, 0.0, 10.0),
            Vec3::new(0.0, 0.0, 100.0),
            0.3,
        )];
        let one_degree = Vec3::new(-0.017_455_065, 0.0, 0.999_847_7);
        let (hit, m) = with_margin(Vec3::new(1.0, 0.0, 0.0), one_degree, 100.0, &limb);
        assert!(hit.is_some_and(|h| h.distance > 30.0), "{hit:?}");
        // What is left is the centred graze, r² − 0 = 0.09 under the floor-1 rule: the guard adds nothing.
        assert!(m > 0.08, "1° side-entry margin {m}");

        // Inside one capsule, a part grazed beyond the entry cannot undercut it: a ray entering the body
        // dead centre while running along the far cap's rim is not fragile.
        let long = [Hitbox::capsule(
            1,
            Zone::Body,
            Vec3::new(0.0, -2.0, 10.0),
            Vec3::new(0.0, 2.0, 10.0),
            0.5,
        )];
        let (hit, m) = with_margin(Vec3::new(0.0, 0.0, 0.0), FWD, 100.0, &long);
        assert_eq!(hit.map(|h| h.distance), Some(9.5));
        assert!(m > 0.2, "body-centre shot margin {m}");
        // But a cap grazed before the body entry decides the entry: flagged.
        let tilted = [Hitbox::capsule(
            1,
            Zone::Body,
            Vec3::new(0.5, 0.0, 5.0),
            Vec3::new(3.0, 0.0, 10.0),
            0.5,
        )];
        let (hit, m) = with_margin(o, FWD, 100.0, &tilted);
        assert!(hit.is_some());
        assert!(m < 1e-6, "near-cap graze margin {m}");

        // A muzzle on a surface, pointing out: a hair inside hits at 0, a hair outside misses. Both flagged.
        let shell = [ball(1, Vec3::ZERO, 0.5)];
        let on = Vec3::new(0.0, 0.0, 0.5);
        let (hit, m) = with_margin(on, FWD, 100.0, &shell);
        assert_eq!(hit.map(|h| h.distance), Some(0.0));
        assert!(m < 1e-6, "muzzle-on-surface margin {m}");
        let out = Vec3::new(0.0, 0.0, f32::from_bits(0.5f32.to_bits() + 1));
        let (hit, m) = with_margin(out, FWD, 100.0, &shell);
        assert_eq!(hit, None);
        assert!(m < 1e-6, "muzzle-just-outside margin {m}");
        // Pointing in is flagged too: the outside path's rounding need not agree with the inside test, and
        // an oblique inward ray from the surface can miss outright (t rounds below 0).
        let back = Vec3::new(0.0, 0.0, -1.0);
        assert!(with_margin(on, back, 100.0, &shell).1 < 1e-6);
        assert!(with_margin(out, back, 100.0, &shell).1 < 1e-6);
        let c = Vec3::new(-0.735_202_43, 1.577_766_5, 5.572_128);
        let oblique = [ball(1, c, 0.446_483_85)];
        let d = Vec3::new(-0.795_688_15, -0.800_595_9, -0.931_919_34);
        let surface = Vec3::new(-0.497_519_37, 1.904_244_8, 5.381_69);
        let (_, m) = with_margin(surface, d, 100.0, &oblique);
        assert!(m < 1e-3, "oblique surface muzzle margin {m}");
        // Two hitboxes "tied" at 0 are decided by their inside tests: one on its boundary is flagged.
        let body_and_head = [
            Hitbox::capsule(1, Zone::Body, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), 0.5),
            Hitbox::sphere(1, Zone::Head, Vec3::new(0.0, 0.8, 0.0), 0.15),
        ];
        let up = Vec3::new(0.0, 1.0, 0.0);
        let (hit, m) = with_margin(Vec3::new(0.0, 0.65, 0.0), up, 100.0, &body_and_head);
        assert_eq!(hit.map(|h| h.distance), Some(0.0));
        assert!(m < 1e-6, "head-boundary tie margin {m}");

        // A graze behind the muzzle cannot change anything.
        let behind_muzzle = [
            ball(1, Vec3::new(0.0, 0.0, 5.5), 0.5),
            ball(
                2,
                Vec3::new(f32::from_bits(0.5f32.to_bits() + 1), 0.0, -30.0),
                0.5,
            ),
        ];
        let (hit, m) = with_margin(o, FWD, 100.0, &behind_muzzle);
        assert_eq!(hit.map(|h| h.owner), Some(1));
        assert!(m > 0.2, "a graze behind the muzzle was counted: {m}");
        // But a part missed by a hair whose flipped entry could land before the winner does count, even
        // though its closest approach is beyond the winner.
        let d = Vec3::new(0.096_372_58, -0.069_270_11, 1.0);
        let nearly = [
            ball(1, d * (10.0 / d.length()), 0.5),
            Hitbox::sphere(
                2,
                Zone::Head,
                Vec3::new(1.282_016_4, -0.653_481_54, 9.397_883),
                0.374_582_56,
            ),
        ];
        let (_, m) = with_margin(o, d, 100.0, &nearly);
        assert!(m < 1e-3, "undercutting graze margin {m}");
        // The bound on that earliest entry is the full radius, not the current near-miss: here one ulp of
        // muzzle moves the head's graze by more than its size and the head (closest approach past the
        // body's entry) becomes the winner.
        let rim = [
            ball(1, Vec3::new(8.0, 0.0, 10.0), 0.5),
            Hitbox::sphere(
                2,
                Zone::Head,
                Vec3::new(
                    f32::from_bits(0x4106_6666),
                    f32::from_bits(0x3e99_999a),
                    f32::from_bits(0x4118_0111),
                ),
                0.5,
            ),
        ];
        let (a, ma) = with_margin(
            Vec3::new(f32::from_bits(0x40ff_ffff), 0.0, 0.0),
            FWD,
            100.0,
            &rim,
        );
        let (b, mb) = with_margin(Vec3::new(8.0, 0.0, 0.0), FWD, 100.0, &rim);
        assert_ne!(
            a.map(|h| h.owner),
            b.map(|h| h.owner),
            "the probe no longer straddles"
        );
        assert!(ma < 1e-3 && mb < 1e-3, "rim margins {ma} {mb}");
        // Nor can a miss by a hair far beyond the winner.
        let past_winner = [
            ball(1, Vec3::new(0.0, 0.0, 5.5), 0.5),
            ball(
                2,
                Vec3::new(f32::from_bits(0.5f32.to_bits() + 1), 0.0, 30.0),
                0.5,
            ),
        ];
        assert!(with_margin(o, FWD, 100.0, &past_winner).1 > 0.2);
        // Steep shot down past a far vertical capsule: the skipped side is metres away, so the guard is moot.
        let standing = [Hitbox::capsule(
            1,
            Zone::Body,
            Vec3::new(70.0, 0.0, 0.0),
            Vec3::new(70.0, 1.8, 0.0),
            0.3,
        )];
        let (hit, m) = with_margin(
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            100.0,
            &standing,
        );
        assert_eq!(hit, None);
        assert!(m > 0.2, "an unreachable parallel guard was counted: {m}");

        // Nearly along a capsule's axis, leaving the side through an end cap while only skimming the end
        // sphere: one ulp of an endpoint turns the hit into a miss, so the skimmed sphere is counted.
        let x = |bits: u32| f32::from_bits(bits);
        let axial = |ax: f32| {
            [Hitbox::capsule(
                1,
                Zone::Limb,
                Vec3::new(ax, -21.838_436, 54.306_02),
                Vec3::new(-78.616_52, -21.547_451, 53.210_148),
                0.397_782_62,
            )]
        };
        let (muzzle, along) = (
            Vec3::new(-21.985_634, -1.595_345_5, -18.724_5),
            Vec3::new(-0.601_081_3, -0.212_336_35, 0.770_463_9),
        );
        let (a, ma) = with_margin(muzzle, along, 150.0, &axial(x(0xc29e_ec52)));
        let (b, mb) = with_margin(muzzle, along, 150.0, &axial(x(0xc29e_ec53)));
        assert_ne!(a.is_some(), b.is_some(), "the probe no longer straddles");
        assert!(ma < 1e-3 && mb < 1e-3, "cap-skim margins {ma} {mb}");

        // A ray tangent to a capsule's infinite cylinder far above its ends cannot become a side entry.
        let standing_body = [Hitbox::capsule(
            1,
            Zone::Body,
            Vec3::new(0.0, 0.2, 10.0),
            Vec3::new(0.0, 1.3, 10.0),
            0.3,
        )];
        let (hit, m) = with_margin(Vec3::new(0.3, 2.5, 0.0), FWD, 100.0, &standing_body);
        assert_eq!(hit, None);
        assert!(
            m > 0.2,
            "a graze beyond the capsule's ends was counted: {m}"
        );

        // A miss far from everything is robust; an invalid ray is the worst case.
        let (hit, m) = with_margin(o, Vec3::new(1.0, 0.0, 0.0), 100.0, &target);
        assert_eq!(hit, None);
        assert!(m > 0.9, "clear miss margin {m}");
        assert_eq!(with_margin(o, Vec3::ZERO, 100.0, &target), (None, 0.0));
        assert_eq!(with_margin(o, FWD, f32::NAN, &target), (None, 0.0));
    }

    // AC-10: rifle falloff 30 -> 15 between 20 m and 60 m (as in weapon.rs); a 40 m hit is the midpoint.
    #[test]
    fn hit_distance_feeds_damage_falloff() {
        let rifle = WeaponSpec {
            rounds_per_minute: 600,
            base_damage: 30.0,
            falloff_start_m: 20.0,
            falloff_end_m: 60.0,
            min_damage_frac: 0.5,
        };
        for (center_z, damage) in [(10.5, 30.0), (40.5, 22.5), (100.5, 15.0)] {
            let target = [ball(1, Vec3::new(0.0, 0.0, center_z), 0.5)];
            let hit = shoot(Vec3::ZERO, FWD, &target).unwrap();
            assert!(close(rifle.damage_at(hit.distance), damage), "{hit:?}");
        }
    }

    fn vec3(range: f32) -> impl Strategy<Value = Vec3> {
        (-range..range, -range..range, -range..range).prop_map(|(x, y, z)| Vec3::new(x, y, z))
    }

    fn unit() -> impl Strategy<Value = Vec3> {
        vec3(1.0)
            .prop_filter("non-degenerate direction", |v| v.length() > 0.1)
            .prop_map(|v| v * (1.0 / v.length()))
    }

    fn any_vec3() -> impl Strategy<Value = Vec3> {
        use proptest::num::f32::ANY;
        (ANY, ANY, ANY).prop_map(|(x, y, z)| Vec3::new(x, y, z))
    }

    fn any_zone() -> impl Strategy<Value = Zone> {
        prop_oneof![Just(Zone::Head), Just(Zone::Body), Just(Zone::Limb)]
    }

    fn capsules(owners: std::ops::Range<PlayerId>) -> impl Strategy<Value = Vec<Hitbox>> {
        let one = (owners, any_zone(), vec3(30.0), vec3(1.0), 0.05f32..1.0)
            .prop_map(|(o, zone, a, axis, r)| Hitbox::capsule(o, zone, a, a + axis, r));
        proptest::collection::vec(one, 0..12)
    }

    /// Distance from `p` to segment `a`–`b`, written independently of the implementation.
    fn segment_distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
        let ab = b - a;
        let l2 = ab.dot(ab);
        let s = if l2 == 0.0 {
            0.0
        } else {
            ((p - a).dot(ab) / l2).clamp(0.0, 1.0)
        };
        (p - (a + ab * s)).length()
    }

    /// The outcome a shot decides: which hitbox, and where (to 1e-3 relative; finer changes are continuous).
    fn same_outcome(a: Option<Hit>, b: Option<Hit>) -> bool {
        match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.index == b.index && relative_margin(a.distance, b.distance) <= 1e-3
            }
            _ => false,
        }
    }

    proptest! {
        // Most random sweeps change nothing or only drift; the boundary cases this test needs are a minority.
        #![proptest_config(ProptestConfig { max_global_rejects: 1_000_000, ..ProptestConfig::default() })]
        // AC-7, the margin's defining property: sweep the muzzle sideways, bisect (on the f32 bit pattern) to
        // two adjacent muzzles one ulp apart whose shots disagree, and both must report a margin below the
        // flagging floor. A false negative here is a boundary a replay could silently cross.
        #[test]
        fn adjacent_muzzles_that_disagree_both_report_a_tiny_margin(
            base in vec3(3.0),
            dir in unit(),
            near in proptest::collection::vec(
                // (owner, zone, depth, sideways, off-plane, axis, radius)
                (
                    1..4 as PlayerId, any_zone(), 0.0f32..40.0, -2.5f32..2.5, -0.6f32..0.6, vec3(1.5),
                    0.05f32..0.8,
                ),
                1..5,
            ),
            range in 5.0f32..60.0,
        ) {
            // A sideways axis `p` and the third axis `q`, both perpendicular to the ray.
            let pick = if dir.x.abs() < 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) };
            let p = { let v = pick - dir * pick.dot(dir); v * (1.0 / v.length()) };
            let q = Vec3::new(
                dir.y * p.z - dir.z * p.y,
                dir.z * p.x - dir.x * p.z,
                dir.x * p.y - dir.y * p.x,
            );
            // Hitboxes in the band the muzzle sweeps (x from 1 to 6 along p), so shots change across it.
            let boxes: Vec<Hitbox> = near
                .iter()
                .map(|&(owner, zone, depth, side, up, axis, r)| {
                    let a = base + p * (3.5 + side) + q * up + dir * depth;
                    Hitbox::capsule(owner, zone, a, a + axis, r)
                })
                .collect();
            let shot = |x: f32| raycast_with_margin(base + p * x, dir, range, SHOOTER, &boxes);
            // Positive x only, so the integer order of the bit patterns is the numeric order. Sample the
            // sweep and bisect inside the first stretch whose ends disagree.
            let samples: Vec<u32> = (0..=20).map(|i| (1.0 + 0.25 * i as f32).to_bits()).collect();
            let stretch = samples
                .windows(2)
                .find(|w| !same_outcome(shot(f32::from_bits(w[0])).0, shot(f32::from_bits(w[1])).0));
            prop_assume!(stretch.is_some());
            let (mut lo, mut hi) = stretch.map(|w| (w[0], w[1])).unwrap_or_default();
            let start = shot(f32::from_bits(lo)).0;
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                if same_outcome(shot(f32::from_bits(mid)).0, start) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let (a, ma) = shot(f32::from_bits(lo));
            let (b, mb) = shot(f32::from_bits(hi));
            // A distance that drifts across the stretch ends the bisection on two near-equal shots: no jump.
            prop_assume!(!same_outcome(a, b));
            prop_assert!(ma < 1e-3 && mb < 1e-3, "{a:?} m={ma} | {b:?} m={mb}");
        }

        // AC-7, near-axial capsules: a ray a few degrees off a capsule's axis, closing on it, reaches the
        // radius just as it passes the capsule's end while moving outward along the axis. Just inside the
        // end it enters the side; just past it, it only skims the end sphere and misses — the side's length
        // clip is discontinuous there. Bisect the end's axial position; both sides must be flagged.
        #[test]
        fn a_near_axial_capsule_flip_is_flagged(
            base in vec3(3.0),
            dir in unit(),
            depth in 2.0f32..90.0,
            length in 0.3f32..1.8,
            r in 0.1f32..0.4,
            // Log-uniform from 2e-4 to 0.1 rad: the discontinuity concentrates at small angles.
            log_angle in (2e-4f32).ln()..(0.1f32).ln(),
        ) {
            let pick = if dir.x.abs() < 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) };
            let p = { let v = pick - dir * pick.dot(dir); v * (1.0 / v.length()) };
            let angle = log_angle.exp();
            let axis = { let v = dir + p * angle; v * (1.0 / v.length()) };
            // Relative to the axis the ray drifts toward −p, so put the axis line r to the −p side of the
            // point where the ray crosses the radius.
            let n = { let v = p - axis * p.dot(axis); v * (1.0 / v.length()) };
            let rim = base + dir * depth - n * r;
            let scene = |u: f32| {
                let b = rim + axis * (u - 1.0);
                [Hitbox::capsule(1, Zone::Limb, b - axis * length, b, r)]
            };
            let shot = |u: f32| raycast_with_margin(base, dir, 100.0, SHOOTER, &scene(u));
            let (mut lo, mut hi) = (0.95f32.to_bits(), 1.05f32.to_bits());
            let start = shot(f32::from_bits(lo)).0;
            prop_assume!(!same_outcome(start, shot(f32::from_bits(hi)).0));
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                if same_outcome(shot(f32::from_bits(mid)).0, start) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let (a, ma) = shot(f32::from_bits(lo));
            let (b, mb) = shot(f32::from_bits(hi));
            prop_assume!(!same_outcome(a, b));
            prop_assert!(ma < 1e-3 && mb < 1e-3, "{a:?} m={ma} | {b:?} m={mb}");
        }

        // AC-7, near ties: a second hitbox whose closest approach sits within millimetres of the first one's
        // entry point, so a grazing entry into it competes with that entry. Bisect its
        // sideways offset (hitbox geometry, not the muzzle) to the ulp where its graze flips; if the shot
        // changes there, both sides must be flagged. This is where a winner can switch on one ulp.
        #[test]
        fn a_rim_flip_that_changes_the_winner_is_flagged(
            base in vec3(3.0),
            dir in unit(),
            depth in 2.0f32..80.0,
            r1 in 0.15f32..0.4,
            r2 in 0.1f32..0.4,
            behind in -0.003f32..0.003,
            capsule in any::<bool>(),
        ) {
            let pick = if dir.x.abs() < 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) };
            let p = { let v = pick - dir * pick.dot(dir); v * (1.0 / v.length()) };
            let first = Hitbox::sphere(1, Zone::Body, base + dir * depth, r1);
            let entry = depth - r1;
            let scene = |x: f32| {
                let c = base + dir * (entry + behind) + p * x;
                let second = if capsule {
                    // A short capsule across the ray's plane, so its side is what grazes.
                    let q = Vec3::new(
                        dir.y * p.z - dir.z * p.y,
                        dir.z * p.x - dir.x * p.z,
                        dir.x * p.y - dir.y * p.x,
                    );
                    Hitbox::capsule(2, Zone::Head, c - q * 0.2, c + q * 0.2, r2)
                } else {
                    Hitbox::sphere(2, Zone::Head, c, r2)
                };
                [first, second]
            };
            let shot = |x: f32| raycast_with_margin(base, dir, 100.0, SHOOTER, &scene(x));
            let (mut lo, mut hi) = ((r2 * 0.98).to_bits(), (r2 * 1.02).to_bits());
            let start = shot(f32::from_bits(lo)).0;
            prop_assume!(!same_outcome(start, shot(f32::from_bits(hi)).0));
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                if same_outcome(shot(f32::from_bits(mid)).0, start) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let (a, ma) = shot(f32::from_bits(lo));
            let (b, mb) = shot(f32::from_bits(hi));
            prop_assume!(!same_outcome(a, b));
            prop_assert!(ma < 1e-3 && mb < 1e-3, "{a:?} m={ma} | {b:?} m={mb}");
        }
    }

    proptest! {
        // AC-7: if every point of the segment is behind the origin (relative to the ray) and the origin is
        // outside the capsule, the distance to every segment point only grows along the ray: a miss.
        #[test]
        fn ray_pointing_away_misses(origin in vec3(100.0), dir in unit(), va in vec3(50.0), vb in vec3(50.0), r in 0.01f32..5.0) {
            let behind = |v: Vec3| if v.dot(dir) > 0.0 { v - dir * (2.0 * v.dot(dir)) } else { v };
            let (a, b) = (origin + behind(va), origin + behind(vb));
            prop_assume!(segment_distance(origin, a, b) > r + 1e-3);
            let boxes = [Hitbox::capsule(1, Zone::Body, a, b, r)];
            prop_assert_eq!(raycast(origin, dir, 1e4, SHOOTER, &boxes), None);
        }

        // AC-7: spheres centred on the ray at depth s_i with radius r_i are entered at s_i - r_i; the hit is
        // the minimum, whatever the slice order.
        #[test]
        fn nearest_hit_ordering(
            origin in vec3(100.0),
            dir in unit(),
            spheres in proptest::collection::vec((2.0f32..200.0, 0.05f32..1.0, SHOOTER + 1..100, any_zone()), 1..8),
        ) {
            let boxes: Vec<Hitbox> = spheres.iter()
                .map(|&(s, r, owner, zone)| Hitbox::sphere(owner, zone, origin + dir * s, r))
                .collect();
            let expected = spheres.iter().map(|&(s, r, _, _)| s - r).fold(f32::INFINITY, f32::min);
            let hit = raycast(origin, dir, 1e4, SHOOTER, &boxes).expect("on-axis spheres must be hit");
            prop_assert!((hit.distance - expected).abs() < 1e-3, "{} vs {expected}", hit.distance);
            // The reported owner/zone belong to a sphere whose entry is the minimum.
            let (s, r, owner, zone) = spheres[hit.index];
            prop_assert!((s - r - expected).abs() < 1e-3 && owner == hit.owner && zone == hit.zone, "index {} wrong", hit.index);
            let mut reversed = boxes.clone();
            reversed.reverse();
            let again = raycast(origin, dir, 1e4, SHOOTER, &reversed).unwrap();
            prop_assert!((again.distance - hit.distance).abs() < 1e-3);
            // Nothing in front of the nearest sphere: a range just short of it misses.
            prop_assert_eq!(raycast(origin, dir, expected - 1e-2, SHOOTER, &boxes), None);
        }

        // AC-8: removing the shooter's boxes changes nothing, and the shooter is never reported.
        #[test]
        fn own_hitboxes_never_hit(origin in vec3(30.0), dir in unit(), boxes in capsules(SHOOTER - 2..SHOOTER + 2)) {
            let mut with_own = boxes.clone();
            // Always include an own box that encloses the muzzle.
            with_own.push(Hitbox::sphere(SHOOTER, Zone::Body, origin, 0.5));
            let others: Vec<Hitbox> = boxes.iter().copied().filter(|h| h.owner != SHOOTER).collect();
            // Indices differ between the two slices, so compare what was hit.
            let what = |h: Option<Hit>| h.map(|h| (h.distance, h.zone, h.owner));
            let hit = raycast(origin, dir, 100.0, SHOOTER, &with_own);
            prop_assert_eq!(what(hit), what(raycast(origin, dir, 100.0, SHOOTER, &others)));
            if let Some(h) = hit {
                prop_assert_ne!(h.owner, SHOOTER);
                prop_assert_eq!((with_own[h.index].owner, with_own[h.index].zone), (h.owner, h.zone));
            }
        }

        // AC-9
        #[test]
        fn arbitrary_floats_never_panic(
            origin in any_vec3(),
            dir in any_vec3(),
            range in proptest::num::f32::ANY,
            raw in proptest::collection::vec((any_vec3(), any_vec3(), proptest::num::f32::ANY, 0u32..3), 0..4),
        ) {
            let boxes: Vec<Hitbox> = raw.into_iter().map(|(a, b, r, o)| Hitbox::capsule(o, Zone::Body, a, b, r)).collect();
            if let Some(hit) = raycast(origin, dir, range, 0, &boxes) {
                prop_assert!(hit.distance.is_finite() && hit.distance >= 0.0 && hit.distance <= range, "{hit:?}");
                prop_assert!(hit.owner != 0 && boxes[hit.index].owner == hit.owner);
            }
        }
    }
}

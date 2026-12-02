//! Hitscan: a shot is a ray tested against player hitboxes; the nearest hit wins.
//!
//! The server decides hits (AGENTS.md §6.2). Hitbox positions come from the caller: animation poses and lag
//! compensation (rewinding hitboxes to the shooter's view tick) live in strike-game / strike-net. World
//! geometry occlusion is the engine's job too. Damage is `WeaponSpec::damage_at(hit.distance)`.

use crate::{PlayerId, Vec3};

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
    let len = direction.length();
    let ray_ok = origin.is_finite()
        && len.is_finite()
        && len > 0.0
        && max_range.is_finite()
        && max_range >= 0.0;
    if !ray_ok {
        return None;
    }
    let dir = direction * (1.0 / len);
    let mut best: Option<Hit> = None;
    for (index, hitbox) in hitboxes.iter().enumerate() {
        if hitbox.owner == shooter {
            continue;
        }
        let Some(t) = entry_distance(origin, dir, hitbox) else {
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

/// Distance along the unit ray `dir` at which it enters `hitbox`, if it does.
fn entry_distance(origin: Vec3, dir: Vec3, hitbox: &Hitbox) -> Option<f32> {
    let (a, r) = (hitbox.a, hitbox.radius);
    // A radius whose square overflows (e.g. 2e19) would make every ray start "inside": skip it.
    if !(a.is_finite() && hitbox.b.is_finite() && r > 0.0 && (r * r).is_finite()) {
        return None;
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
    if to_axis.dot(to_axis) <= r * r {
        return Some(0.0);
    }

    // From outside, the capsule (union of two end spheres and the cylinder between them) is entered at the
    // earliest entry into any of the three.
    let cylinder = if len2 > 0.0 {
        cylinder_entry(origin, dir, a, axis, len2, r)
    } else {
        None
    };
    [
        sphere_entry(origin, dir, a, r),
        sphere_entry(origin, dir, hitbox.b, r),
        cylinder,
    ]
    .into_iter()
    .flatten()
    .reduce(f32::min)
}

/// Entry into a sphere the origin is outside of. The discriminant is computed from the perpendicular miss
/// distance, not as `b² - c`, which loses all precision for small heads at long range in f32.
fn sphere_entry(origin: Vec3, dir: Vec3, center: Vec3, r: f32) -> Option<f32> {
    let oc = origin - center;
    let t_closest = -oc.dot(dir);
    let miss = oc + dir * t_closest;
    let h = r * r - miss.dot(miss);
    // A miss (h < 0) or NaN makes the sqrt NaN, which fails the `t >= 0` test.
    let t = t_closest - h.sqrt();
    (t >= 0.0).then_some(t)
}

/// Entry through the side of the finite cylinder from `a` along `axis` (squared length `len2`).
///
/// ponytail: rays within ~0.02° of the axis skip the side (sub-millimetre error on a 2 m capsule); the end
/// spheres still catch them.
fn cylinder_entry(origin: Vec3, dir: Vec3, a: Vec3, axis: Vec3, len2: f32, r: f32) -> Option<f32> {
    // Project out the axial component and solve the 2D circle problem in the perpendicular plane.
    let oa = origin - a;
    let d_perp = dir - axis * (dir.dot(axis) / len2);
    let o_perp = oa - axis * (oa.dot(axis) / len2);
    let qa = d_perp.dot(d_perp);
    if qa <= f32::EPSILON {
        return None;
    }
    let t_closest = -o_perp.dot(d_perp) / qa;
    let miss = o_perp + d_perp * t_closest;
    let h = r * r - miss.dot(miss);
    let t = t_closest - (h / qa).sqrt(); // NaN on a miss, rejected below
    let along = (oa + dir * t).dot(axis);
    (t >= 0.0 && (0.0..=len2).contains(&along)).then_some(t)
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

//! Presentation: FP/TP cameras, animation, VFX, audio, HUD, menus, settings UI.
//!
//! M0: a lit test scene plus a version overlay, shared by `apps/desktop` and `apps/mobile`.

use bevy::prelude::*;
pub use strike_game::Versions;

/// Spawns the M0 test scene (ground, cube, sphere, light, camera) and the version overlay.
pub struct TestScenePlugin;

impl Plugin for TestScenePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_test_scene);
    }
}

fn setup_test_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(8.0, 8.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.25, 0.3, 0.25))),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::default())),
        MeshMaterial3d(materials.add(Color::srgb(0.55, 0.45, 0.35))),
        Transform::from_xyz(0.0, 0.5, 0.0),
    ));
    commands.spawn((
        Mesh3d(
            meshes.add(
                Sphere::new(0.5)
                    .mesh()
                    .ico(4)
                    .expect("ico subdivisions in range"),
            ),
        ),
        MeshMaterial3d(materials.add(Color::srgb(0.2, 0.4, 0.8))),
        Transform::from_xyz(1.5, 0.5, 1.0),
    ));
    commands.spawn((
        PointLight {
            intensity: 1_000_000.0,
            // Shadows make some Android devices segfault (bevyengine/bevy#8214), per Bevy's mobile example.
            #[cfg(not(target_os = "android"))]
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 8.0, 4.0),
    ));
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(-3.0, 3.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
        // MSAA makes some Android devices panic (bevyengine/bevy#8229), per Bevy's mobile example.
        #[cfg(target_os = "android")]
        Msaa::Off,
    ));
    commands.spawn((
        // ASCII only: Bevy's default font (FiraMono subset) has no em dash.
        Text::new(format!("Project Strike - {}", Versions::CURRENT)),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            ..default()
        },
    ));
}

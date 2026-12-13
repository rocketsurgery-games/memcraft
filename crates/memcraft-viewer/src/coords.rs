//! F3 shows where the camera is, so a spot can be found in the viewer and
//! named elsewhere (an export region, a bug report). The readout gives the
//! camera's block, chunk and compass facing, the block in the crosshair, and
//! a `cam=` value that puts the camera back exactly here (see `debug_view`).

use bevy::prelude::*;

use crate::catalog;
use crate::targeting::Target;
use crate::world::WorldMap;

/// The key that shows and hides the readout, as in Minecraft.
const TOGGLE: KeyCode = KeyCode::F3;

#[derive(Component)]
struct Readout;

pub struct CoordsPlugin;

impl Plugin for CoordsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn).add_systems(Update, (toggle, update).chain());
    }
}

fn spawn(mut commands: Commands) {
    commands.spawn((
        Readout,
        Text::new(""),
        TextFont { font_size: FontSize::Px(14.0), ..default() },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            top: px(28),
            left: px(10),
            padding: UiRect::axes(px(6), px(4)),
            ..default()
        },
    ));
}

/// F3 works with the menu up too, so the `cam=` value can be copied by eye.
fn toggle(keys: Res<ButtonInput<KeyCode>>, mut readout: Single<&mut Node, With<Readout>>) {
    if keys.just_pressed(TOGGLE) {
        readout.display = if readout.display == Display::None { Display::Flex } else { Display::None };
    }
}

fn update(
    camera: Single<&Transform, With<Camera3d>>,
    target: Res<Target>,
    map: Res<WorldMap>,
    mut readout: Single<(&Node, &mut Text), With<Readout>>,
) {
    let (node, text) = &mut *readout;
    if node.display == Display::None {
        return;
    }
    let aimed = target.0.map(|hit| {
        let b = hit.block;
        let (id, data) = map.block(b.x, b.y, b.z);
        (b, id, data)
    });
    let new = describe(*camera, aimed);
    if text.0 != new {
        text.0 = new;
    }
}

/// Minecraft's facing for a view direction, in degrees: yaw 0 looks toward
/// +z and turns toward -x, positive pitch looks down (as `debug_view` takes it).
fn yaw_pitch(forward: Vec3) -> (f32, f32) {
    let yaw = (-forward.x).atan2(forward.z).to_degrees().rem_euclid(360.0);
    let pitch = (-forward.y).clamp(-1.0, 1.0).asin().to_degrees();
    (yaw, pitch)
}

/// The compass direction nearest a Minecraft yaw: +z is south, -x west.
fn compass(yaw: f32) -> &'static str {
    ["south (+z)", "west (-x)", "north (-z)", "east (+x)"][((yaw + 45.0).rem_euclid(360.0) / 90.0) as usize % 4]
}

/// The readout's text for a camera, and the block it aims at if any.
fn describe(camera: &Transform, aimed: Option<(IVec3, u8, u8)>) -> String {
    let eye = camera.translation;
    let cell = eye.floor().as_ivec3();
    let (yaw, pitch) = yaw_pitch(*camera.forward());
    let mut s = format!(
        "block {} {} {}   chunk {} {}   facing {}\n",
        cell.x,
        cell.y,
        cell.z,
        cell.x.div_euclid(16),
        cell.z.div_euclid(16),
        compass(yaw),
    );
    s += &match aimed {
        Some((b, id, data)) => {
            let name = catalog::nearest(id, data).map_or("?", |e| e.name);
            format!("looking at {} {} {}: {name} ({id}:{data})\n", b.x, b.y, b.z)
        }
        None => "looking at nothing in reach\n".into(),
    };
    s += &format!("cam={:.1},{:.1},{:.1},{:.0},{:.0}", eye.x, eye.y, eye.z, yaw, pitch);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::debug_view::view;

    #[test]
    fn the_facing_reads_back_as_debug_view_takes_it() {
        for (yaw, pitch) in [(0.0, 30.0), (90.0, -10.0), (200.0, 0.0), (315.0, 60.0)] {
            let (y, p) = yaw_pitch(*view(Vec3::ZERO, yaw, pitch).forward());
            assert!((y - yaw).abs() < 0.01 && (p - pitch).abs() < 0.01, "{yaw},{pitch} read as {y},{p}");
        }
    }

    #[test]
    fn the_compass_names_the_nearest_axis() {
        assert_eq!(compass(0.0), "south (+z)");
        assert_eq!(compass(44.0), "south (+z)");
        assert_eq!(compass(90.0), "west (-x)");
        assert_eq!(compass(180.0), "north (-z)");
        assert_eq!(compass(270.0), "east (+x)");
        assert_eq!(compass(350.0), "south (+z)");
    }

    #[test]
    fn the_readout_gives_block_chunk_target_and_a_cam_value() {
        let text = describe(&view(Vec3::new(-0.5, 70.2, 33.9), 180.0, 30.0), Some((IVec3::new(-1, 68, 30), 2, 0)));
        assert_eq!(
            text,
            "block -1 70 33   chunk -1 2   facing north (-z)\n\
             looking at -1 68 30: Grass Block (2:0)\n\
             cam=-0.5,70.2,33.9,180,30"
        );
        assert!(describe(&Transform::IDENTITY, None).contains("looking at nothing"));
    }
}

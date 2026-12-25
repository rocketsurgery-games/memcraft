//! Touch controls for phones and tablets, after Minecraft Pocket Edition's:
//! drag anywhere on the scene to look around, tap to use (or place against)
//! the block in the crosshair, touch and hold still to break it (again every
//! [`REPEAT_SECS`] while held), a D-pad to move, buttons to jump (walking) or
//! go up and down (flying) and to switch between the two, "..." after the
//! hotbar for the block picker, and "||" for the menu. Tapping a hotbar slot
//! selects it.
//!
//! The on-screen controls appear once the screen has been touched
//! ([`TouchMode`]), and only while the game is being played: the pointer is
//! "locked" (a touch screen has no pointer to lock, but the state means the
//! same, see `controls`) and no dialog is up. Each control stands for a key,
//! and holding it holds that key in `ButtonInput<KeyCode>`, so moving,
//! jumping, F, B and Esc behave exactly as from a keyboard. Taps and holds on
//! the scene go into [`WorldMouse`] as the place and break buttons.
//!
//! Every finger is followed by itself (Bevy's UI focus follows only the
//! first), so one thumb can hold the D-pad while the other looks around.
//! [`Gestures`] is that bookkeeping, pure so it can be tested without an app;
//! [`track_touches`] feeds it Bevy's touches and applies what it decides.

use std::collections::HashMap;
use std::f32::consts::PI;

use bevy::input::touch::Touches;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::window::{CursorOptions, PrimaryWindow};

pub use crate::controls::TouchMode;
use crate::controls::{is_locked, track_world_mouse, Controller, Modal, Mode, WorldMouse, BREAK_BUTTON, PLACE_BUTTON};
use crate::hotbar::Hotbar;

/// How far (logical pixels) a finger may stray and still tap or hold.
const SLOP: f32 = 10.0;
/// How long a still finger is held before it breaks the block.
const HOLD_SECS: f32 = 0.45;
/// And then how often it breaks the next one, while still held.
pub const REPEAT_SECS: f32 = 0.3;
/// Radians of turn per logical pixel of drag: a swipe across a phone held
/// sideways turns the view about half way round.
const TURN_PER_PX: f32 = 0.25 * PI / 180.0;

/// What touching a node does: hold a key while the finger is on it, or
/// select a hotbar slot.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum TouchTarget {
    Key(KeyCode),
    Slot(usize),
}

/// A node shown only in [`TouchMode`] while playing, and, if a mode is given,
/// only while moving in that mode.
#[derive(Component)]
pub struct TouchOnly(pub Option<Mode>);

/// The Fly/Walk button's label: what pressing it switches to.
#[derive(Component)]
struct ModeLabel;

/// The D-pad and the side buttons, in the bottom corners: beside the hotbar
/// on a wide screen, above it on an upright phone, where it spans the width.
#[derive(Component)]
struct Corner;

/// How far up from the bottom the corner controls sit, for a window of this
/// size: above the hotbar (its slots, and the item name over them) when the
/// window is taller than wide.
fn corner_bottom(size: Vec2) -> f32 {
    if size.y > size.x { 12.0 + crate::hotbar::fitted_slot(size.x).0 + 6.0 + 20.0 + 12.0 } else { 18.0 }
}

pub struct TouchPlugin;

impl Plugin for TouchPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TouchMode>()
            .add_systems(Startup, spawn_controls)
            // After the input systems and `track_world_mouse` (which clears
            // `WorldMouse`), before anything in `Update` reads the keys.
            .add_systems(PreUpdate, track_touches.after(InputSystems).after(track_world_mouse))
            .add_systems(Update, show_controls);
    }
}

/// What one finger did in one frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    /// It touched down here.
    Down,
    /// It is still down, here.
    Held,
    /// It lifted here.
    Up,
    /// The system took it away (it does nothing on the way out).
    Cancel,
}

/// What the fingers asked for in one frame.
#[derive(Default, Debug, PartialEq)]
pub struct Frame {
    /// Logical pixels to turn the view by.
    pub turn: Vec2,
    /// Keys under a finger that stays down.
    pub held: Vec<KeyCode>,
    /// Keys touched this frame: pressed even if the finger has already lifted.
    pub tapped: Vec<KeyCode>,
    pub slot: Option<usize>,
    pub place: bool,
    pub break_block: bool,
}

#[derive(Clone, Copy, Debug)]
enum Role {
    /// Not ours: it began on the menu or a dialog, or the game stopped.
    Ignored,
    /// On a control: the key under it now (it may slide between D-pad keys).
    Control(Option<KeyCode>),
    /// On the scene.
    Look { start: Vec2, last: Vec2, moved: bool, next_break: f32, broke: bool },
}

/// Each finger's part, by touch id.
#[derive(Default)]
pub struct Gestures(HashMap<u64, Role>);

impl Gestures {
    /// Takes one frame of touches at time `now` (seconds), `playing` if the
    /// game is (the menu and dialogs are down), and `hit` naming the control
    /// at a point, and says what they amount to. Per touch, the events come
    /// in order: a quick tap can be `Down` then `Up` in one frame.
    pub fn frame(&mut self, now: f32, playing: bool, events: &[(u64, Phase, Vec2)], hit: impl Fn(Vec2) -> Option<TouchTarget>) -> Frame {
        let mut out = Frame::default();
        if !playing {
            self.0.values_mut().for_each(|role| *role = Role::Ignored);
        }
        for &(id, phase, pos) in events {
            if phase == Phase::Down {
                let role = match hit(pos) {
                    // A slot can be chosen whenever the hotbar shows (under
                    // the picker, say), the rest only in the game.
                    Some(TouchTarget::Slot(i)) => {
                        out.slot = Some(i);
                        Role::Ignored
                    }
                    Some(TouchTarget::Key(key)) if playing => {
                        out.tapped.push(key);
                        Role::Control(Some(key))
                    }
                    None if playing => Role::Look { start: pos, last: pos, moved: false, next_break: now + HOLD_SECS, broke: false },
                    _ => Role::Ignored,
                };
                self.0.insert(id, role);
                continue;
            }
            let Some(role) = self.0.get_mut(&id) else { continue };
            match role {
                Role::Ignored => {}
                Role::Control(key) => *key = hit(pos).and_then(|t| if let TouchTarget::Key(k) = t { Some(k) } else { None }),
                Role::Look { start, last, moved, .. } => {
                    out.turn += pos - *last;
                    *last = pos;
                    *moved |= pos.distance(*start) > SLOP;
                }
            }
            // A finger that lifts still on its spot, before it broke
            // anything, taps; one the system cancels does nothing.
            if matches!(phase, Phase::Up | Phase::Cancel)
                && let Some(Role::Look { moved: false, broke: false, .. }) = self.0.remove(&id)
            {
                out.place |= phase == Phase::Up;
            }
        }
        for role in self.0.values_mut() {
            match role {
                Role::Control(Some(key)) if !out.held.contains(key) => out.held.push(*key),
                Role::Look { moved: false, next_break, broke, .. } if now >= *next_break => {
                    out.break_block = true;
                    *broke = true;
                    *next_break = now + REPEAT_SECS;
                }
                _ => {}
            }
        }
        out
    }
}

/// This frame's touches as [`Gestures`] takes them.
fn events(touches: &Touches) -> Vec<(u64, Phase, Vec2)> {
    let mut events: Vec<(u64, Phase, Vec2)> = touches.iter_just_pressed().map(|t| (t.id(), Phase::Down, t.position())).collect();
    events.extend(touches.iter().filter(|t| !touches.just_pressed(t.id())).map(|t| (t.id(), Phase::Held, t.position())));
    events.extend(touches.iter_just_released().map(|t| (t.id(), Phase::Up, t.position())));
    events.extend(touches.iter_just_canceled().map(|t| (t.id(), Phase::Cancel, t.position())));
    events
}

/// Feeds the touches to [`Gestures`] and does what they add up to.
#[allow(clippy::too_many_arguments)]
pub fn track_touches(
    touches: Res<Touches>,
    time: Res<Time<Real>>,
    window: Single<(&Window, &CursorOptions), With<PrimaryWindow>>,
    modal: Res<Modal>,
    targets: Query<(&TouchTarget, &ComputedNode, &UiGlobalTransform)>,
    mut gestures: Local<Gestures>,
    mut pressed_by_touch: Local<Vec<KeyCode>>,
    mut mode: ResMut<TouchMode>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut world_mouse: ResMut<WorldMouse>,
    mut hotbar: ResMut<Hotbar>,
    mut camera: Single<(&mut Transform, &mut Controller)>,
) {
    if touches.any_just_pressed() {
        mode.0 = true;
    }
    if !mode.0 {
        return;
    }
    let (window, cursor) = *window;
    let playing = is_locked(cursor) && !modal.0;
    // Touches are in logical pixels, the UI's layout in physical ones.
    let scale = window.scale_factor();
    let hit = |at: Vec2| targets.iter().find(|(_, node, transform)| node.contains_point(**transform, at * scale)).map(|(t, _, _)| *t);
    let frame = gestures.frame(time.elapsed_secs(), playing, &events(&touches), hit);

    // Hold what is held, let go of what no finger holds any more, and press
    // a quick tap's key for one frame, so it is seen as pressed.
    for key in pressed_by_touch.iter().filter(|k| !frame.held.contains(k)) {
        keys.release(*key);
    }
    for key in frame.held.iter().filter(|k| !pressed_by_touch.contains(k)) {
        keys.press(*key);
    }
    for key in frame.tapped.iter().filter(|k| !frame.held.contains(k)) {
        keys.press(*key);
        keys.release(*key);
    }
    *pressed_by_touch = frame.held;

    if let Some(slot) = frame.slot {
        hotbar.selected = slot;
    }
    for (wanted, button) in [(frame.place, PLACE_BUTTON), (frame.break_block, BREAK_BUTTON)] {
        if wanted {
            world_mouse.0.press(button);
            world_mouse.0.release(button);
        }
    }
    if frame.turn != Vec2::ZERO {
        let (transform, controller) = &mut *camera;
        let pixels = frame.turn * (TURN_PER_PX / controller.sensitivity);
        controller.turn(pixels);
        transform.rotation = controller.rotation();
    }
}

const BUTTON: f32 = 56.0;
const GAP: f32 = 6.0;
const FILL: Color = Color::srgba(0.1, 0.1, 0.1, 0.45);
const EDGE: Color = Color::srgba(1.0, 1.0, 1.0, 0.5);

/// A round-cornered button `size` pixels square standing for `target`, with
/// a label.
pub fn control(target: TouchTarget, only: Option<Mode>, label: &str, size: f32) -> impl Bundle {
    (
        target,
        TouchOnly(only),
        Node {
            width: px(size),
            height: px(size),
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::all(px(10)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(FILL),
        BorderColor::all(EDGE),
        children![(Text::new(label), TextFont { font_size: FontSize::Px(20.0), ..default() }, TextColor(Color::WHITE))],
    )
}

fn spawn_controls(mut commands: Commands) {
    let corner = |left: Option<f32>, right: Option<f32>| Node {
        position_type: PositionType::Absolute,
        left: left.map_or(Val::Auto, px),
        right: right.map_or(Val::Auto, px),
        bottom: px(18),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: px(GAP),
        ..default()
    };
    let row = || Node { column_gap: px(GAP), ..default() };
    let gap = || Node { width: px(BUTTON), height: px(BUTTON), ..default() };
    // The D-pad.
    commands.spawn((corner(Some(18.0), None), Corner, GlobalZIndex(5))).with_children(|pad| {
        pad.spawn(control(TouchTarget::Key(KeyCode::KeyW), None, "^", BUTTON));
        pad.spawn(row()).with_children(|r| {
            r.spawn(control(TouchTarget::Key(KeyCode::KeyA), None, "<", BUTTON));
            r.spawn(gap());
            r.spawn(control(TouchTarget::Key(KeyCode::KeyD), None, ">", BUTTON));
        });
        pad.spawn(control(TouchTarget::Key(KeyCode::KeyS), None, "v", BUTTON));
    });
    // Jump or up and down, and the switch between walking and flying (its
    // label is the mode it switches to).
    commands.spawn((corner(None, Some(18.0)), Corner, GlobalZIndex(5))).with_children(|side| {
        side.spawn(control(TouchTarget::Key(KeyCode::KeyE), Some(Mode::Fly), "Up", BUTTON));
        side.spawn(control(TouchTarget::Key(KeyCode::KeyQ), Some(Mode::Fly), "Down", BUTTON));
        side.spawn(control(TouchTarget::Key(KeyCode::Space), Some(Mode::Walk), "Jump", BUTTON));
        side.spawn(control(TouchTarget::Key(KeyCode::KeyF), None, "", BUTTON)).with_children(|button| {
            button.spawn((ModeLabel, Text::new(""), TextFont { font_size: FontSize::Px(16.0), ..default() }, TextColor(Color::WHITE)));
        });
    });
    // The menu (Esc).
    commands
        .spawn((Node { position_type: PositionType::Absolute, top: px(8), right: px(8), ..default() }, GlobalZIndex(5)))
        .with_child(control(TouchTarget::Key(KeyCode::Escape), None, "||", 44.0));
}

/// Shows the controls in [`TouchMode`] while playing, each in its movement
/// mode, and names the mode the Fly/Walk button switches to.
#[allow(clippy::type_complexity)]
fn show_controls(
    mode: Res<TouchMode>,
    window: Single<(Ref<Window>, &CursorOptions), With<PrimaryWindow>>,
    modal: Res<Modal>,
    controller: Single<&Controller>,
    mut nodes: Query<(&TouchOnly, &mut Node), Without<Corner>>,
    mut corners: Query<&mut Node, With<Corner>>,
    mut label: Query<&mut Text, With<ModeLabel>>,
) {
    let (window, cursor) = &*window;
    if window.is_changed() {
        let bottom = px(corner_bottom(window.size()));
        corners.iter_mut().for_each(|mut node| node.bottom = bottom);
    }
    let playing = mode.0 && is_locked(cursor) && !modal.0;
    for (TouchOnly(only), mut node) in &mut nodes {
        let display = if playing && only.is_none_or(|m| m == controller.mode) { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    let name = if controller.mode == Mode::Fly { "Walk" } else { "Fly" };
    for mut text in &mut label {
        if text.0 != name {
            text.0 = name.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A screen with a key control at x 0..50 and a slot at x 100..150.
    fn hit(at: Vec2) -> Option<TouchTarget> {
        match at.x {
            x if x < 50.0 => Some(TouchTarget::Key(KeyCode::KeyW)),
            x if (100.0..150.0).contains(&x) => Some(TouchTarget::Slot(3)),
            _ => None,
        }
    }

    fn at(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn a_quick_still_tap_on_the_scene_places_and_turns_nothing() {
        let mut g = Gestures::default();
        assert_eq!(g.frame(0.0, true, &[(1, Phase::Down, at(400.0, 200.0))], hit), Frame::default());
        let f = g.frame(0.1, true, &[(1, Phase::Up, at(403.0, 201.0))], hit);
        assert!(f.place && !f.break_block);
        // Down and up within one frame is a tap too.
        let f = g.frame(0.2, true, &[(2, Phase::Down, at(400.0, 200.0)), (2, Phase::Up, at(400.0, 200.0))], hit);
        assert!(f.place);
    }

    #[test]
    fn a_drag_turns_by_the_distance_moved_and_does_not_place() {
        let mut g = Gestures::default();
        g.frame(0.0, true, &[(1, Phase::Down, at(400.0, 200.0))], hit);
        let f = g.frame(0.05, true, &[(1, Phase::Held, at(430.0, 190.0))], hit);
        assert_eq!(f.turn, Vec2::new(30.0, -10.0));
        // A frame without movement turns nothing (Bevy's own delta would
        // repeat the last move).
        assert_eq!(g.frame(0.1, true, &[(1, Phase::Held, at(430.0, 190.0))], hit).turn, Vec2::ZERO);
        let f = g.frame(0.15, true, &[(1, Phase::Up, at(400.0, 200.0))], hit);
        assert!(!f.place, "a finger that strayed does not tap, even if it came back");
        // Nor does it break, however long it is held.
        let mut g = Gestures::default();
        g.frame(0.0, true, &[(1, Phase::Down, at(400.0, 200.0))], hit);
        g.frame(0.1, true, &[(1, Phase::Held, at(420.0, 200.0))], hit);
        assert!(!g.frame(2.0, true, &[(1, Phase::Held, at(420.0, 200.0))], hit).break_block);
    }

    #[test]
    fn holding_still_breaks_then_breaks_again_and_does_not_place() {
        let mut g = Gestures::default();
        g.frame(0.0, true, &[(1, Phase::Down, at(400.0, 200.0))], hit);
        assert!(!g.frame(0.3, true, &[(1, Phase::Held, at(401.0, 200.0))], hit).break_block);
        assert!(g.frame(0.5, true, &[(1, Phase::Held, at(401.0, 200.0))], hit).break_block);
        assert!(!g.frame(0.6, true, &[(1, Phase::Held, at(401.0, 200.0))], hit).break_block);
        assert!(g.frame(0.5 + REPEAT_SECS, true, &[(1, Phase::Held, at(401.0, 200.0))], hit).break_block);
        assert!(!g.frame(0.9, true, &[(1, Phase::Up, at(401.0, 200.0))], hit).place);
    }

    #[test]
    fn a_finger_on_a_control_holds_its_key_while_another_looks() {
        let mut g = Gestures::default();
        let f = g.frame(0.0, true, &[(1, Phase::Down, at(20.0, 300.0))], hit);
        assert_eq!((f.held.as_slice(), f.tapped.as_slice()), (&[KeyCode::KeyW][..], &[KeyCode::KeyW][..]));
        let f = g.frame(0.1, true, &[(1, Phase::Held, at(22.0, 300.0)), (2, Phase::Down, at(500.0, 200.0))], hit);
        assert_eq!(f.held, [KeyCode::KeyW]);
        assert!(f.tapped.is_empty());
        let f = g.frame(0.2, true, &[(1, Phase::Held, at(22.0, 300.0)), (2, Phase::Held, at(520.0, 200.0))], hit);
        assert_eq!((f.held.as_slice(), f.turn), (&[KeyCode::KeyW][..], Vec2::new(20.0, 0.0)));
        // Sliding off the control lets the key go; lifting ends it.
        assert!(g.frame(0.3, true, &[(1, Phase::Held, at(70.0, 300.0))], hit).held.is_empty());
        let f = g.frame(0.4, true, &[(1, Phase::Up, at(70.0, 300.0)), (2, Phase::Up, at(520.0, 200.0))], hit);
        assert!(f.held.is_empty() && !f.place);
    }

    #[test]
    fn a_quick_tap_on_a_control_is_still_a_key_press() {
        let mut g = Gestures::default();
        let f = g.frame(0.0, true, &[(1, Phase::Down, at(20.0, 300.0)), (1, Phase::Up, at(20.0, 300.0))], hit);
        assert_eq!((f.held.as_slice(), f.tapped.as_slice()), (&[][..], &[KeyCode::KeyW][..]));
    }

    #[test]
    fn a_slot_is_chosen_even_from_a_dialog_but_nothing_else_acts_outside_the_game() {
        let mut g = Gestures::default();
        let f = g.frame(0.0, false, &[(1, Phase::Down, at(120.0, 380.0))], hit);
        assert_eq!(f.slot, Some(3));
        // A tap on the menu (Resume, say) neither places nor presses keys,
        // even if the game is back by the time the finger lifts.
        g.frame(0.0, false, &[(2, Phase::Down, at(400.0, 200.0)), (3, Phase::Down, at(20.0, 300.0))], hit);
        let f = g.frame(0.1, true, &[(2, Phase::Up, at(400.0, 200.0)), (3, Phase::Held, at(20.0, 300.0))], hit);
        assert!(!f.place && f.held.is_empty());
        // And stopping the game drops the fingers already in it.
        g.frame(0.2, true, &[(4, Phase::Down, at(20.0, 300.0))], hit);
        assert!(g.frame(0.3, false, &[(4, Phase::Held, at(20.0, 300.0))], hit).held.is_empty());
    }

    /// The plugin's touch handling in an app: Bevy's own touch system fed
    /// `TouchInput`s, a window at scale 2 (the UI's layout is in physical
    /// pixels, touches in logical ones), a forward key control at logical
    /// (20..60, 300..340) and a hotbar slot.
    mod in_an_app {
        use bevy::input::touch::{touch_screen_input_system, TouchInput, TouchPhase};
        use bevy::window::WindowResolution;

        use super::*;
        use crate::controls::set_locked;

        fn app(locked: bool) -> (App, Entity) {
            let mut app = App::new();
            app.init_resource::<Touches>()
                .init_resource::<TouchMode>()
                .init_resource::<Modal>()
                .init_resource::<WorldMouse>()
                .init_resource::<Hotbar>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<Time<Real>>()
                .add_message::<TouchInput>()
                .add_systems(Update, (touch_screen_input_system, track_touches).chain());
            let mut cursor = CursorOptions::default();
            set_locked(&mut cursor, locked);
            let window = app
                .world_mut()
                .spawn((Window { resolution: WindowResolution::new(1600, 800).with_scale_factor_override(2.0), ..default() }, cursor, PrimaryWindow))
                .id();
            let start = Transform::default();
            app.world_mut().spawn((start, Controller::new(&start, 8.0, 30.0)));
            let node = |center: Vec2, size: Vec2| (ComputedNode { size: size * 2.0, ..default() }, UiGlobalTransform::from_translation(center * 2.0));
            app.world_mut().spawn((TouchTarget::Key(KeyCode::KeyW), node(Vec2::new(40.0, 320.0), Vec2::splat(40.0))));
            app.world_mut().spawn((TouchTarget::Slot(5), node(Vec2::new(400.0, 370.0), Vec2::splat(40.0))));
            (app, window)
        }

        fn touch(app: &mut App, window: Entity, id: u64, phase: TouchPhase, x: f32, y: f32) {
            app.world_mut().write_message(TouchInput { phase, position: Vec2::new(x, y), window, force: None, id });
        }

        #[test]
        fn a_finger_on_a_control_holds_its_key_and_lifting_lets_go() {
            let (mut app, window) = app(true);
            touch(&mut app, window, 1, TouchPhase::Started, 30.0, 330.0);
            app.update();
            assert!(app.world().resource::<TouchMode>().0);
            let keys = app.world().resource::<ButtonInput<KeyCode>>();
            assert!(keys.pressed(KeyCode::KeyW) && keys.just_pressed(KeyCode::KeyW));
            app.update();
            assert!(app.world().resource::<ButtonInput<KeyCode>>().pressed(KeyCode::KeyW), "held while the finger stays");
            touch(&mut app, window, 1, TouchPhase::Ended, 30.0, 330.0);
            app.update();
            assert!(!app.world().resource::<ButtonInput<KeyCode>>().pressed(KeyCode::KeyW));
        }

        #[test]
        fn a_tap_on_the_scene_places_and_a_drag_turns_the_camera() {
            let (mut app, window) = app(true);
            touch(&mut app, window, 1, TouchPhase::Started, 500.0, 200.0);
            touch(&mut app, window, 1, TouchPhase::Ended, 500.0, 200.0);
            app.update();
            assert!(app.world().resource::<WorldMouse>().0.just_pressed(PLACE_BUTTON));
            // `track_world_mouse` clears it each frame in the game.
            app.world_mut().resource_mut::<WorldMouse>().0.clear();

            touch(&mut app, window, 2, TouchPhase::Started, 500.0, 200.0);
            app.update();
            touch(&mut app, window, 2, TouchPhase::Moved, 540.0, 200.0);
            app.update();
            let mut camera = app.world_mut().query::<&Controller>();
            let yaw = camera.single(app.world()).unwrap().yaw();
            assert!((yaw + 40.0 * TURN_PER_PX).abs() < 1e-4, "a drag to the right turns right: {yaw}");
            assert!(!app.world().resource::<WorldMouse>().0.just_pressed(PLACE_BUTTON));
        }

        #[test]
        fn a_slot_is_chosen_from_the_menu_but_the_controls_wait_for_the_game() {
            let (mut app, window) = app(false);
            touch(&mut app, window, 1, TouchPhase::Started, 400.0, 370.0);
            touch(&mut app, window, 2, TouchPhase::Started, 30.0, 330.0);
            app.update();
            assert_eq!(app.world().resource::<Hotbar>().selected, 5);
            assert!(!app.world().resource::<ButtonInput<KeyCode>>().pressed(KeyCode::KeyW));
        }
    }

    #[test]
    fn on_an_upright_phone_the_controls_sit_above_the_hotbar_which_fits_the_width() {
        use crate::hotbar::fitted_slot;
        // A phone held sideways: full-size slots, controls at the bottom.
        assert_eq!(fitted_slot(844.0).0, 46.0);
        assert_eq!(corner_bottom(Vec2::new(844.0, 390.0)), 18.0);
        // Upright: the bar (ten boxes and their gaps) fits across, and the
        // controls clear its top.
        let (slot, icon) = fitted_slot(390.0);
        assert!(10.0 * slot + 9.0 * 4.0 <= 390.0 - 16.0 && icon < slot, "{slot} {icon}");
        assert!(corner_bottom(Vec2::new(390.0, 844.0)) > 12.0 + slot + 20.0);
    }

    #[test]
    fn a_cancelled_touch_does_nothing_on_the_way_out() {
        let mut g = Gestures::default();
        g.frame(0.0, true, &[(1, Phase::Down, at(400.0, 200.0))], hit);
        assert!(!g.frame(0.1, true, &[(1, Phase::Cancel, at(400.0, 200.0))], hit).place);
    }
}

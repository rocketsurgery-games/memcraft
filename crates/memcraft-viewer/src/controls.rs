//! Camera controls: click to lock the pointer and look around, Esc to
//! release it (which opens the `menu`); while it is free, none of the
//! controls below act. WASD/QE to fly, Shift to go fast, scroll to change speed.
//! F switches between flying and walking (gravity, solid blocks, Space to
//! jump; see `physics`).
//!
//! This replaces Bevy's `FreeCamera`, which only looks around while the
//! right button is held and keeps its grab state private.

use std::f32::consts::FRAC_PI_2;

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

use mcpe_world::HEIGHT;

use crate::physics::{Body, Solids, EYE_HEIGHT};

/// The mouse buttons, all in one place.
pub const LOCK_BUTTON: MouseButton = MouseButton::Left;
pub const BREAK_BUTTON: MouseButton = MouseButton::Left;
pub const PLACE_BUTTON: MouseButton = MouseButton::Right;
pub const PICK_BUTTON: MouseButton = MouseButton::Middle;

/// Set while a dialog (the sign editor, the block picker) owns the free pointer and the
/// keyboard: the menu stays down, and a click on the scene does not lock the
/// pointer. The dialog is the one that locks it again.
#[derive(Resource, Default)]
pub struct Modal(pub bool);

/// The mouse buttons as the scene sees them: a press shows up here only if
/// the pointer was locked when the button went down, and it stays pressed
/// until the button is released. A click that locks the pointer (or that
/// lands on a menu button, or closes a dialog) began with the pointer free,
/// so it never reaches the world, whatever order the systems run in.
///
/// Everything that acts on the world with a mouse button (`targeting`: break,
/// place, pick) reads this instead of `ButtonInput<MouseButton>`.
/// [`track_world_mouse`] fills it in `PreUpdate`, before any system that can
/// change the lock.
#[derive(Resource, Default)]
pub struct WorldMouse(pub ButtonInput<MouseButton>);

/// Set once the screen has been touched (by `touch`). From then on the game
/// is played by touch: the mouse neither turns the view nor acts on blocks.
/// A desktop browser emulating a phone grants the pointer lock and sends
/// mouse and touch events for the same click, which would otherwise act
/// twice; a real touch screen has no mouse to lose.
#[derive(Resource, Default)]
pub struct TouchMode(pub bool);

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Solids>()
            .init_resource::<Modal>()
            .init_resource::<WorldMouse>()
            .init_resource::<TouchMode>()
            .add_systems(PreUpdate, track_world_mouse.after(InputSystems))
            .add_systems(
                Update,
                (grab_pointer, (look, toggle_mode, scroll_speed, fly, walk).chain().run_if(pointer_locked)).chain(),
            );
    }
}

/// How the camera moves.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Mode {
    /// Through everything, in any direction.
    #[default]
    Fly,
    /// On the ground: gravity, solid blocks, jumping.
    Walk,
}

/// The camera the player steers.
#[derive(Component)]
pub struct Controller {
    /// Radians of turn per pixel of mouse motion.
    pub sensitivity: f32,
    /// Blocks per second, before the scroll multiplier.
    pub speed: f32,
    pub fast_speed: f32,
    /// Blocks per second on foot, and with Shift held (Minecraft's walk and sprint).
    pub walk_speed: f32,
    pub sprint_speed: f32,
    pub mode: Mode,
    body: Body,
    /// Each scroll line multiplies the speed by `e^scroll_factor`.
    pub scroll_factor: f32,
    speed_multiplier: f32,
    yaw: f32,
    pitch: f32,
}

impl Controller {
    /// A controller looking the way `transform` already faces.
    pub fn new(transform: &Transform, speed: f32, fast_speed: f32) -> Self {
        let (yaw, pitch, _) = transform.rotation.to_euler(EulerRot::YXZ);
        Self { sensitivity: 0.2 / 180.0, speed, fast_speed, scroll_factor: 0.05, walk_speed: 4.3,
            sprint_speed: 5.6, mode: Mode::Fly, body: Body::default(), speed_multiplier: 1.0, yaw, pitch }
    }

    /// Turns by a mouse delta in pixels; pitch stops at straight up and down.
    pub(crate) fn turn(&mut self, delta: Vec2) {
        self.yaw -= delta.x * self.sensitivity;
        self.pitch = (self.pitch - delta.y * self.sensitivity).clamp(-FRAC_PI_2, FRAC_PI_2);
    }

    /// Which way the camera is turned about the vertical axis, in radians
    /// (zero looks along -z, a positive turn goes towards -x).
    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    pub(crate) fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }
}

pub fn is_locked(cursor: &CursorOptions) -> bool {
    cursor.grab_mode != CursorGrabMode::None
}

/// Run condition for everything the player steers: only while the pointer is
/// locked, i.e. while the menu is not up.
pub fn pointer_locked(cursor: Single<&CursorOptions, With<PrimaryWindow>>) -> bool {
    is_locked(&cursor)
}

/// Whether the platform really holds the pointer. Native: the grab is
/// immediate, so always. In the browser the lock is granted a frame or more
/// after it is requested, and taken away (Esc) before this app notices, so
/// the page is asked.
#[cfg(target_arch = "wasm32")]
fn platform_holds_pointer() -> bool {
    web_sys::window().and_then(|w| w.document()).is_some_and(|d| d.pointer_lock_element().is_some())
}

#[cfg(not(target_arch = "wasm32"))]
fn platform_holds_pointer() -> bool {
    true
}

/// Mirrors this frame's mouse presses into [`WorldMouse`], keeping those that
/// began with the pointer locked (as the platform sees it, see
/// [`platform_holds_pointer`]). The lock state is read as of the start of the
/// frame, so a press that locks the pointer in this frame, or that began
/// while the browser had not granted the lock yet, is dropped for as long as
/// the button is held.
pub fn track_world_mouse(
    mouse: Res<ButtonInput<MouseButton>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    touch: Res<TouchMode>,
    mut world_mouse: ResMut<WorldMouse>,
) {
    let world_mouse = &mut world_mouse.0;
    world_mouse.clear();
    if is_locked(&cursor) && platform_holds_pointer() && !touch.0 {
        for button in mouse.get_just_pressed() {
            world_mouse.press(*button);
        }
    }
    for button in mouse.get_just_released() {
        world_mouse.release(*button);
    }
}

pub fn set_locked(cursor: &mut CursorOptions, locked: bool) {
    cursor.grab_mode = if locked { CursorGrabMode::Locked } else { CursorGrabMode::None };
    cursor.visible = !locked;
}

/// A click of [`LOCK_BUTTON`] locks the pointer (unless it is on a menu
/// button, which does its own thing, or a [`Modal`] is open), and it stays locked until
/// Esc or until the window loses focus. In the browser, Esc is handled by the
/// browser itself (the page never sees it), so the lock is re-read from the
/// page. The click that locks does not act on a block, whatever the system
/// order: see [`WorldMouse`].
///
/// A frame sees a press with the cursor where it ended up, which can be well
/// after the press when frames are slow (software rendering): a click on a
/// button followed by a move off it would then lock the pointer as a click on
/// the scene. So a press is on a button if the cursor was over one at the end
/// of the previous frame too.
pub fn grab_pointer(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Query<&Interaction, With<Button>>,
    modal: Res<Modal>,
    mut window: Single<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut over_button_before: Local<bool>,
    #[cfg(target_arch = "wasm32")] mut browser_had_lock: Local<bool>,
) {
    let (window, cursor) = &mut *window;
    let locked = is_locked(cursor);
    let over_button = buttons.iter().any(|i| *i != Interaction::None);
    let on_button = over_button || *over_button_before;
    *over_button_before = over_button;
    if !locked && !modal.0 && window.focused && !on_button && mouse.just_pressed(LOCK_BUTTON) {
        set_locked(cursor, true);
    } else if locked && (keys.just_pressed(KeyCode::Escape) || !window.focused) {
        set_locked(cursor, false);
    }

    // The browser grants the lock a moment after it is requested, so only a
    // lock it granted and then dropped counts as a release.
    #[cfg(target_arch = "wasm32")]
    {
        let has_lock = platform_holds_pointer();
        if *browser_had_lock && !has_lock && is_locked(cursor) {
            set_locked(cursor, false);
        }
        *browser_had_lock = has_lock;
    }
}

fn look(
    motion: Res<AccumulatedMouseMotion>,
    touch: Res<TouchMode>,
    mut camera: Single<(&mut Transform, &mut Controller)>,
) {
    if motion.delta == Vec2::ZERO || touch.0 {
        return;
    }
    let (transform, controller) = &mut *camera;
    controller.turn(motion.delta);
    transform.rotation = controller.rotation();
}

/// F switches between flying and walking. Starting to walk inside terrain
/// (flying through a hill) lifts the player to the first free spot above;
/// if there is none, the player keeps flying.
fn toggle_mode(keys: Res<ButtonInput<KeyCode>>, solids: Res<Solids>, mut camera: Single<(&mut Transform, &mut Controller)>) {
    if !keys.just_pressed(KeyCode::KeyF) {
        return;
    }
    let (transform, controller) = &mut *camera;
    controller.body = Body::default();
    controller.mode = match controller.mode {
        Mode::Walk => Mode::Fly,
        Mode::Fly => {
            let feet = transform.translation - Vec3::Y * EYE_HEIGHT;
            match (0..4 * HEIGHT).map(|i| feet + Vec3::Y * (i as f32 * 0.25)).find(|&p| solids.is_free(p)) {
                Some(free) => {
                    transform.translation = free + Vec3::Y * EYE_HEIGHT;
                    Mode::Walk
                }
                None => Mode::Fly,
            }
        }
    };
    info!("{:?} mode at {:.1}", controller.mode, transform.translation);
}

/// The scroll wheel scales the speed, in either mode.
fn scroll_speed(scroll: Res<AccumulatedMouseScroll>, mut controller: Single<&mut Controller>) {
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / MouseScrollUnit::SCROLL_UNIT_CONVERSION_FACTOR,
    };
    controller.speed_multiplier = (controller.speed_multiplier * (controller.scroll_factor * lines).exp()).clamp(0.05, 50.0);
}

fn axis(keys: &ButtonInput<KeyCode>, pos: KeyCode, neg: KeyCode) -> f32 {
    keys.pressed(pos) as i32 as f32 - keys.pressed(neg) as i32 as f32
}

fn shift(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight])
}

/// Free flight: W/S along the view direction (pitch included), A/D sideways,
/// Q/E straight down and up.
fn fly(time: Res<Time<Real>>, keys: Res<ButtonInput<KeyCode>>, mut camera: Single<(&mut Transform, &Controller)>) {
    let (transform, controller) = &mut *camera;
    if controller.mode != Mode::Fly {
        return;
    }
    let (forward, right, up) =
        (axis(&keys, KeyCode::KeyW, KeyCode::KeyS), axis(&keys, KeyCode::KeyD, KeyCode::KeyA), axis(&keys, KeyCode::KeyE, KeyCode::KeyQ));
    let dir = forward * *transform.forward() + right * *transform.right() + up * Vec3::Y;
    if dir == Vec3::ZERO {
        return;
    }
    let speed = if shift(&keys) { controller.fast_speed } else { controller.speed } * controller.speed_multiplier;
    transform.translation += dir.normalize() * speed * time.delta_secs();
}

/// Walking: W/S/A/D along the ground in the direction the player faces
/// (pitch ignored), Space to jump, Shift to sprint. The camera sits at the eyes.
pub fn walk(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    solids: Res<Solids>,
    mut camera: Single<(&mut Transform, &mut Controller)>,
) {
    let (transform, controller) = &mut *camera;
    if controller.mode != Mode::Walk {
        return;
    }
    let (forward, right) = (axis(&keys, KeyCode::KeyW, KeyCode::KeyS), axis(&keys, KeyCode::KeyD, KeyCode::KeyA));
    let (sin, cos) = controller.yaw.sin_cos();
    let wish = (forward * Vec2::new(-sin, -cos) + right * Vec2::new(cos, -sin)).normalize_or_zero();
    let speed = if shift(&keys) { controller.sprint_speed } else { controller.walk_speed } * controller.speed_multiplier;

    let mut feet = transform.translation - Vec3::Y * EYE_HEIGHT;
    controller.body.step(&mut feet, &solids, wish * speed, keys.pressed(KeyCode::Space), time.delta_secs());
    transform.translation = feet + Vec3::Y * EYE_HEIGHT;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window with a free pointer, a button and `grab_pointer`.
    fn grab_app() -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Modal>()
            .add_systems(Update, grab_pointer);
        app.world_mut().spawn((Window { focused: true, ..default() }, CursorOptions::default(), PrimaryWindow));
        let button = app.world_mut().spawn((Button, Interaction::None)).id();
        (app, button)
    }

    fn frame(app: &mut App, button: Entity, over: Interaction, press: bool) {
        *app.world_mut().get_mut::<Interaction>(button).unwrap() = over;
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.clear();
        if press {
            mouse.press(LOCK_BUTTON);
            mouse.release(LOCK_BUTTON);
        }
        app.update();
    }

    fn locked(app: &mut App) -> bool {
        let mut cursors = app.world_mut().query::<&CursorOptions>();
        is_locked(cursors.single(app.world()).unwrap())
    }

    #[test]
    fn a_click_on_a_button_does_not_lock_even_if_the_cursor_has_moved_off_it_by_the_time_it_is_seen() {
        let (mut app, button) = grab_app();
        // The cursor rests on the button; the click is only seen after the cursor
        // has left it (slow frames).
        frame(&mut app, button, Interaction::Hovered, false);
        frame(&mut app, button, Interaction::None, true);
        assert!(!locked(&mut app));
        // A click on the scene, with the cursor off the button for a frame, locks.
        let (mut app, button) = grab_app();
        frame(&mut app, button, Interaction::None, false);
        frame(&mut app, button, Interaction::None, true);
        assert!(locked(&mut app));
    }

    #[test]
    fn once_the_screen_is_touched_the_mouse_no_longer_acts_on_blocks() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<WorldMouse>()
            .init_resource::<TouchMode>()
            .add_systems(Update, track_world_mouse);
        let mut cursor = CursorOptions::default();
        set_locked(&mut cursor, true);
        app.world_mut().spawn((Window::default(), cursor, PrimaryWindow));
        let click = |app: &mut App| {
            let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mouse.clear();
            mouse.press(BREAK_BUTTON);
            mouse.release(BREAK_BUTTON);
            app.update();
            app.world().resource::<WorldMouse>().0.just_pressed(BREAK_BUTTON)
        };
        assert!(click(&mut app), "a click with the pointer locked reaches the world");
        app.world_mut().resource_mut::<TouchMode>().0 = true;
        assert!(!click(&mut app), "in touch mode only touches act (a phone emulator sends both)");
    }

    #[test]
    fn turning_keeps_the_start_facing_and_clamps_pitch() {
        let start = Transform::from_xyz(0.0, 0.0, 0.0).looking_at(Vec3::new(1.0, -1.0, 2.0), Vec3::Y);
        let mut c = Controller::new(&start, 8.0, 30.0);
        // Compare directions, not `Quat::angle_between`: its `acos` near 1 is
        // too coarse in f32 (it reports ~7e-4 for identical rotations on macOS).
        let (got, want) = (c.rotation() * Vec3::NEG_Z, start.rotation * Vec3::NEG_Z);
        assert!(got.distance(want) < 1e-4, "a new controller must not snap the view: {got} vs {want}");

        c.turn(Vec2::new(0.0, -1e6));
        assert_eq!(c.pitch, FRAC_PI_2);
        c.turn(Vec2::new(0.0, 1e6));
        assert_eq!(c.pitch, -FRAC_PI_2);
    }
}

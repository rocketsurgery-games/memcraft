//! The game menu: an overlay that is up whenever the pointer is free (Esc,
//! the window losing focus, the browser dropping the lock, or before the
//! first click) and gone while it is locked, or while a [`Modal`] dialog
//! (the sign editor) has the free pointer. It is the home of Save and,
//! later, settings.
//!
//! Resume locks the pointer again, as does a click anywhere else on the
//! scene (see [`grab_pointer`]). Neither click edits a block: a click that
//! begins with the pointer free never reaches the world (see `WorldMouse`).
//!
//! Save is a hook for the saver (see `save`): it is greyed out until something
//! sets [`SaveAvailable`], and then pressing it sends a [`SaveRequested`]
//! message; the saver may also rename the button ([`SaveLabel`]). Nothing here
//! writes a world.

use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};

use crate::controls::{grab_pointer, is_locked, set_locked, Modal, TouchMode};

/// Whether the running viewer can save its world. Off until a saver exists
/// (and for good in read-only builds); the menu greys out Save while it is.
#[derive(Resource, Default)]
pub struct SaveAvailable(pub bool);

/// What the Save button says while saving is available ("Download world
/// (.zip)" in the browser).
#[derive(Resource)]
pub struct SaveLabel(pub &'static str);

impl Default for SaveLabel {
    fn default() -> Self {
        Self("Save")
    }
}

/// The player pressed Save while [`SaveAvailable`] was on.
#[derive(Message)]
pub struct SaveRequested;

/// What a menu button does.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum MenuAction {
    Resume,
    Save,
    /// Fills the screen, or stops filling it (only where that is possible:
    /// not in an iPhone's browser).
    FullScreen,
    /// Loads the page again past every cache (only in the browser): a phone
    /// has no forced reload.
    Reload,
    /// Shows or hides the help text.
    Controls,
}

impl MenuAction {
    fn label(self, save_available: bool, save_label: &'static str) -> &'static str {
        match self {
            Self::Resume => "Resume",
            Self::Save if save_available => save_label,
            Self::Save => "Save (not available)",
            Self::FullScreen => "Full screen",
            Self::Reload => "Reload latest version",
            Self::Controls => "Controls",
        }
    }
}

#[derive(Component)]
struct MenuRoot;

#[derive(Component)]
struct ControlsHelp;

/// The buttons' box: one column, or two on a short window (a phone held
/// sideways), so the help still fits under them.
#[derive(Component)]
struct ButtonBox;

const BUTTON_WIDTH: f32 = 260.0;
const GAP: f32 = 10.0;
/// Windows shorter than this (logical pixels) get two columns of buttons.
const SHORT: f32 = 560.0;

const HELP: &str = "Click or Resume to look around (Esc releases the mouse)\n\
WASD move - Q/E down/up - Shift fast - scroll: speed\n\
F: fly/walk (walk: Space jumps) - 1-9: choose block - B: block picker (Esc closes)\n\
Left click: break block - Middle click: pick block - F3: coordinates\n\
Right click: use a door, lever or button, edit a sign, open a chest (click a stack to take it, Shift-click: first free slot), or place block";

/// The help on a touch screen (see `touch`), which has none of the keys.
const TOUCH_HELP: &str = "Drag to look around. Tap: use the block in the crosshair, or place one against it. \
Touch and hold: break it. Arrows: move. Jump (walking) or Up/Down (flying). \
Fly/Walk switches. Tap a slot to choose it; ... opens the blocks. || brings back this menu.";

const BACKDROP: Color = Color::srgba(0.0, 0.0, 0.0, 0.55);
const BUTTON: Color = Color::srgb(0.30, 0.30, 0.30);
const BUTTON_HOVER: Color = Color::srgb(0.42, 0.45, 0.62);
const BUTTON_DISABLED: Color = Color::srgb(0.18, 0.18, 0.18);
const TEXT: Color = Color::WHITE;
const TEXT_DISABLED: Color = Color::srgb(0.5, 0.5, 0.5);

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaveAvailable>().init_resource::<SaveLabel>().add_message::<SaveRequested>().add_systems(Startup, spawn_menu).add_systems(
            Update,
            // After `grab_pointer`, so the lock a press on Resume sets is not
            // taken by it as a release.
            (show_menu, press_buttons, style_buttons, fit_to_screen).after(grab_pointer),
        );
    }
}

fn spawn_menu(mut commands: Commands, save: Res<SaveAvailable>, label: Res<SaveLabel>) {
    commands
        .spawn((
            MenuRoot,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                // From a fixed height, so that showing the help moves nothing
                // else; a share of the window, so a phone shows it all.
                padding: UiRect::top(percent(15)),
                row_gap: px(10),
                ..default()
            },
            BackgroundColor(BACKDROP),
            // Over the hotbar, whatever order they were spawned in.
            GlobalZIndex(10),
        ))
        .with_children(|menu| {
            menu.spawn((Text::new("MemCraft"), TextFont { font_size: FontSize::Px(32.0), ..default() }, TextColor(TEXT)));
            let actions = [MenuAction::Resume, MenuAction::Save, MenuAction::FullScreen, MenuAction::Reload, MenuAction::Controls];
            let available = |a: &MenuAction| match a {
                MenuAction::FullScreen => full_screen_possible(),
                MenuAction::Reload => page::reload_possible(),
                _ => true,
            };
            menu.spawn((
                ButtonBox,
                Node {
                    width: px(BUTTON_WIDTH),
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::Center,
                    column_gap: px(GAP),
                    row_gap: px(GAP),
                    ..default()
                },
            ))
            .with_children(|buttons| {
                for action in actions.into_iter().filter(available) {
                    buttons
                        .spawn((
                            Button,
                            action,
                            Node { width: px(BUTTON_WIDTH), height: px(40), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
                            BackgroundColor(BUTTON),
                        ))
                        .with_child((Text::new(action.label(save.0, label.0)), TextFont { font_size: FontSize::Px(18.0), ..default() }, TextColor(TEXT)));
                }
            });
            menu.spawn((
                ControlsHelp,
                // Wrapped to the window, so a phone shows all of it.
                Node { display: Display::None, max_width: percent(92), margin: UiRect::top(px(GAP)), ..default() },
                Text::new(HELP),
                TextLayout::justify(Justify::Center),
                TextFont { font_size: FontSize::Px(14.0), ..default() },
                TextColor(TEXT),
            ));
            if let Some(build) = page::build() {
                menu.spawn((Text::new(format!("build {build}")), TextFont { font_size: FontSize::Px(11.0), ..default() }, TextColor(TEXT_DISABLED)));
            }
        });
}

/// Two columns of buttons on a short window, and the help for the way the
/// game is played (keys, or touch).
fn fit_to_screen(
    window: Single<Ref<Window>, With<PrimaryWindow>>,
    touch: Res<TouchMode>,
    mut buttons: Single<&mut Node, With<ButtonBox>>,
    mut help: Single<&mut Text, With<ControlsHelp>>,
) {
    if window.is_changed() {
        let columns = if window.height() < SHORT { 2.0 } else { 1.0 };
        buttons.width = px(columns * BUTTON_WIDTH + (columns - 1.0) * GAP);
    }
    if touch.is_changed() {
        help.0 = (if touch.0 { TOUCH_HELP } else { HELP }).to_string();
    }
}

/// The menu is up exactly while the pointer is free, and no dialog has it.
fn show_menu(cursor: Single<&CursorOptions, With<PrimaryWindow>>, modal: Res<Modal>, mut menu: Single<&mut Node, With<MenuRoot>>) {
    let display = if is_locked(&cursor) || modal.0 { Display::None } else { Display::Flex };
    if menu.display != display {
        menu.display = display;
    }
}

fn press_buttons(
    buttons: Query<(&Interaction, &MenuAction), Changed<Interaction>>,
    save: Res<SaveAvailable>,
    mut saves: MessageWriter<SaveRequested>,
    mut window: Single<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut help: Single<&mut Node, With<ControlsHelp>>,
) {
    let (window, cursor) = &mut *window;
    for (_, action) in buttons.iter().filter(|(i, _)| **i == Interaction::Pressed) {
        match action {
            MenuAction::Resume => set_locked(cursor, true),
            MenuAction::FullScreen => toggle_full_screen(window),
            MenuAction::Reload => page::reload(),
            MenuAction::Save if save.0 => {
                saves.write(SaveRequested);
            }
            MenuAction::Save => {}
            MenuAction::Controls => help.display = if help.display == Display::None { Display::Flex } else { Display::None },
        }
    }
}

/// What the web page (index.html) offers: its build id, and a reload past
/// every cache. Neither exists natively.
#[cfg(target_arch = "wasm32")]
mod page {
    use wasm_bindgen::{JsCast, JsValue};

    fn global(name: &str) -> Option<JsValue> {
        let window = web_sys::window()?;
        js_sys::Reflect::get(&window, &JsValue::from_str(name)).ok().filter(|v| !v.is_undefined())
    }

    /// The build the page belongs to, once `build.sh` has written it in.
    pub fn build() -> Option<String> {
        global("memcraftBuild")?.as_string().filter(|b| !b.starts_with("__"))
    }

    pub fn reload_possible() -> bool {
        global("memcraftReload").is_some_and(|f| f.is_function())
    }

    /// Calls the page's function `name`, if it has one.
    fn call(name: &str) {
        if let Some(f) = global(name).and_then(|f| f.dyn_into::<js_sys::Function>().ok()) {
            let _ = f.call0(&JsValue::NULL);
        }
    }

    pub fn reload() {
        call("memcraftReload");
    }

    /// The page does it when the finger or button lifts: the browser only
    /// allows it in answer to a gesture, which the start of a touch is not.
    pub fn toggle_full_screen() {
        call("memcraftToggleFullScreen");
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod page {
    pub fn build() -> Option<String> {
        None
    }

    pub fn reload_possible() -> bool {
        false
    }

    pub fn reload() {}
}

/// Whether the viewer can fill the screen. In the browser that is the page's
/// Fullscreen API, which an iPhone's browser does not offer.
#[cfg(target_arch = "wasm32")]
fn full_screen_possible() -> bool {
    web_sys::window().and_then(|w| w.document()).is_some_and(|d| d.fullscreen_enabled())
}

#[cfg(not(target_arch = "wasm32"))]
fn full_screen_possible() -> bool {
    true
}

/// In the browser, the page does it (see `page`): it knows whether the
/// player left full screen by the browser's own means, and it can act on a
/// gesture.
#[cfg(target_arch = "wasm32")]
fn toggle_full_screen(_: &mut Window) {
    page::toggle_full_screen();
}

#[cfg(not(target_arch = "wasm32"))]
fn toggle_full_screen(window: &mut Window) {
    use bevy::window::{MonitorSelection, WindowMode};
    window.mode = match window.mode {
        WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
        _ => WindowMode::Windowed,
    };
}

/// Hover highlight, and Save's label and greying while it is unavailable.
fn style_buttons(
    save: Res<SaveAvailable>,
    save_label: Res<SaveLabel>,
    mut buttons: Query<(&Interaction, &MenuAction, &mut BackgroundColor, &Children)>,
    mut labels: Query<(&mut Text, &mut TextColor)>,
) {
    for (interaction, action, mut background, children) in &mut buttons {
        let disabled = *action == MenuAction::Save && !save.0;
        let color = match (disabled, interaction) {
            (true, _) => BUTTON_DISABLED,
            (false, Interaction::None) => BUTTON,
            (false, _) => BUTTON_HOVER,
        };
        background.set_if_neq(BackgroundColor(color));
        for &child in children {
            if let Ok((mut text, mut text_color)) = labels.get_mut(child) {
                let label = action.label(save.0, save_label.0);
                if text.0 != label {
                    text.0 = label.to_string();
                }
                text_color.set_if_neq(TextColor(if disabled { TEXT_DISABLED } else { TEXT }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window, the menu and the pointer's systems, without rendering. The menu
    /// is spawned by the first `update`.
    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Modal>()
            .init_resource::<TouchMode>()
            .add_plugins(MenuPlugin)
            .add_systems(Update, grab_pointer);
        app.world_mut().spawn((Window { focused: true, ..default() }, CursorOptions::default(), PrimaryWindow));
        app
    }

    fn locked(app: &mut App) -> bool {
        let mut cursors = app.world_mut().query::<&CursorOptions>();
        is_locked(cursors.single(app.world()).unwrap())
    }

    fn menu_display(app: &mut App) -> Display {
        let mut menu = app.world_mut().query_filtered::<&Node, With<MenuRoot>>();
        menu.single(app.world()).unwrap().display
    }

    /// Presses the button of `action` (as `ui_focus_system` would).
    fn press(app: &mut App, action: MenuAction) {
        let mut buttons = app.world_mut().query::<(&MenuAction, &mut Interaction)>();
        for (a, mut interaction) in buttons.iter_mut(app.world_mut()) {
            if *a == action {
                *interaction = Interaction::Pressed;
            }
        }
        app.update();
    }

    fn lock(app: &mut App) {
        let mut cursors = app.world_mut().query::<&mut CursorOptions>();
        set_locked(&mut cursors.single_mut(app.world_mut()).unwrap(), true);
    }

    #[test]
    fn the_menu_is_up_exactly_while_the_pointer_is_free() {
        let mut app = app();
        app.update();
        assert_eq!((locked(&mut app), menu_display(&mut app)), (false, Display::Flex));
        lock(&mut app);
        app.update();
        assert_eq!(menu_display(&mut app), Display::None);
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
        app.update();
        assert_eq!((locked(&mut app), menu_display(&mut app)), (false, Display::Flex));
    }

    #[test]
    fn resume_locks_the_pointer_and_hides_the_menu() {
        let mut app = app();
        app.update();
        press(&mut app, MenuAction::Resume);
        assert!(locked(&mut app));
        app.update();
        assert_eq!(menu_display(&mut app), Display::None);
    }

    #[test]
    fn a_click_on_a_button_does_not_lock_but_one_on_the_scene_does() {
        let mut app = app();
        app.update();
        let mut buttons = app.world_mut().query::<&mut Interaction>();
        for mut i in buttons.iter_mut(app.world_mut()) {
            *i = Interaction::Hovered;
        }
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        app.update();
        assert!(!locked(&mut app), "the click was on a button");

        for mut i in buttons.iter_mut(app.world_mut()) {
            *i = Interaction::None;
        }
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.release(MouseButton::Left);
        mouse.clear();
        // A frame with the cursor off the button: a click right after leaving it is
        // taken to be a click on the button (see `grab_pointer`).
        app.update();
        app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        app.update();
        assert!(locked(&mut app));
    }

    #[test]
    fn save_sends_a_request_only_once_it_is_available() {
        let mut app = app();
        app.update();
        let requests = |app: &mut App| app.world_mut().resource_mut::<Messages<SaveRequested>>().drain().count();
        press(&mut app, MenuAction::Save);
        assert_eq!(requests(&mut app), 0, "Save is not available yet");

        app.world_mut().resource_mut::<SaveAvailable>().0 = true;
        // A fresh press: the earlier one is no longer a change.
        let mut buttons = app.world_mut().query::<&mut Interaction>();
        for mut i in buttons.iter_mut(app.world_mut()) {
            *i = Interaction::None;
        }
        app.update();
        press(&mut app, MenuAction::Save);
        assert_eq!(requests(&mut app), 1);
        assert!(!locked(&mut app), "Save leaves the menu up");
    }

    #[test]
    fn controls_toggles_the_help() {
        let mut app = app();
        app.update();
        let mut help = app.world_mut().query_filtered::<&Node, With<ControlsHelp>>();
        assert_eq!(help.single(app.world()).unwrap().display, Display::None);
        press(&mut app, MenuAction::Controls);
        assert_eq!(help.single(app.world()).unwrap().display, Display::Flex);
        assert!(!locked(&mut app));
    }
}

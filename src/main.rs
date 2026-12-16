//! screenfreeze: a tiny macOS menu-bar app that freezes or blanks the audience screen.
//!
//! Freeze takes a snapshot of the audience display and shows it full-screen on top of
//! everything there, so the presenter can keep working (switch decks, leave the
//! presentation, open a terminal) without the audience seeing it. Blank does the same
//! with plain black or a chosen image. Each has a global, configurable shortcut; pressing
//! it again lifts the overlay.

mod config;
mod overlay;
mod screens;

use std::str::FromStr;
use std::sync::Mutex;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAlert, NSApplication, NSOpenPanel, NSTextField};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::accelerator::Accelerator;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent};

use config::Config;
use overlay::Overlay;

const TITLE_IDLE: &str = "❄︎";
const TITLE_FROZEN: &str = "❄︎ FROZEN";
const TITLE_BLANK: &str = "◼︎ BLANK";

enum UserEvent {
    HotKey(GlobalHotKeyEvent),
    Menu(MenuEvent),
    Tray,
}

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Off,
    Frozen,
    Blank,
}

struct App {
    mtm: MainThreadMarker,
    cfg: Config,
    hotkeys: GlobalHotKeyManager,
    freeze_hk: Option<HotKey>,
    blank_hk: Option<HotKey>,
    overlay: Overlay,
    mode: Mode,
    tray: TrayIcon,
    freeze_item: MenuItem,
    blank_item: MenuItem,
    set_freeze_item: MenuItem,
    set_blank_item: MenuItem,
    display_menu: Submenu,
    display_items: Vec<(CheckMenuItem, String)>,
    image_black_item: CheckMenuItem,
    image_choose_item: CheckMenuItem,
    quit_item: MenuItem,
}

fn main() {
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    event_loop.set_activation_policy(ActivationPolicy::Accessory);

    let proxy = Mutex::new(event_loop.create_proxy());
    GlobalHotKeyEvent::set_event_handler(Some(move |e| {
        let _ = proxy.lock().unwrap().send_event(UserEvent::HotKey(e));
    }));
    let proxy = Mutex::new(event_loop.create_proxy());
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        let _ = proxy.lock().unwrap().send_event(UserEvent::Menu(e));
    })));
    let proxy = Mutex::new(event_loop.create_proxy());
    TrayIconEvent::set_event_handler(Some(move |_e| {
        let _ = proxy.lock().unwrap().send_event(UserEvent::Tray);
    }));

    let mut app: Option<App> = None;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            // macOS wants the status item created once the loop is running.
            Event::NewEvents(StartCause::Init) => app = Some(App::new()),
            Event::UserEvent(ev) => {
                if let Some(app) = app.as_mut() {
                    if app.handle(ev) {
                        *control_flow = ControlFlow::Exit;
                    }
                }
            }
            _ => {}
        }
    });
}

impl App {
    fn new() -> App {
        let mtm = MainThreadMarker::new().expect("main thread");
        let cfg = Config::load();

        let freeze_item = MenuItem::new("Freeze audience screen", true, None);
        let blank_item = MenuItem::new("Blank audience screen", true, None);
        let set_freeze_item = MenuItem::new("Freeze shortcut…", true, None);
        let set_blank_item = MenuItem::new("Blank shortcut…", true, None);
        let display_menu = Submenu::new("Audience display", true);
        let image_black_item = CheckMenuItem::new("Black", true, true, None);
        let image_choose_item = CheckMenuItem::new("Image…", true, false, None);
        let image_menu = Submenu::with_items("Blank shows", true, &[&image_black_item, &image_choose_item])
            .expect("menu");
        let quit_item = MenuItem::new("Quit screenfreeze", true, None);

        let menu = Menu::new();
        menu.append_items(&[
            &freeze_item,
            &blank_item,
            &PredefinedMenuItem::separator(),
            &display_menu,
            &image_menu,
            &PredefinedMenuItem::separator(),
            &set_freeze_item,
            &set_blank_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ])
        .expect("menu");

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_title(TITLE_IDLE)
            .with_tooltip("screenfreeze: freeze or blank the audience screen")
            .build()
            .expect("status item");

        let mut app = App {
            mtm,
            cfg,
            hotkeys: GlobalHotKeyManager::new().expect("hotkey manager"),
            freeze_hk: None,
            blank_hk: None,
            overlay: Overlay::new(mtm),
            mode: Mode::Off,
            tray,
            freeze_item,
            blank_item,
            set_freeze_item,
            set_blank_item,
            display_menu,
            display_items: Vec::new(),
            image_black_item,
            image_choose_item,
            quit_item,
        };
        app.register_hotkeys();
        app.refresh_displays();
        app.refresh_image_menu();

        if !screens::has_capture_permission() {
            // Ask up front, so the first Freeze in front of a class works.
            screens::request_capture_permission();
        }
        app
    }

    /// Returns true when the app should quit.
    fn handle(&mut self, ev: UserEvent) -> bool {
        match ev {
            UserEvent::HotKey(e) => {
                if e.state() != HotKeyState::Pressed {
                    return false;
                }
                if self.freeze_hk.map(|h| h.id()) == Some(e.id()) {
                    self.toggle_freeze();
                } else if self.blank_hk.map(|h| h.id()) == Some(e.id()) {
                    self.toggle_blank();
                }
            }
            UserEvent::Tray => self.refresh_displays(),
            UserEvent::Menu(e) => {
                let id = e.id();
                if id == self.freeze_item.id() {
                    self.toggle_freeze();
                } else if id == self.blank_item.id() {
                    self.toggle_blank();
                } else if id == self.set_freeze_item.id() {
                    self.edit_shortcut(true);
                } else if id == self.set_blank_item.id() {
                    self.edit_shortcut(false);
                } else if id == self.image_black_item.id() {
                    self.cfg.blank_image = None;
                    self.cfg.save();
                    self.refresh_image_menu();
                } else if id == self.image_choose_item.id() {
                    self.choose_image();
                    self.refresh_image_menu();
                } else if id == self.quit_item.id() {
                    self.overlay.hide();
                    return true;
                } else if let Some((_, name)) = self.display_items.iter().find(|(i, _)| i.id() == id) {
                    self.cfg.display = name.clone();
                    self.cfg.save();
                    self.refresh_displays();
                }
            }
        }
        false
    }

    fn toggle_freeze(&mut self) {
        if self.mode == Mode::Frozen {
            self.set_off();
            return;
        }
        if !screens::has_capture_permission() {
            screens::request_capture_permission();
            self.alert(
                "Screen Recording permission needed",
                "Freeze takes a snapshot of the audience screen. Allow screenfreeze under \
                 System Settings → Privacy & Security → Screen & System Audio Recording, \
                 then quit and start screenfreeze again.",
            );
            return;
        }
        let Some(screen) = self.audience_screen() else { return };
        // Take the overlay away first, so the snapshot shows what is really there.
        self.overlay.hide();
        match screens::capture(&screen) {
            Ok(image) => {
                self.overlay.show(&screen, Some(&image));
                self.mode = Mode::Frozen;
                self.tray.set_title(Some(TITLE_FROZEN));
            }
            Err(msg) => {
                self.set_off();
                self.alert("Could not take a snapshot", &msg);
            }
        }
    }

    fn toggle_blank(&mut self) {
        if self.mode == Mode::Blank {
            self.set_off();
            return;
        }
        let Some(screen) = self.audience_screen() else { return };
        let image = self.cfg.blank_image.as_deref().and_then(overlay::load_image);
        self.overlay.show(&screen, image.as_deref());
        self.mode = Mode::Blank;
        self.tray.set_title(Some(TITLE_BLANK));
    }

    /// The audience display, or a message saying why there is none.
    fn audience_screen(&mut self) -> Option<Retained<objc2_app_kit::NSScreen>> {
        let screen = screens::audience_screen(self.mtm, &self.cfg.display);
        if screen.is_none() {
            self.set_off();
            self.alert(
                "No audience screen",
                "Only one display is connected. Freeze and Blank cover the audience \
                 screen, so connect a projector, TV or other external display \
                 (AirPlay works too) and try again.",
            );
        }
        screen
    }

    fn set_off(&mut self) {
        self.overlay.hide();
        self.mode = Mode::Off;
        self.tray.set_title(Some(TITLE_IDLE));
    }

    fn register_hotkeys(&mut self) {
        if let Some(h) = self.freeze_hk.take() {
            let _ = self.hotkeys.unregister(h);
        }
        if let Some(h) = self.blank_hk.take() {
            let _ = self.hotkeys.unregister(h);
        }
        let mut problems = Vec::new();
        self.freeze_hk = self.register_one(&self.cfg.freeze_shortcut.clone(), "Freeze", &mut problems);
        self.blank_hk = self.register_one(&self.cfg.blank_shortcut.clone(), "Blank", &mut problems);

        self.freeze_item.set_accelerator(accel(&self.cfg.freeze_shortcut)).ok();
        self.blank_item.set_accelerator(accel(&self.cfg.blank_shortcut)).ok();
        self.set_freeze_item.set_text(format!("Freeze shortcut: {}…", pretty(&self.cfg.freeze_shortcut)));
        self.set_blank_item.set_text(format!("Blank shortcut: {}…", pretty(&self.cfg.blank_shortcut)));
        if !problems.is_empty() {
            self.alert("Shortcut not available", &problems.join("\n"));
        }
    }

    fn register_one(&self, spec: &str, what: &str, problems: &mut Vec<String>) -> Option<HotKey> {
        match HotKey::from_str(spec) {
            Ok(h) => match self.hotkeys.register(h) {
                Ok(()) => Some(h),
                Err(e) => {
                    problems.push(format!("{what} shortcut {spec} could not be registered: {e}"));
                    None
                }
            },
            Err(e) => {
                problems.push(format!("{what} shortcut \"{spec}\" is not valid: {e}"));
                None
            }
        }
    }

    fn edit_shortcut(&mut self, freeze: bool) {
        let what = if freeze { "Freeze" } else { "Blank" };
        let current = if freeze { &self.cfg.freeze_shortcut } else { &self.cfg.blank_shortcut };
        let default = if freeze { config::DEFAULT_FREEZE } else { config::DEFAULT_BLANK };
        let info = format!(
            "Type the shortcut as modifiers and a key joined by +, for example {default}.\n\
             Modifiers: ctrl, alt (option), shift, cmd. Keys: A-Z, 0-9, F1-F20, Space, \
             Escape, and so on.\n\nAvoid plain keys, Shift+key and Alt+Shift+key: the \
             slide decks use those."
        );
        let Some(answer) = self.prompt(&format!("{what} shortcut"), &info, current) else {
            return;
        };
        let answer = answer.trim().to_string();
        if let Err(e) = HotKey::from_str(&answer) {
            self.alert("Not a valid shortcut", &format!("\"{answer}\": {e}"));
            return;
        }
        if freeze {
            self.cfg.freeze_shortcut = answer;
        } else {
            self.cfg.blank_shortcut = answer;
        }
        self.cfg.save();
        self.register_hotkeys();
    }

    fn choose_image(&mut self) {
        let panel = NSOpenPanel::openPanel(self.mtm);
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(false);
        let types: Vec<Retained<NSString>> = ["png", "jpg", "jpeg", "heic", "tiff", "gif", "pdf"]
            .iter()
            .map(|s| NSString::from_str(s))
            .collect();
        #[allow(deprecated)]
        panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&types)));
        NSApplication::sharedApplication(self.mtm).activate();
        if panel.runModal() != objc2_app_kit::NSModalResponseOK {
            return;
        }
        let url = panel.URLs().firstObject();
        if let Some(path) = url.and_then(|u| u.path()) {
            let path = path.to_string();
            if overlay::load_image(&path).is_none() {
                self.alert("Could not open image", &path);
                return;
            }
            self.cfg.blank_image = Some(path);
            self.cfg.save();
        }
    }

    fn refresh_image_menu(&self) {
        match &self.cfg.blank_image {
            Some(p) => {
                let name = std::path::Path::new(p)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| p.clone());
                self.image_choose_item.set_text(format!("Image: {name}…"));
                self.image_choose_item.set_checked(true);
                self.image_black_item.set_checked(false);
            }
            None => {
                self.image_choose_item.set_text("Image…");
                self.image_choose_item.set_checked(false);
                self.image_black_item.set_checked(true);
            }
        }
    }

    /// Rebuild the display list; projectors come and go during a course day.
    fn refresh_displays(&mut self) {
        for (item, _) in self.display_items.drain(..) {
            let _ = self.display_menu.remove(&item);
        }
        let mut names = vec![("Automatic (external display)".to_string(), config::AUTO.to_string())];
        for name in screens::screen_names(self.mtm) {
            names.push((name.clone(), name));
        }
        for (label, value) in names {
            let item = CheckMenuItem::new(label, true, self.cfg.display == value, None);
            let _ = self.display_menu.append(&item);
            self.display_items.push((item, value));
        }
        if !self.display_items.iter().any(|(i, _)| i.is_checked()) {
            // The chosen display is not connected; Automatic is what will be used.
            self.display_items[0].0.set_text("Automatic (chosen display is not connected)");
        }
    }

    fn alert(&self, title: &str, text: &str) {
        let alert = NSAlert::new(self.mtm);
        alert.window().setLevel(objc2_app_kit::NSScreenSaverWindowLevel + 1);
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(text));
        NSApplication::sharedApplication(self.mtm).activate();
        alert.runModal();
    }

    fn prompt(&self, title: &str, text: &str, value: &str) -> Option<String> {
        let alert = NSAlert::new(self.mtm);
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(text));
        alert.addButtonWithTitle(&NSString::from_str("Save"));
        alert.addButtonWithTitle(&NSString::from_str("Cancel"));
        let field = NSTextField::initWithFrame(
            NSTextField::alloc(self.mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(260.0, 24.0)),
        );
        field.setStringValue(&NSString::from_str(value));
        alert.setAccessoryView(Some(&field));
        alert.window().setInitialFirstResponder(Some(&field));
        NSApplication::sharedApplication(self.mtm).activate();
        let response = alert.runModal();
        (response == objc2_app_kit::NSAlertFirstButtonReturn).then(|| field.stringValue().to_string())
    }
}

fn accel(spec: &str) -> Option<Accelerator> {
    Accelerator::from_str(spec).ok()
}

/// "ctrl+alt+cmd+F" → "⌃⌥⌘F", for menu labels.
fn pretty(spec: &str) -> String {
    let mut mods = String::new();
    let mut key = String::new();
    for token in spec.split('+') {
        match token.trim().to_lowercase().as_str() {
            "ctrl" | "control" => mods.push('⌃'),
            "alt" | "option" => mods.push('⌥'),
            "shift" => mods.push('⇧'),
            "cmd" | "command" | "super" | "meta" => mods.push('⌘'),
            _ => key = token.trim().trim_start_matches("Key").trim_start_matches("Digit").to_uppercase(),
        }
    }
    // Apple's order is ⌃⌥⇧⌘.
    let order = ['⌃', '⌥', '⇧', '⌘'];
    let mut sorted: String = order.iter().filter(|c| mods.contains(**c)).collect();
    sorted.push_str(&key);
    sorted
}

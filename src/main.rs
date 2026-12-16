//! screenfreeze: a tiny macOS menu-bar app that freezes or blanks the audience screen.
//!
//! Freeze takes a snapshot of the audience display and shows it full-screen on top of
//! everything there, so the presenter can keep working (switch decks, leave the
//! presentation, open a terminal) without the audience seeing it. Blank does the same
//! with plain black, and Image with a picture chosen in the menu. Each has a global,
//! configurable shortcut; pressing it again lifts the overlay.

mod config;
mod overlay;
mod recorder;
mod screens;

use std::str::FromStr;
use std::sync::Mutex;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSApplication, NSOpenPanel};
use objc2_foundation::{NSArray, NSString};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::accelerator::Accelerator;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent};

use config::Config;
use overlay::Overlay;

/// Menu-bar point size of the status icon; the menu bar's own glyphs are about 13pt.
const ICON_POINTS: f64 = 18.0;

enum UserEvent {
    HotKey(GlobalHotKeyEvent),
    Menu(MenuEvent),
    Tray,
}

/// What can cover the audience screen.
#[derive(PartialEq, Clone, Copy, Debug)]
enum Action {
    Freeze,
    Blank,
    Image,
}

const ACTIONS: [Action; 3] = [Action::Freeze, Action::Blank, Action::Image];

impl Action {
    fn name(self) -> &'static str {
        match self {
            Action::Freeze => "Freeze",
            Action::Blank => "Blank",
            Action::Image => "Image",
        }
    }
    fn menu_label(self) -> &'static str {
        match self {
            Action::Freeze => "Freeze audience screen",
            Action::Blank => "Blank audience screen (black)",
            Action::Image => "Show image on audience screen",
        }
    }
    /// SF Symbol and label shown in the menu bar while this action is up.
    fn status(self) -> (&'static str, &'static str) {
        match self {
            Action::Freeze => ("snowflake", "FROZEN"),
            Action::Blank => ("rectangle.fill", "BLANK"),
            Action::Image => ("photo.fill", "IMAGE"),
        }
    }
}

/// The menu item and the registered hotkey of one action.
struct Slot {
    action: Action,
    item: MenuItem,
    set_item: MenuItem,
    hotkey: Option<HotKey>,
}

struct App {
    mtm: MainThreadMarker,
    cfg: Config,
    hotkeys: GlobalHotKeyManager,
    slots: Vec<Slot>,
    overlay: Overlay,
    active: Option<Action>,
    tray: TrayIcon,
    display_menu: Submenu,
    display_items: Vec<(CheckMenuItem, String)>,
    image_choose_item: MenuItem,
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

        let slots: Vec<Slot> = ACTIONS
            .iter()
            .map(|&action| Slot {
                action,
                item: MenuItem::new(action.menu_label(), true, None),
                set_item: MenuItem::new(format!("{} shortcut…", action.name()), true, None),
                hotkey: None,
            })
            .collect();
        let display_menu = Submenu::new("Audience display", true);
        let image_choose_item = MenuItem::new("Choose image…", true, None);
        let quit_item = MenuItem::new("Quit screenfreeze", true, None);

        let menu = Menu::new();
        for slot in &slots {
            menu.append(&slot.item).expect("menu");
        }
        menu.append_items(&[
            &PredefinedMenuItem::separator(),
            &display_menu,
            &image_choose_item,
            &PredefinedMenuItem::separator(),
        ])
        .expect("menu");
        for slot in &slots {
            menu.append(&slot.set_item).expect("menu");
        }
        menu.append_items(&[&PredefinedMenuItem::separator(), &quit_item]).expect("menu");

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("screenfreeze: freeze, blank or cover the audience screen")
            .build()
            .expect("status item");

        let mut app = App {
            mtm,
            cfg,
            hotkeys: GlobalHotKeyManager::new().expect("hotkey manager"),
            slots,
            overlay: Overlay::new(mtm),
            active: None,
            tray,
            display_menu,
            display_items: Vec::new(),
            image_choose_item,
            quit_item,
        };
        app.set_status("snowflake", "");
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
                let hit = self.slots.iter().find(|s| s.hotkey.map(|h| h.id()) == Some(e.id()));
                if let Some(action) = hit.map(|s| s.action) {
                    self.toggle(action);
                }
            }
            UserEvent::Tray => self.refresh_displays(),
            UserEvent::Menu(e) => {
                let id = e.id();
                if let Some(action) = self.slots.iter().find(|s| s.item.id() == id).map(|s| s.action) {
                    self.toggle(action);
                } else if let Some(action) =
                    self.slots.iter().find(|s| s.set_item.id() == id).map(|s| s.action)
                {
                    self.edit_shortcut(action);
                } else if id == self.image_choose_item.id() {
                    self.choose_image();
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

    /// Show the action's overlay, or lift it when that action is already showing.
    /// Another action's overlay is replaced.
    fn toggle(&mut self, action: Action) {
        if self.active == Some(action) {
            self.set_off();
            return;
        }
        let image = match action {
            Action::Blank => None,
            Action::Image => match self.image() {
                Some(img) => Some(img),
                None => return,
            },
            Action::Freeze => {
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
                None
            }
        };
        let Some(screen) = self.audience_screen() else { return };
        let image = if action == Action::Freeze {
            // Take the overlay away first, so the snapshot shows what is really there.
            self.overlay.hide();
            match screens::capture(&screen) {
                Ok(img) => Some(img),
                Err(msg) => {
                    self.set_off();
                    self.alert("Could not take a snapshot", &msg);
                    return;
                }
            }
        } else {
            image
        };
        self.overlay.show(&screen, image.as_deref());
        self.active = Some(action);
        let (symbol, label) = action.status();
        self.set_status(symbol, label);
    }

    /// The image for the Image action; asks for one the first time.
    fn image(&mut self) -> Option<Retained<objc2_app_kit::NSImage>> {
        if let Some(img) = self.cfg.image.as_deref().and_then(overlay::load_image) {
            return Some(img);
        }
        self.choose_image();
        self.cfg.image.as_deref().and_then(overlay::load_image)
    }

    /// The audience display, or a message saying why there is none.
    fn audience_screen(&mut self) -> Option<Retained<objc2_app_kit::NSScreen>> {
        let screen = screens::audience_screen(self.mtm, &self.cfg.display);
        if screen.is_none() {
            self.set_off();
            self.alert(
                "No audience screen",
                "Only one display is connected. screenfreeze covers the audience \
                 screen, so connect a projector, TV or other external display \
                 (AirPlay works too) and try again.",
            );
        }
        screen
    }

    fn set_off(&mut self) {
        self.overlay.hide();
        self.active = None;
        self.set_status("snowflake", "");
    }

    /// Show an SF Symbol, larger than the menu bar's text, and an optional label.
    fn set_status(&self, symbol: &str, label: &str) {
        use objc2_app_kit::{NSCellImagePosition, NSFontWeightMedium, NSImage, NSImageSymbolConfiguration};
        let Some(item) = self.tray.ns_status_item() else { return };
        let Some(button) = item.button(self.mtm) else { return };
        let config = NSImageSymbolConfiguration::configurationWithPointSize_weight(ICON_POINTS, unsafe {
            NSFontWeightMedium
        });
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            Some(&NSString::from_str("screenfreeze")),
        )
        .and_then(|i| i.imageWithSymbolConfiguration(&config));
        if let Some(image) = image {
            image.setTemplate(true);
            button.setImage(Some(&image));
            button.setImagePosition(NSCellImagePosition::ImageLeft);
        }
        let title = if label.is_empty() { String::new() } else { format!(" {label}") };
        button.setTitle(&NSString::from_str(&title));
    }

    fn unregister_hotkeys(&mut self) {
        for slot in &mut self.slots {
            if let Some(h) = slot.hotkey.take() {
                let _ = self.hotkeys.unregister(h);
            }
        }
    }

    fn register_hotkeys(&mut self) {
        self.unregister_hotkeys();
        let mut problems = Vec::new();
        for i in 0..self.slots.len() {
            let action = self.slots[i].action;
            let spec = self.cfg.shortcut(action.name()).to_string();
            let hotkey = self.register_one(&spec, action.name(), &mut problems);
            let slot = &mut self.slots[i];
            slot.hotkey = hotkey;
            slot.item.set_accelerator(accel(&spec)).ok();
            slot.set_item.set_text(format!("{} shortcut: {}…", action.name(), pretty(&spec)));
        }
        if !problems.is_empty() {
            self.alert("Shortcut not available", &problems.join("\n"));
        }
    }

    fn register_one(&self, spec: &str, what: &str, problems: &mut Vec<String>) -> Option<HotKey> {
        match HotKey::from_str(spec) {
            Ok(h) => match self.hotkeys.register(h) {
                Ok(()) => Some(h),
                Err(e) => {
                    problems.push(format!("{what} shortcut {} could not be registered: {e}", pretty(spec)));
                    None
                }
            },
            Err(e) => {
                problems.push(format!("{what} shortcut \"{spec}\" is not valid: {e}"));
                None
            }
        }
    }

    fn edit_shortcut(&mut self, action: Action) {
        let current = self.cfg.shortcut(action.name()).to_string();
        let info = "Press the new key combination now, then Save.\n\n\
             Use at least one of ⌃ Control, ⌥ Option or ⌘ Command (or a function key). \
             Plain keys and Shift+key are left out: the slide decks use those.";
        // Let the current shortcuts reach this dialog instead of firing.
        self.unregister_hotkeys();
        let answer = recorder::record(self.mtm, &format!("{} shortcut", action.name()), info, &current);
        if let Some(answer) = answer {
            if HotKey::from_str(&answer).is_ok() {
                self.cfg.set_shortcut(action.name(), answer);
                self.cfg.save();
            }
        }
        self.register_hotkeys();
    }

    fn choose_image(&mut self) {
        let panel = NSOpenPanel::openPanel(self.mtm);
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(false);
        panel.setMessage(Some(&NSString::from_str("Choose the image to show on the audience screen")));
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
            self.cfg.image = Some(path);
            self.cfg.save();
            self.refresh_image_menu();
        }
    }

    fn refresh_image_menu(&self) {
        let label = match &self.cfg.image {
            Some(p) => {
                let name = std::path::Path::new(p)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| p.clone());
                format!("Image: {name}…")
            }
            None => "Choose image…".to_string(),
        };
        self.image_choose_item.set_text(label);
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
}

fn accel(spec: &str) -> Option<Accelerator> {
    Accelerator::from_str(spec).ok()
}

/// "ctrl+alt+cmd+F" → "⌃⌥⌘F", for menu labels.
pub fn pretty(spec: &str) -> String {
    let mut mods = String::new();
    let mut key = String::new();
    for token in spec.split('+') {
        match token.trim().to_lowercase().as_str() {
            "ctrl" | "control" => mods.push('⌃'),
            "alt" | "option" => mods.push('⌥'),
            "shift" => mods.push('⇧'),
            "cmd" | "command" | "super" | "meta" => mods.push('⌘'),
            _ => {
                let k = token.trim();
                key = match k.to_lowercase().as_str() {
                    "arrowleft" => "←".into(),
                    "arrowright" => "→".into(),
                    "arrowup" => "↑".into(),
                    "arrowdown" => "↓".into(),
                    "space" => "Space".into(),
                    "enter" => "↩".into(),
                    "escape" => "⎋".into(),
                    "backspace" => "⌫".into(),
                    "tab" => "⇥".into(),
                    _ => k.trim_start_matches("Key").trim_start_matches("Digit").to_uppercase(),
                }
            }
        }
    }
    // Apple's order is ⌃⌥⇧⌘.
    let order = ['⌃', '⌥', '⇧', '⌘'];
    let mut sorted: String = order.iter().filter(|c| mods.contains(**c)).collect();
    sorted.push_str(&key);
    sorted
}

//! screenfreeze: a tiny macOS menu-bar app that freezes or blanks the audience screen.
//!
//! Freeze takes a snapshot of the audience display and shows it full-screen on top of
//! everything there, with frost creeping in from the edges, so the presenter can keep
//! working (switch decks, leave the presentation, open a terminal) without the audience
//! seeing it. Blank shows black with a flashlight resting in the corner, and the number
//! keys show up to ten pictures chosen in the menu. Every shortcut is configurable;
//! pressing it again lifts the overlay.

mod blind;
mod config;
mod login;
mod frost;
mod overlay;
mod recorder;
mod screens;
mod settings;

use std::str::FromStr;
use std::sync::Mutex;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSApplication, NSImage, NSOpenPanel, NSScreen};
use objc2_foundation::{NSArray, NSString};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::accelerator::Accelerator;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent};

use config::{Config, DIGITS};
use overlay::{Content, Overlay};

/// Menu-bar point size of the status icon; the menu bar's own glyphs are about 13pt.
const ICON_POINTS: f64 = 18.0;

enum UserEvent {
    HotKey(GlobalHotKeyEvent),
    Menu(MenuEvent),
    Tray,
    Settings(settings::Click),
}

/// What can cover the audience screen.
#[derive(PartialEq, Clone, Copy, Debug)]
enum Action {
    Freeze,
    Blank,
    /// The picture on this number key.
    Image(u8),
}

impl Action {
    /// SF Symbol and label shown in the menu bar while this action is up.
    fn status(self) -> (&'static str, String) {
        match self {
            Action::Freeze => ("snowflake", "FROZEN".into()),
            Action::Blank => ("flashlight.on.fill", "BLANK".into()),
            Action::Image(d) => ("photo.fill", format!("IMAGE {d}")),
        }
    }
}


/// What a shortcut dialog edits.
#[derive(Clone, Copy)]
enum ShortcutKind {
    Freeze,
    Blank,
    ImageModifiers,
}

struct App {
    mtm: MainThreadMarker,
    cfg: Config,
    hotkeys: GlobalHotKeyManager,
    registered: Vec<(HotKey, Action)>,
    overlay: Overlay,
    active: Option<Action>,
    tray: TrayIcon,
    freeze_item: MenuItem,
    blank_item: MenuItem,
    /// "Show picture N" items, one per number key.
    image_items: Vec<(u8, MenuItem)>,
    display_menu: Submenu,
    display_items: Vec<(CheckMenuItem, String)>,
    settings_item: MenuItem,
    quit_item: MenuItem,
    settings: settings::Settings,
}

fn main() {
    // `screenfreeze --render-frost DIR` writes frost frames as PNGs, to check the look
    // without a second display.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--render-frost") {
        let dir = args.get(2).map(String::as_str).unwrap_or(".");
        frost::render_frames(dir, 1920.0, 1080.0);
        return;
    }
    if args.get(1).map(String::as_str) == Some("--render-settings") {
        let mtm = MainThreadMarker::new().expect("main thread");
        let _app = NSApplication::sharedApplication(mtm);
        let path = args.get(2).map(String::as_str).unwrap_or("settings.png");
        settings::Settings::new(mtm).render(&Config::load(), path);
        return;
    }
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
    settings::on_click(move |c| {
        let _ = proxy.lock().unwrap().send_event(UserEvent::Settings(c));
    });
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
        let images_menu = Submenu::new("Show picture", true);
        let image_items: Vec<(u8, MenuItem)> = DIGITS
            .iter()
            .map(|&digit| {
                let item = MenuItem::new(format!("{digit}"), true, None);
                images_menu.append(&item).expect("menu");
                (digit, item)
            })
            .collect();
        let display_menu = Submenu::new("Audience display", true);
        let settings_item = MenuItem::new("Settings…", true, None);
        let quit_item = MenuItem::new("Quit screenfreeze", true, None);

        let menu = Menu::new();
        menu.append_items(&[
            &freeze_item,
            &blank_item,
            &images_menu,
            &PredefinedMenuItem::separator(),
            &display_menu,
            &settings_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ])
        .expect("menu");

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("screenfreeze: freeze, blank or cover the audience screen")
            .build()
            .expect("status item");

        let mut app = App {
            mtm,
            cfg,
            hotkeys: GlobalHotKeyManager::new().expect("hotkey manager"),
            registered: Vec::new(),
            overlay: Overlay::new(mtm),
            active: None,
            tray,
            freeze_item,
            blank_item,
            image_items,
            display_menu,
            display_items: Vec::new(),
            settings_item,
            quit_item,
            settings: settings::Settings::new(mtm),
        };
        app.set_status("snowflake", "");
        app.register_hotkeys();
        app.refresh_displays();
        app.refresh_images();

        if !screens::has_capture_permission() {
            // Ask up front, so the first Freeze in front of a class works.
            screens::request_capture_permission();
        }
        if let Ok(dir) = std::env::var("SCREENFREEZE_SHOTS") {
            app.take_shots(dir);
        } else {
            app.ask_open_at_login();
        }
        app
    }

    /// A development aid for the README: screenshot the Settings window and the open
    /// menu into `dir`, then quit. Run with SCREENFREEZE_SHOTS=dir.
    fn take_shots(&self, dir: String) {
        self.settings.show(&self.cfg);
        let window = self.settings.window_number();
        let tray = self.tray.clone();
        let mtm = self.mtm;
        let block = block2::RcBlock::new(move |_t: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            let _ = std::process::Command::new("/usr/sbin/screencapture")
                .args(["-x", "-l", &window.to_string(), &format!("{dir}/settings.png")])
                .status();
            for w in NSApplication::sharedApplication(mtm).windows() {
                w.orderOut(None);
            }
            if let Some(r) = tray.rect() {
                println!("tray rect {:?} {:?}", r.position, r.size);
            }
            // The menu runs its own loop until closed, so take its picture from another
            // thread, then quit from there.
            let dir = dir.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1200));
                let _ = std::process::Command::new("/usr/sbin/screencapture")
                    .args(["-x", "-m", &format!("{dir}/menu-screen.png")])
                    .status();
                std::process::exit(0);
            });
            // A plain backdrop, so whatever is on screen does not show through the menu.
            let backdrop = overlay::backdrop(mtm);
            #[allow(deprecated)]
            NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
            tray.show_menu();
            drop(backdrop);
        });
        unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0, false, &block) };
    }

    /// On the first run, ask once whether to open at login: a presenter wants the
    /// shortcuts to work without remembering to start the app before class.
    fn ask_open_at_login(&mut self) {
        if self.cfg.login_asked || !login::available() || login::enabled() {
            return;
        }
        self.cfg.login_asked = true;
        self.cfg.save();
        let alert = NSAlert::new(self.mtm);
        alert.setMessageText(&NSString::from_str("Open screenfreeze when you log in?"));
        alert.setInformativeText(&NSString::from_str(
            "Then the Freeze and Blank shortcuts always work, without starting the app first. \
             You can change this later in Settings, or in System Settings → General → Login Items.",
        ));
        alert.addButtonWithTitle(&NSString::from_str("Open at Login"));
        alert.addButtonWithTitle(&NSString::from_str("Not Now"));
        NSApplication::sharedApplication(self.mtm).activate();
        if alert.runModal() == objc2_app_kit::NSAlertFirstButtonReturn {
            if let Err(e) = login::set(true) {
                self.alert("Could not add the login item", &e);
            }
        }
    }

    /// Returns true when the app should quit.
    fn handle(&mut self, ev: UserEvent) -> bool {
        match ev {
            UserEvent::HotKey(e) => {
                if e.state() != HotKeyState::Pressed {
                    return false;
                }
                if let Some(&(_, action)) = self.registered.iter().find(|(h, _)| h.id() == e.id()) {
                    self.toggle(action);
                }
            }
            UserEvent::Tray => self.refresh_displays(),
            UserEvent::Menu(e) => return self.menu(e.id()),
            UserEvent::Settings(click) => self.settings_click(click),
        }
        false
    }

    fn menu(&mut self, id: &MenuId) -> bool {
        if id == self.freeze_item.id() {
            self.toggle(Action::Freeze);
        } else if id == self.blank_item.id() {
            self.toggle(Action::Blank);
        } else if id == self.settings_item.id() {
            self.settings.show(&self.cfg);
        } else if id == self.quit_item.id() {
            self.overlay.hide();
            return true;
        } else if let Some(&(digit, _)) = self.image_items.iter().find(|(_, i)| i.id() == id) {
            self.toggle(Action::Image(digit));
        } else if let Some((_, name)) = self.display_items.iter().find(|(i, _)| i.id() == id) {
            self.cfg.display = name.clone();
            self.cfg.save();
            self.refresh_displays();
        }
        false
    }

    fn settings_click(&mut self, click: settings::Click) {
        use settings::Click;
        match click {
            Click::ChangeFreeze => self.edit_shortcut(ShortcutKind::Freeze),
            Click::ChangeBlank => self.edit_shortcut(ShortcutKind::Blank),
            Click::ChangeImageModifiers => self.edit_shortcut(ShortcutKind::ImageModifiers),
            Click::ChooseImage(digit) => self.choose_image(digit),
            Click::FreezeEffect(i) => {
                if let Some((key, _)) = config::FREEZE_EFFECTS.get(i) {
                    self.cfg.freeze_effect = key.to_string();
                    self.cfg.save();
                }
            }
            Click::OpenAtLogin(on) => {
                if let Err(e) = login::set(on) {
                    self.alert("Could not change the login item", &e);
                }
                self.settings.refresh(&self.cfg);
            }
            Click::BlankObject(i) => {
                if let Some((key, _)) = config::BLANK_OBJECTS.get(i) {
                    self.cfg.blank_object = key.to_string();
                    self.cfg.save();
                }
            }
            Click::RemoveImage(digit) => {
                if self.active == Some(Action::Image(digit)) {
                    self.set_off();
                }
                self.cfg.set_image(digit, None);
                self.cfg.save();
                self.refresh_images();
            }
        }
    }

    /// Show the action's overlay, or lift it when that action is already showing.
    /// Another action's overlay is replaced.
    fn toggle(&mut self, action: Action) {
        if self.active == Some(action) {
            self.set_off();
            return;
        }
        let picture = match action {
            Action::Image(digit) => match self.image(digit) {
                Some(img) => Some(img),
                None => return,
            },
            Action::Freeze if !screens::has_capture_permission() => {
                screens::request_capture_permission();
                self.alert(
                    "Screen Recording permission needed",
                    "Freeze takes a snapshot of the audience screen. Allow screenfreeze under \
                     System Settings → Privacy & Security → Screen & System Audio Recording, \
                     then quit and start screenfreeze again.",
                );
                return;
            }
            _ => None,
        };
        let Some(screen) = self.audience_screen() else { return };
        match action {
            Action::Freeze => {
                // Take the overlay away first, so the snapshot shows what is really there.
                self.overlay.hide();
                match screens::capture(&screen) {
                    Ok(img) => self.overlay.show(&screen, Content::Frozen(&img, &self.cfg.freeze_effect)),
                    Err(msg) => {
                        self.set_off();
                        self.alert("Could not take a snapshot", &msg);
                        return;
                    }
                }
            }
            Action::Blank => {
                // Fade from what the audience sees now: the overlay already up, or a
                // fresh snapshot. Without Screen Recording permission, straight to black.
                // Instant black needs no snapshot: skip the capture, it costs a moment.
                let instant = self.cfg.blank_object == "instant";
                let start = if instant { None } else { self.overlay.picture() }.or_else(|| {
                    if instant || !screens::has_capture_permission() {
                        return None;
                    }
                    self.overlay.hide();
                    screens::capture(&screen).ok()
                });
                self.overlay.show(&screen, Content::Blank(start.as_deref(), &self.cfg.blank_object));
            }
            Action::Image(_) => {
                let img = picture.expect("loaded above");
                self.overlay.show(&screen, Content::Image(&img));
            }
        }
        self.active = Some(action);
        let (symbol, label) = action.status();
        self.set_status(symbol, &label);
    }

    /// The picture on a number key; asks for one when the key has none yet.
    fn image(&mut self, digit: u8) -> Option<Retained<NSImage>> {
        if let Some(img) = self.cfg.image(digit).and_then(overlay::load_image) {
            return Some(img);
        }
        self.choose_image(digit);
        self.cfg.image(digit).and_then(overlay::load_image)
    }

    /// The audience display, or a message saying why there is none.
    fn audience_screen(&mut self) -> Option<Retained<NSScreen>> {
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
        use objc2_app_kit::{NSCellImagePosition, NSFontWeightMedium, NSImageSymbolConfiguration};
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
        for (h, _) in self.registered.drain(..) {
            let _ = self.hotkeys.unregister(h);
        }
    }

    fn register_hotkeys(&mut self) {
        self.unregister_hotkeys();
        let mut problems = Vec::new();
        let mut wanted = vec![
            (self.cfg.freeze_shortcut.clone(), Action::Freeze),
            (self.cfg.blank_shortcut.clone(), Action::Blank),
        ];
        for digit in DIGITS {
            wanted.push((self.cfg.image_shortcut(digit), Action::Image(digit)));
        }
        for (spec, action) in wanted {
            match HotKey::from_str(&spec) {
                Ok(h) => match self.hotkeys.register(h) {
                    Ok(()) => self.registered.push((h, action)),
                    Err(e) => problems.push(format!("{} is taken by another app ({e})", pretty(&spec))),
                },
                Err(e) => problems.push(format!("\"{spec}\" is not a valid shortcut: {e}")),
            }
        }

        self.freeze_item.set_accelerator(accel(&self.cfg.freeze_shortcut)).ok();
        self.blank_item.set_accelerator(accel(&self.cfg.blank_shortcut)).ok();
        self.refresh_images();
        if !problems.is_empty() {
            self.alert("Shortcut not available", &problems.join("\n"));
        }
    }

    fn edit_shortcut(&mut self, kind: ShortcutKind) {
        let (title, info, current) = match kind {
            ShortcutKind::Freeze => ("Freeze shortcut", SHORTCUT_INFO.to_string(), self.cfg.freeze_shortcut.clone()),
            ShortcutKind::Blank => ("Blank shortcut", SHORTCUT_INFO.to_string(), self.cfg.blank_shortcut.clone()),
            ShortcutKind::ImageModifiers => (
                "Image shortcuts",
                "Hold the modifier keys you want and press any number key, then Save. \
                 Each number key then shows its own picture.\n\n\
                 Use at least one of ⌃ Control, ⌥ Option or ⌘ Command."
                    .to_string(),
                self.cfg.image_shortcut(1),
            ),
        };
        // Let the current shortcuts reach this dialog instead of firing.
        self.unregister_hotkeys();
        let answer = recorder::record(self.mtm, title, &info, &current);
        if let Some(answer) = answer.filter(|a| HotKey::from_str(a).is_ok()) {
            match kind {
                ShortcutKind::Freeze => self.cfg.freeze_shortcut = answer,
                ShortcutKind::Blank => self.cfg.blank_shortcut = answer,
                ShortcutKind::ImageModifiers => match answer.rsplit_once('+') {
                    Some((mods, key)) if key.starts_with("Digit") => self.cfg.image_modifiers = mods.to_string(),
                    _ => self.alert("Press a number key", "Image shortcuts are the modifiers plus a number key."),
                },
            }
            self.cfg.save();
        }
        self.register_hotkeys();
    }

    fn choose_image(&mut self, digit: u8) {
        let panel = NSOpenPanel::openPanel(self.mtm);
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(false);
        let message = format!(
            "Choose the picture for {} on the audience screen",
            pretty(&self.cfg.image_shortcut(digit))
        );
        panel.setMessage(Some(&NSString::from_str(&message)));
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
                self.alert("Could not open picture", &path);
                return;
            }
            self.cfg.set_image(digit, Some(path));
            self.cfg.save();
            self.refresh_images();
        }
    }

    /// Update the menu's picture list and the Settings window.
    fn refresh_images(&self) {
        for (digit, item) in &self.image_items {
            let shortcut = pretty(&self.cfg.image_shortcut(*digit));
            let path = self.cfg.image(*digit);
            let name = path
                .map(|p| {
                    std::path::Path::new(p)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| p.to_string())
                })
                .unwrap_or_else(|| "no picture".to_string());
            item.set_text(format!("{shortcut}   {name}"));
            item.set_enabled(path.is_some());
        }
        self.settings.refresh(&self.cfg);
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

const SHORTCUT_INFO: &str = "Press the new key combination now, then Save.\n\n\
     Use at least one of ⌃ Control, ⌥ Option or ⌘ Command (or a function key). \
     Plain keys and Shift+key are left out: the slide decks use those.";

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

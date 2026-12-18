//! The Settings window: the shortcuts, and the picture on each number key.

use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSButton, NSColor, NSFont, NSLineBreakMode, NSPopUpButton, NSTextField,
    NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};

use crate::config::{Config, BLANK_OBJECTS, DIGITS, FREEZE_EFFECTS};
use crate::pretty;

/// A click in the Settings window.
#[derive(Debug, Clone, Copy)]
pub enum Click {
    ChangeFreeze,
    ChangeBlank,
    ChangeImageModifiers,
    ChooseImage(u8),
    RemoveImage(u8),
    /// Index into FREEZE_EFFECTS.
    FreezeEffect(usize),
    /// Index into BLANK_OBJECTS.
    BlankObject(usize),
    /// The "Open at login" checkbox, with its new state.
    OpenAtLogin(bool),
}

impl Click {
    fn tag(self) -> isize {
        match self {
            Click::ChangeFreeze => 1,
            Click::ChangeBlank => 2,
            Click::ChangeImageModifiers => 3,
            Click::ChooseImage(d) => 100 + d as isize,
            Click::RemoveImage(d) => 200 + d as isize,
            Click::FreezeEffect(_) => 300,
            Click::BlankObject(_) => 301,
            Click::OpenAtLogin(_) => 302,
        }
    }
    fn from_tag(tag: isize, index: usize) -> Option<Click> {
        Some(match tag {
            300 => Click::FreezeEffect(index),
            301 => Click::BlankObject(index),
            302 => Click::OpenAtLogin(index == 1),
            1 => Click::ChangeFreeze,
            2 => Click::ChangeBlank,
            3 => Click::ChangeImageModifiers,
            100..=109 => Click::ChooseImage((tag - 100) as u8),
            200..=209 => Click::RemoveImage((tag - 200) as u8),
            _ => return None,
        })
    }
}

type Sink = Box<dyn Fn(Click) + Send>;
static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();

/// Where clicks go; set once at start-up.
pub fn on_click(f: impl Fn(Click) + Send + 'static) {
    let _ = SINK.set(Mutex::new(Box::new(f)));
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ScreenfreezeSettingsTarget"]
    struct Target;

    impl Target {
        #[unsafe(method(clicked:))]
        fn clicked(&self, sender: &NSButton) {
            // Pop-up menus report the chosen entry; buttons have none.
            // Pop-up menus report the chosen entry, the checkbox its state; buttons nothing.
            let index: isize = match sender.tag() {
                302 => sender.state(),
                300.. => unsafe { msg_send![sender, indexOfSelectedItem] },
                _ => 0,
            };
            if let (Some(click), Some(sink)) = (Click::from_tag(sender.tag(), index.max(0) as usize), SINK.get()) {
                (sink.lock().unwrap())(click);
            }
        }
    }
);

const WIDTH: f64 = 560.0;
const ROW: f64 = 30.0;
const MARGIN: f64 = 20.0;

pub struct Settings {
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    _target: Retained<Target>,
    freeze_label: Retained<NSTextField>,
    blank_label: Retained<NSTextField>,
    images_label: Retained<NSTextField>,
    freeze_effect: Retained<NSPopUpButton>,
    blank_object: Retained<NSPopUpButton>,
    open_at_login: Retained<NSButton>,
    /// Per number key: its shortcut, its file name, its Remove button.
    image_rows: Vec<(u8, Retained<NSTextField>, Retained<NSTextField>, Retained<NSButton>, Retained<NSButton>)>,
}

impl Settings {
    pub fn new(mtm: MainThreadMarker) -> Settings {
        let shortcut_rows = 3.0;
        let fun_rows = 2.0;
        let height = MARGIN * 2.0
            + ROW + 12.0
            + 28.0 + shortcut_rows * ROW + 24.0
            + 28.0 + fun_rows * ROW + 24.0
            + 28.0 + DIGITS.len() as f64 * ROW;
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, height));
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str("screenfreeze Settings"));
        let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
        let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };

        // Laid out from the top down; AppKit's y grows upward.
        let mut y = height - MARGIN;
        let header = |text: &str, y: f64| {
            let l = label(mtm, text);
            l.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
            l.setFrame(NSRect::new(NSPoint::new(MARGIN, y - 20.0), NSSize::new(WIDTH - 2.0 * MARGIN, 20.0)));
            view.addSubview(&l);
        };
        let button = |title: &str, click: Click, x: f64, w: f64, y: f64| {
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(&target as &AnyObject),
                    Some(sel!(clicked:)),
                    mtm,
                )
            };
            b.setTag(click.tag());
            b.setFrame(NSRect::new(NSPoint::new(x, y - 26.0), NSSize::new(w, 28.0)));
            view.addSubview(&b);
            b
        };
        let text = |s: &str, x: f64, w: f64, y: f64, dim: bool| {
            let l = label(mtm, s);
            l.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
            if dim {
                l.setTextColor(Some(&NSColor::secondaryLabelColor()));
            }
            l.setFrame(NSRect::new(NSPoint::new(x, y - 22.0), NSSize::new(w, 18.0)));
            view.addSubview(&l);
            l
        };

        let open_at_login = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str("Open screenfreeze when you log in"),
                Some(&target as &AnyObject),
                Some(sel!(clicked:)),
                mtm,
            )
        };
        open_at_login.setTag(Click::OpenAtLogin(false).tag());
        open_at_login.setFrame(NSRect::new(NSPoint::new(MARGIN, y - 24.0), NSSize::new(WIDTH - 2.0 * MARGIN, 22.0)));
        open_at_login.setEnabled(crate::login::available());
        view.addSubview(&open_at_login);
        y -= ROW + 12.0;

        header("Shortcuts", y);
        y -= 28.0;
        let shortcut_row = |name: &str, click: Click, y: f64| {
            text(name, MARGIN, 140.0, y, false);
            let value = text("", MARGIN + 150.0, 200.0, y, false);
            button("Change…", click, WIDTH - MARGIN - 110.0, 110.0, y);
            value
        };
        let freeze_label = shortcut_row("Freeze", Click::ChangeFreeze, y);
        y -= ROW;
        let blank_label = shortcut_row("Blank", Click::ChangeBlank, y);
        y -= ROW;
        let images_label = shortcut_row("Pictures", Click::ChangeImageModifiers, y);
        y -= ROW + 24.0;

        header("Effects", y);
        y -= 28.0;
        let popup = |name: &str, entries: &[(&str, &str)], click: Click, y: f64| {
            text(name, MARGIN, 140.0, y, false);
            let p = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::new(NSPoint::new(MARGIN + 146.0, y - 26.0), NSSize::new(240.0, 28.0)),
                false,
            );
            for (_, label) in entries {
                p.addItemWithTitle(&NSString::from_str(label));
            }
            p.setTag(click.tag());
            unsafe {
                p.setTarget(Some(&target as &AnyObject));
                p.setAction(Some(sel!(clicked:)));
            }
            view.addSubview(&p);
            p
        };
        let freeze_effect = popup("Freeze shows", &FREEZE_EFFECTS, Click::FreezeEffect(0), y);
        y -= ROW;
        let blank_object = popup("Blank shows", &BLANK_OBJECTS, Click::BlankObject(0), y);
        y -= ROW + 24.0;

        header("Pictures for the number keys", y);
        y -= 28.0;
        let mut image_rows = Vec::new();
        for digit in DIGITS {
            let key = text("", MARGIN, 80.0, y, false);
            let name = text("", MARGIN + 90.0, WIDTH - 2.0 * MARGIN - 90.0 - 210.0, y, true);
            let choose = button("Choose…", Click::ChooseImage(digit), WIDTH - MARGIN - 200.0, 110.0, y);
            let remove = button("Remove", Click::RemoveImage(digit), WIDTH - MARGIN - 88.0, 88.0, y);
            image_rows.push((digit, key, name, choose, remove));
            y -= ROW;
        }

        window.setContentView(Some(&view));
        window.center();
        Settings {
            mtm,
            window,
            _target: target,
            freeze_label,
            blank_label,
            images_label,
            freeze_effect,
            blank_object,
            open_at_login,
            image_rows,
        }
    }

    /// Show the current settings.
    pub fn refresh(&self, cfg: &Config) {
        set(&self.freeze_label, &pretty(&cfg.freeze_shortcut));
        set(&self.blank_label, &pretty(&cfg.blank_shortcut));
        let mods = pretty(&cfg.image_modifiers);
        set(&self.images_label, &format!("{mods}1 … {mods}0"));
        let pick = |p: &NSPopUpButton, entries: &[(&str, &str)], value: &str| {
            let i = entries.iter().position(|(k, _)| *k == value).unwrap_or(0);
            p.selectItemAtIndex(i as isize);
        };
        pick(&self.freeze_effect, &FREEZE_EFFECTS, &cfg.freeze_effect);
        pick(&self.blank_object, &BLANK_OBJECTS, &cfg.blank_object);
        self.open_at_login.setState(crate::login::enabled() as isize);
        for (digit, key, name, choose, remove) in &self.image_rows {
            set(key, &pretty(&cfg.image_shortcut(*digit)));
            let path = cfg.image(*digit);
            let file = path
                .map(|p| {
                    std::path::Path::new(p)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| p.to_string())
                })
                .unwrap_or_else(|| "No picture".to_string());
            set(name, &file);
            choose.setTitle(&NSString::from_str(if path.is_some() { "Change…" } else { "Choose…" }));
            remove.setEnabled(path.is_some());
        }
    }

    /// Write the window's contents as a PNG (a development aid).
    pub fn render(&self, cfg: &Config, path: &str) {
        use objc2_app_kit::NSBitmapImageFileType;
        use objc2_foundation::NSDictionary;
        self.refresh(cfg);
        let Some(view) = self.window.contentView() else { return };
        let bounds = view.bounds();
        let Some(rep) = view.bitmapImageRepForCachingDisplayInRect(bounds) else { return };
        view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        if let Some(png) = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) } {
            let _ = std::fs::write(path, png.to_vec());
        }
    }

    pub fn window_number(&self) -> isize {
        self.window.windowNumber()
    }

    pub fn show(&self, cfg: &Config) {
        self.refresh(cfg);
        // Chosen from the menu-bar menu, this runs while the menu is still closing. A
        // menu-bar app is not active then, and macOS may ignore a polite activate(),
        // leaving the window behind other apps until something else activates us. So
        // wait for the menu to close, then insist.
        let window = self.window.clone();
        let mtm = self.mtm;
        let block = block2::RcBlock::new(move |_t: std::ptr::NonNull<objc2_foundation::NSTimer>| {
            if !window.isVisible() {
                window.center();
            }
            #[allow(deprecated)]
            NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
            window.makeKeyAndOrderFront(None);
            window.orderFrontRegardless();
        });
        unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.05, false, &block) };
    }
}

fn label(mtm: MainThreadMarker, s: &str) -> Retained<NSTextField> {
    NSTextField::labelWithString(&NSString::from_str(s), mtm)
}

fn set(field: &NSTextField, s: &str) {
    field.setStringValue(&NSString::from_str(s));
}

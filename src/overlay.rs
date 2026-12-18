//! The full-screen window that covers the audience display.
//!
//! Three image views are stacked in it: the picture (snapshot or chosen image), the
//! frost that grows over a frozen screen, and the flashlight that rests on a blank one.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::Instant;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{AllocAnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSImage, NSImageAlignment, NSImageScaling, NSImageView, NSScreen,
    NSScreenSaverWindowLevel, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSData, NSPoint, NSRect, NSSize, NSString, NSTimer};

use crate::blind;
use crate::frost::Frost;

/// Objects that can rest on the bottom edge of a blanked screen: their key in the
/// settings, the picture, its share of the screen's width, and the gap to the right edge.
const BLANK_OBJECTS: [(&str, &[u8], f64, f64); 2] = [
    ("flashlight", include_bytes!("../assets/flashlight.png"), 0.42, 0.015),
    ("cat", include_bytes!("../assets/cat.png"), 0.20, 0.04),
];
/// How long the frost takes to creep in.
const FROST_SECONDS: f64 = 2.2;

pub enum Content<'a> {
    /// The snapshot, and the frost style: "big", "small" or "none".
    Frozen(&'a NSImage, &'a str),
    /// Black, with the named object resting on it; given what the screen showed, it
    /// fades from that to black first.
    Blank(Option<&'a NSImage>, &'a str),
    Image(&'a NSImage),
}

/// How long Blank takes to fade to black.
const FADE_SECONDS: f64 = 1.0;
/// How long pulling down the roller blind takes.
const BLIND_SECONDS: f64 = 3.0;
/// How much of the blind can still be seen once it is down and the room is dark.
const DARK_ALPHA: f64 = 0.07;

pub struct Overlay {
    window: Retained<NSWindow>,
    picture: Retained<NSImageView>,
    frost: Retained<NSImageView>,
    decor: Retained<NSImageView>,
    objects: Vec<(&'static str, Retained<NSImage>, f64, f64)>,
    timer: RefCell<Option<Retained<NSTimer>>>,
    /// Black, over everything; its alpha darkens the whole screen evenly.
    shade: Retained<NSImageView>,
}

fn image_view(mtm: MainThreadMarker, frame: NSRect) -> Retained<NSImageView> {
    let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), frame);
    view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    view
}

impl Overlay {
    pub fn new(mtm: MainThreadMarker) -> Overlay {
        let frame = NSScreen::mainScreen(mtm).map(|s| s.frame()).unwrap_or_default();
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        // Above everything, full-screen apps (a presented deck) included, on every Space.
        window.setLevel(NSScreenSaverWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        window.setIgnoresMouseEvents(true);
        window.setOpaque(true);
        window.setHasShadow(false);
        window.setBackgroundColor(Some(&NSColor::blackColor()));

        let container = NSView::initWithFrame(NSView::alloc(mtm), frame);
        let picture = image_view(mtm, frame);
        let frost = image_view(mtm, frame);
        frost.setImageScaling(NSImageScaling::ScaleAxesIndependently);
        let decor = image_view(mtm, frame);
        container.addSubview(&picture);
        container.addSubview(&frost);
        container.addSubview(&decor);
        let shade = image_view(mtm, frame);
        shade.setImageScaling(NSImageScaling::ScaleAxesIndependently);
        let black = RcBlock::new(|r: NSRect| -> objc2::runtime::Bool {
            NSColor::blackColor().setFill();
            objc2_app_kit::NSBezierPath::fillRect(r);
            objc2::runtime::Bool::YES
        });
        shade.setImage(Some(&NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(8.0, 8.0), false, &black)));
        shade.setAlphaValue(0.0);
        container.addSubview(&shade);
        window.setContentView(Some(&container));

        let objects = BLANK_OBJECTS
            .iter()
            .filter_map(|(name, png, width, margin)| {
                NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png)).map(|img| (*name, img, *width, *margin))
            })
            .collect();
        Overlay { window, picture, frost, decor, objects, timer: RefCell::new(None), shade }
    }

    /// What the overlay shows right now, when it is up: the starting point for a fade.
    pub fn picture(&self) -> Option<Retained<NSImage>> {
        if self.window.isVisible() { self.picture.image() } else { None }
    }

    pub fn show(&self, screen: &NSScreen, content: Content) {
        self.stop_frost();
        self.picture.setAlphaValue(1.0);
        self.decor.setAlphaValue(1.0);
        self.frost.setAlphaValue(1.0);
        self.shade.setAlphaValue(0.0);
        let frame = screen.frame();
        self.shade.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), frame.size));
        let local = NSRect::new(NSPoint::new(0.0, 0.0), frame.size);
        self.picture.setFrame(local);
        self.frost.setFrame(local);
        self.frost.setImage(None);
        self.frost.setImageScaling(NSImageScaling::ScaleAxesIndependently);
        self.frost.setImageAlignment(NSImageAlignment::AlignCenter);
        self.decor.setImage(None);

        match content {
            Content::Frozen(img, effect) => {
                self.picture.setImage(Some(img));
                if effect != "none" {
                    self.start_frost(frame.size, effect == "small");
                }
            }
            Content::Image(img) => self.picture.setImage(Some(img)),
            Content::Blank(_, "instant") => self.picture.setImage(None),
            Content::Blank(start, "blind") => {
                self.picture.setImage(start);
                self.start_blind(frame.size);
            }
            Content::Blank(start, object) => {
                self.picture.setImage(start);
                if let Some((_, img, share, margin)) = self.objects.iter().find(|(n, ..)| *n == object) {
                    // Resting on the bottom edge of the frame, at the right.
                    let size = img.size();
                    let w = frame.size.width * share;
                    let h = w * size.height / size.width;
                    self.decor.setFrame(NSRect::new(
                        NSPoint::new(frame.size.width - w - frame.size.width * margin, 0.0),
                        NSSize::new(w, h),
                    ));
                    self.decor.setImage(Some(img));
                }
                if start.is_some() {
                    self.start_fade();
                }
            }
        }
        self.window.setFrame_display(frame, true);
        self.window.orderFrontRegardless();
    }

    pub fn hide(&self) {
        self.stop_frost();
        self.window.orderOut(None);
        self.picture.setImage(None);
        self.frost.setImage(None);
        self.decor.setImage(None);
    }

    fn start_frost(&self, size: NSSize, small: bool) {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(42);
        let frost = Rc::new(if small {
            Frost::small(size.width, size.height, seed)
        } else {
            Frost::new(size.width, size.height, seed)
        });
        let view = self.frost.clone();
        let started = Instant::now();
        let block = RcBlock::new(move |timer: NonNull<NSTimer>| {
            let p = (started.elapsed().as_secs_f64() / FROST_SECONDS).min(1.0);
            let eased = 1.0 - (1.0 - p).powi(3);
            view.setImage(Some(&frost.image(eased)));
            if p >= 1.0 {
                unsafe { timer.as_ref() }.invalidate();
            }
        });
        let fps = if small { 60.0 } else { 30.0 };
        let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / fps, true, &block) };
        *self.timer.borrow_mut() = Some(timer);
    }

    /// Pull a roller blind down over the screen. The fabric (the frost view, unused in
    /// Blank) is shown bottom-aligned in a view that grows down from the cassette.
    fn start_blind(&self, size: NSSize) {
        let (w, h) = (size.width, size.height);
        let cassette = blind::cassette(w);
        self.decor.setImageScaling(NSImageScaling::ScaleAxesIndependently);
        self.decor.setFrame(NSRect::new(NSPoint::new(0.0, h - blind::CASSETTE), NSSize::new(w, blind::CASSETTE)));
        self.decor.setImage(Some(&cassette));

        let fabric_view = self.frost.clone();
        fabric_view.setImageScaling(NSImageScaling::ScaleNone);
        fabric_view.setImageAlignment(NSImageAlignment::AlignBottom);
        fabric_view.setImage(Some(&blind::fabric(w, h)));
        let place = move |v: &NSImageView, down: f64| {
            let shown = (h - blind::CASSETTE) * down;
            v.setFrame(NSRect::new(NSPoint::new(0.0, h - blind::CASSETTE - shown), NSSize::new(w, shown)));
        };
        place(&fabric_view, 0.0);
        let shade = self.shade.clone();
        let started = Instant::now();
        let block = RcBlock::new(move |timer: NonNull<NSTimer>| {
            let t = started.elapsed().as_secs_f64();
            let p = (t / BLIND_SECONDS).min(1.0);
            let down = blind::drop(p);
            place(&fabric_view, down);
            // Less and less light gets in as the blind comes down: the whole screen,
            // blind included, darkens with it until only a trace of the blind is left.
            shade.setAlphaValue((1.0 - DARK_ALPHA) * down.min(1.0));
            if p >= 1.0 {
                unsafe { timer.as_ref() }.invalidate();
            }
        });
        let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / 60.0, true, &block) };
        *self.timer.borrow_mut() = Some(timer);
    }

    /// Dim the picture to black, then let the flashlight come on.
    fn start_fade(&self) {
        let picture = self.picture.clone();
        let decor = self.decor.clone();
        decor.setAlphaValue(0.0);
        let started = Instant::now();
        let block = RcBlock::new(move |timer: NonNull<NSTimer>| {
            let p = (started.elapsed().as_secs_f64() / FADE_SECONDS).min(1.0);
            picture.setAlphaValue(1.0 - p * p * (3.0 - 2.0 * p));
            decor.setAlphaValue(((p - 0.6) / 0.4).clamp(0.0, 1.0));
            if p >= 1.0 {
                picture.setImage(None);
                unsafe { timer.as_ref() }.invalidate();
            }
        });
        let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / 60.0, true, &block) };
        *self.timer.borrow_mut() = Some(timer);
    }

    fn stop_frost(&self) {
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.invalidate();
        }
    }
}

pub fn load_image(path: &str) -> Option<Retained<NSImage>> {
    NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(path))
}

/// A plain dark window over the main screen, below the menu bar and menus (for README
/// screenshots).
pub fn backdrop(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let screen = NSScreen::mainScreen(mtm).expect("a screen");
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            screen.visibleFrame(),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(0.16, 0.18, 0.22, 1.0)));
    window.setLevel(objc2_app_kit::NSFloatingWindowLevel);
    window.orderFrontRegardless();
    window
}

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
    NSBackingStoreType, NSColor, NSImage, NSImageScaling, NSImageView, NSScreen,
    NSScreenSaverWindowLevel, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSData, NSPoint, NSRect, NSSize, NSString, NSTimer};

use crate::frost::Frost;

const FLASHLIGHT_PNG: &[u8] = include_bytes!("../assets/flashlight.png");
/// The flashlight picture (beam included) is this share of the screen's width.
const FLASHLIGHT_WIDTH: f64 = 0.42;
/// How long the frost takes to creep in.
const FROST_SECONDS: f64 = 2.2;

pub enum Content<'a> {
    Frozen(&'a NSImage),
    /// Black; given what the screen showed, it fades from that to black first.
    Blank(Option<&'a NSImage>),
    Image(&'a NSImage),
}

/// How long Blank takes to fade to black.
const FADE_SECONDS: f64 = 1.0;

pub struct Overlay {
    window: Retained<NSWindow>,
    picture: Retained<NSImageView>,
    frost: Retained<NSImageView>,
    decor: Retained<NSImageView>,
    flashlight: Option<Retained<NSImage>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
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
        window.setContentView(Some(&container));

        let flashlight = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(FLASHLIGHT_PNG));
        Overlay { window, picture, frost, decor, flashlight, timer: RefCell::new(None) }
    }

    /// What the overlay shows right now, when it is up: the starting point for a fade.
    pub fn picture(&self) -> Option<Retained<NSImage>> {
        if self.window.isVisible() { self.picture.image() } else { None }
    }

    pub fn show(&self, screen: &NSScreen, content: Content) {
        self.stop_frost();
        self.picture.setAlphaValue(1.0);
        self.decor.setAlphaValue(1.0);
        let frame = screen.frame();
        let local = NSRect::new(NSPoint::new(0.0, 0.0), frame.size);
        self.picture.setFrame(local);
        self.frost.setFrame(local);
        self.frost.setImage(None);
        self.decor.setImage(None);

        match content {
            Content::Frozen(img) => {
                self.picture.setImage(Some(img));
                self.start_frost(frame.size);
            }
            Content::Image(img) => self.picture.setImage(Some(img)),
            Content::Blank(start) => {
                self.picture.setImage(start);
                if let Some(flashlight) = &self.flashlight {
                    // Resting on the bottom edge of the frame, at the right.
                    let size = flashlight.size();
                    let w = frame.size.width * FLASHLIGHT_WIDTH;
                    let h = w * size.height / size.width;
                    let margin = frame.size.width * 0.015;
                    self.decor.setFrame(NSRect::new(
                        NSPoint::new(frame.size.width - w - margin, 0.0),
                        NSSize::new(w, h),
                    ));
                    self.decor.setImage(Some(flashlight));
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

    fn start_frost(&self, size: NSSize) {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(42);
        let frost = Rc::new(Frost::new(size.width, size.height, seed));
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
        let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / 30.0, true, &block) };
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

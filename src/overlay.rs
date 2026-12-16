//! The full-screen window that covers the audience display.

use objc2::rc::Retained;
use objc2::{AllocAnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSImage, NSImageScaling, NSImageView, NSScreen,
    NSScreenSaverWindowLevel, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::NSString;

pub struct Overlay {
    window: Retained<NSWindow>,
    view: Retained<NSImageView>,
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

        let view = NSImageView::initWithFrame(NSImageView::alloc(mtm), frame);
        view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        window.setContentView(Some(&view));
        Overlay { window, view }
    }

    pub fn show(&self, screen: &NSScreen, image: Option<&NSImage>) {
        self.view.setImage(image);
        self.window.setFrame_display(screen.frame(), true);
        self.window.orderFrontRegardless();
    }

    pub fn hide(&self) {
        self.window.orderOut(None);
        self.view.setImage(None);
    }
}

pub fn load_image(path: &str) -> Option<Retained<NSImage>> {
    NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(path))
}

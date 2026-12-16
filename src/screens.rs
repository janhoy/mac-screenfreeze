//! Finding the audience display, and taking a snapshot of it.

use std::process::Command;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSImage, NSScreen};
use objc2_foundation::{NSNumber, NSString};

use crate::config::AUTO;
use crate::overlay::load_image;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGDisplayIsBuiltin(display: u32) -> u32;
}

pub fn has_capture_permission() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

pub fn request_capture_permission() {
    unsafe {
        CGRequestScreenCaptureAccess();
    }
}

fn display_id(screen: &NSScreen) -> Option<u32> {
    let desc = screen.deviceDescription();
    let value = desc.objectForKey(&NSString::from_str("NSScreenNumber"))?;
    let number = value.downcast::<NSNumber>().ok()?;
    Some(number.unsignedIntValue())
}

fn is_builtin(screen: &NSScreen) -> bool {
    display_id(screen).is_some_and(|id| unsafe { CGDisplayIsBuiltin(id) } != 0)
}

pub fn screen_names(mtm: MainThreadMarker) -> Vec<String> {
    NSScreen::screens(mtm).iter().map(|s| s.localizedName().to_string()).collect()
}

/// The display the audience sees: the one named in the settings when it is connected,
/// otherwise the first external display, otherwise any display that does not hold the
/// menu bar. None with a single display: covering the presenter's only screen would
/// leave them looking at a picture of their desktop that ignores every click.
pub fn audience_screen(mtm: MainThreadMarker, wanted: &str) -> Option<Retained<NSScreen>> {
    let screens = NSScreen::screens(mtm).to_vec();
    if screens.len() <= 1 {
        return None;
    }
    Some(pick(&screens, wanted))
}

fn pick(screens: &[Retained<NSScreen>], wanted: &str) -> Retained<NSScreen> {
    if wanted != AUTO {
        if let Some(s) = screens.iter().find(|s| s.localizedName().to_string() == wanted) {
            return s.clone();
        }
    }
    let external: Vec<_> = screens.iter().filter(|s| !is_builtin(s)).collect();
    match external.as_slice() {
        [only] => (*only).clone(),
        // Several external displays: skip the one with the menu bar (screens[0]).
        [_, ..] => external
            .iter()
            .find(|s| display_id(s) != display_id(&screens[0]))
            .map(|s| (*s).clone())
            .unwrap_or_else(|| screens[1].clone()),
        [] => screens[1].clone(),
    }
}

/// Take a snapshot of the screen with macOS's own screencapture tool.
pub fn capture(screen: &NSScreen) -> Result<Retained<NSImage>, String> {
    // Let the window server drop the overlay before the snapshot.
    std::thread::sleep(Duration::from_millis(120));

    // screencapture -R takes points, with the origin at the top left of the main
    // display; AppKit puts the origin at the bottom left.
    let primary_height = {
        let mtm = MainThreadMarker::new().expect("main thread");
        NSScreen::screens(mtm).iter().next().map(|s| s.frame().size.height).unwrap_or(0.0)
    };
    let f = screen.frame();
    let x = f.origin.x.round() as i64;
    let y = (primary_height - (f.origin.y + f.size.height)).round() as i64;
    let w = f.size.width.round() as i64;
    let h = f.size.height.round() as i64;

    let path = std::env::temp_dir().join("screenfreeze-snapshot.png");
    let _ = std::fs::remove_file(&path);
    let status = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-t", "png", "-R", &format!("{x},{y},{w},{h}")])
        .arg(&path)
        .status()
        .map_err(|e| format!("could not run screencapture: {e}"))?;
    if !status.success() {
        return Err(format!("screencapture failed ({status})"));
    }
    load_image(&path.to_string_lossy()).ok_or_else(|| "the snapshot could not be read".to_string())
}

//! A dialog that records a shortcut: press the combination, and it is shown as ⌃⌥⌘F.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSEvent, NSEventMask, NSEventModifierFlags,
    NSScreenSaverWindowLevel, NSTextAlignment, NSTextField,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

/// Show the dialog. Returns a spec such as "ctrl+alt+cmd+KeyF", or None on Cancel.
pub fn record(mtm: MainThreadMarker, title: &str, info: &str, current: &str) -> Option<String> {
    let alert = NSAlert::new(mtm);
    alert.window().setLevel(NSScreenSaverWindowLevel + 1);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(info));
    alert.addButtonWithTitle(&NSString::from_str("Save"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));

    let field = NSTextField::labelWithString(&NSString::from_str(&crate::pretty(current)), mtm);
    field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(260.0, 32.0)));
    field.setAlignment(NSTextAlignment::Center);
    field.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(22.0)));
    alert.setAccessoryView(Some(&field));

    let recorded: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let rec = recorded.clone();
    let shown = field.clone();
    // A key with at least one modifier is the new shortcut and is swallowed; plain
    // Return and Escape still reach the dialog's buttons.
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        let event_ref = unsafe { event.as_ref() };
        if let Some(spec) = spec_for(event_ref) {
            shown.setStringValue(&NSString::from_str(&crate::pretty(&spec)));
            *rec.borrow_mut() = Some(spec);
            return std::ptr::null_mut();
        }
        event.as_ptr()
    });
    let monitor =
        unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler) };

    NSApplication::sharedApplication(mtm).activate();
    let response = alert.runModal();
    if let Some(m) = monitor {
        unsafe { NSEvent::removeMonitor(&m) };
    }
    if response != NSAlertFirstButtonReturn {
        return None;
    }
    let spec = recorded.borrow().clone();
    // Save without pressing anything keeps the current shortcut.
    Some(spec.unwrap_or_else(|| current.to_string()))
}

fn spec_for(event: &NSEvent) -> Option<String> {
    let flags = event.modifierFlags();
    let mut parts = Vec::new();
    if flags.contains(NSEventModifierFlags::Control) {
        parts.push("ctrl");
    }
    if flags.contains(NSEventModifierFlags::Option) {
        parts.push("alt");
    }
    if flags.contains(NSEventModifierFlags::Shift) {
        parts.push("shift");
    }
    if flags.contains(NSEventModifierFlags::Command) {
        parts.push("cmd");
    }
    let key = key_name(event.keyCode())?;
    // Function keys may stand alone; anything else needs a modifier other than Shift,
    // since the decks use plain keys and Shift+key.
    let is_fkey = key.starts_with('F') && key.len() > 1 && key[1..].chars().all(|c| c.is_ascii_digit());
    let strong_modifier = parts.iter().any(|p| *p != "shift");
    if !strong_modifier && !is_fkey {
        return None;
    }
    parts.push(key);
    Some(parts.join("+"))
}

/// macOS virtual key codes (kVK_*) to the key names global-hotkey parses.
fn key_name(code: u16) -> Option<&'static str> {
    Some(match code {
        0x00 => "KeyA", 0x0B => "KeyB", 0x08 => "KeyC", 0x02 => "KeyD", 0x0E => "KeyE",
        0x03 => "KeyF", 0x05 => "KeyG", 0x04 => "KeyH", 0x22 => "KeyI", 0x26 => "KeyJ",
        0x28 => "KeyK", 0x25 => "KeyL", 0x2E => "KeyM", 0x2D => "KeyN", 0x1F => "KeyO",
        0x23 => "KeyP", 0x0C => "KeyQ", 0x0F => "KeyR", 0x01 => "KeyS", 0x11 => "KeyT",
        0x20 => "KeyU", 0x09 => "KeyV", 0x0D => "KeyW", 0x07 => "KeyX", 0x10 => "KeyY",
        0x06 => "KeyZ",
        0x1D => "Digit0", 0x12 => "Digit1", 0x13 => "Digit2", 0x14 => "Digit3", 0x15 => "Digit4",
        0x17 => "Digit5", 0x16 => "Digit6", 0x1A => "Digit7", 0x1C => "Digit8", 0x19 => "Digit9",
        0x7A => "F1", 0x78 => "F2", 0x63 => "F3", 0x76 => "F4", 0x60 => "F5", 0x61 => "F6",
        0x62 => "F7", 0x64 => "F8", 0x65 => "F9", 0x6D => "F10", 0x67 => "F11", 0x6F => "F12",
        0x69 => "F13", 0x6B => "F14", 0x71 => "F15", 0x6A => "F16", 0x40 => "F17", 0x4F => "F18",
        0x50 => "F19", 0x5A => "F20",
        0x31 => "Space", 0x24 => "Enter", 0x30 => "Tab", 0x35 => "Escape", 0x33 => "Backspace",
        0x7B => "ArrowLeft", 0x7C => "ArrowRight", 0x7D => "ArrowDown", 0x7E => "ArrowUp",
        0x73 => "Home", 0x77 => "End", 0x74 => "PageUp", 0x79 => "PageDown",
        0x18 => "Equal", 0x1B => "Minus", 0x21 => "BracketLeft", 0x1E => "BracketRight",
        0x29 => "Semicolon", 0x27 => "Quote", 0x2B => "Comma", 0x2F => "Period", 0x2C => "Slash",
        0x2A => "Backslash", 0x32 => "Backquote",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::key_name;
    use global_hotkey::hotkey::HotKey;
    use std::str::FromStr;

    #[test]
    fn every_recorded_key_parses() {
        for code in 0u16..=0x7F {
            if let Some(name) = key_name(code) {
                let spec = format!("ctrl+alt+cmd+{name}");
                assert!(HotKey::from_str(&spec).is_ok(), "{spec} does not parse");
            }
        }
    }

    #[test]
    fn pretty_labels() {
        assert_eq!(crate::pretty("ctrl+alt+cmd+KeyF"), "⌃⌥⌘F");
        assert_eq!(crate::pretty("cmd+shift+Digit2"), "⇧⌘2");
    }
}

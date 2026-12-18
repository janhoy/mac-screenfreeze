//! Opening screenfreeze at login, through macOS's own Login Items (System Settings →
//! General → Login Items), so the user can also see and change it there.

use objc2_service_management::{SMAppService, SMAppServiceStatus};

/// Login items only work for the app bundle, not for a bare binary from `cargo run`.
pub fn available() -> bool {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
        .unwrap_or(false)
}

pub fn enabled() -> bool {
    available() && unsafe { SMAppService::mainAppService().status() } == SMAppServiceStatus::Enabled
}

/// Turn opening at login on or off. Returns an error message if macOS refused.
pub fn set(on: bool) -> Result<(), String> {
    let service = unsafe { SMAppService::mainAppService() };
    let result = unsafe {
        if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() }
    };
    result.map_err(|e| e.localizedDescription().to_string())
}

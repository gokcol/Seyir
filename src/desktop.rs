//! Native desktop actions. Only invoked after an explicit choice in the viewer.
use std::path::Path;

#[cfg(target_os = "macos")]
pub(crate) fn wallpaper(path: &Path) -> Result<(), String> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSScreen, NSWorkspace};
    use objc2_foundation::{NSDictionary, NSURL};
    let main = MainThreadMarker::new().ok_or("Desktop requires the main thread.")?;
    let screen = NSScreen::mainScreen(main).ok_or("No display available.")?;
    let url = NSURL::from_file_path(path).ok_or("Invalid image path.")?;
    // The URL, main screen and empty options dictionary stay alive for the call.
    unsafe {
        NSWorkspace::sharedWorkspace().setDesktopImageURL_forScreen_options_error(
            &url,
            &screen,
            &NSDictionary::new(),
        )
    }
    .map_err(|error| error.to_string())
}

#[cfg(windows)]
pub(crate) fn wallpaper(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SPI_SETDESKWALLPAPER takes a NUL-terminated UTF-16 path for the current user.
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(name.as_mut_ptr().cast()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .map_err(|error| error.to_string())
}

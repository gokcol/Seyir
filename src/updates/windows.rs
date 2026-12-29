//! Query the Microsoft Store for updates to the current Store package.

use super::{Edition, Update};
use std::{
    thread,
    time::{Duration, Instant},
};
use windows::{
    ApplicationModel::{Package, PackageSignatureKind},
    Services::Store::StoreContext,
    Win32::{
        Foundation::{
            APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, ERROR_TIMEOUT,
            HWND,
        },
        Storage::Packaging::Appx::GetCurrentPackageFullName,
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        UI::{
            Shell::{
                IInitializeWithWindow, SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, Interface, PCWSTR, w},
};

const TIMEOUT: Duration = Duration::from_secs(25);

struct WinRtApartment;

impl Drop for WinRtApartment {
    fn drop(&mut self) {
        // SAFETY: This value is only created after a successful initialization on this thread.
        unsafe { RoUninitialize() };
    }
}

fn packaged() -> Result<bool, String> {
    let mut size = 0;
    // SAFETY: The null output buffer queries the required size and package identity.
    match unsafe { GetCurrentPackageFullName(&mut size, None) } {
        APPMODEL_ERROR_NO_PACKAGE => Ok(false),
        ERROR_INSUFFICIENT_BUFFER | ERROR_SUCCESS => Ok(true),
        _ => Err("Windows could not identify this installation.".into()),
    }
}
pub(super) fn check(parent: Option<isize>) -> Result<Update, String> {
    if !packaged()? {
        return Ok(Update::StoreInstallRequired);
    }
    // SAFETY: A dedicated worker initializes WinRT and drops its interfaces before uninitializing.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
        .map_err(|_| "Could not initialize the Microsoft Store check.")?;
    let _apartment = WinRtApartment;
    query(parent).map_err(|error| format!("Couldn't check Microsoft Store: {error}"))
}

fn query(parent: Option<isize>) -> windows::core::Result<Update> {
    let package = Package::Current()?;
    if !store_package(&package)? {
        return Ok(Update::StoreInstallRequired);
    }
    let family = package.Id()?.FamilyName()?;
    let context = StoreContext::GetDefault()?;
    if let Some(parent) = parent {
        // SAFETY: The app HWND owns any native Store dialog during the lookup.
        unsafe {
            context
                .cast::<IInitializeWithWindow>()?
                .Initialize(HWND(parent as *mut _))?;
        }
    }
    let operation = context.GetAppAndOptionalStorePackageUpdatesAsync()?;
    let started = Instant::now();
    // WinRT AsyncStatus::Started has ABI value 0.
    while operation.Status()?.0 == 0 {
        if started.elapsed() >= TIMEOUT {
            let _ = operation.Cancel();
            return Err(windows::core::Error::new(
                windows::core::HRESULT::from_win32(ERROR_TIMEOUT.0),
                "The Microsoft Store did not respond in time.",
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
    for update in operation.GetResults()? {
        if update.Package()?.Id()?.FamilyName()? == family {
            return Ok(Update::StoreUpdateAvailable);
        }
    }
    Ok(Update::Current)
}

fn store_package(package: &Package) -> windows::core::Result<bool> {
    let id = package.Id()?;
    Ok(super::eligible(
        &id.Name()?.to_string_lossy(),
        &id.Publisher()?.to_string_lossy(),
        package.SignatureKind()? == PackageSignatureKind::Store,
        package.IsDevelopmentMode()?,
    ))
}

impl Edition {
    // Run once off the UI thread. An identity failure must never send a
    // packaged installation to the GitHub updater.
    pub(crate) fn detect() -> Self {
        // Package identity is fixed for the lifetime of the process.
        static EDITION: std::sync::OnceLock<Edition> = std::sync::OnceLock::new();
        *EDITION.get_or_init(Self::detect_package)
    }

    fn detect_package() -> Self {
        match packaged() {
            Ok(false) => return Self::Direct,
            Err(_) => return Self::Sideloaded,
            Ok(true) => {}
        }
        // SAFETY: This worker balances WinRT initialization with RoUninitialize.
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return Self::Sideloaded;
        }
        let _apartment = WinRtApartment;
        if Package::Current()
            .and_then(|p| store_package(&p))
            .unwrap_or(false)
        {
            Self::Microsoft
        } else {
            Self::Sideloaded
        }
    }
}

pub(super) fn open_store_uri(url: &str) -> Result<(), String> {
    let uri = HSTRING::from(url);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: PCWSTR(uri.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: The fixed URI and verb live through the call. If there is
    // no registered handler, the caller opens the official web listing.
    unsafe { ShellExecuteExW(&mut info) }.map_err(|_| "Could not open Microsoft Store.".into())
}

#[test]
fn repeated_store_discovery_on_fresh_threads() {
    let identity = packaged().unwrap();
    let run = || thread::spawn(Edition::detect).join().unwrap();
    let expected = run();
    if !identity {
        assert_eq!(expected, Edition::Direct);
        assert!(matches!(check(None), Ok(Update::StoreInstallRequired)));
    }
    for _ in 0..8 {
        assert_eq!(run(), expected);
    }
}

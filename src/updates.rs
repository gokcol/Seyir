//! Distribution policy shared by the app menu, command search and information cards.
use eframe::egui;

mod version;
pub(crate) use version::version_number;
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const BUILD: &str = env!("SEYIR_BUILD");

#[cfg(not(mac_app_store))]
mod checks;
#[cfg(all(not(mac_app_store), feature = "github-updates"))]
mod github;
#[cfg(windows)]
mod windows;

#[cfg(all(not(mac_app_store), any(windows, feature = "github-updates")))]
use checks::Update;
#[cfg(not(mac_app_store))]
const PROJECT: &str = "https://github.com/gokcol/Seyir";
#[cfg(not(mac_app_store))]
const RELEASES_URL: &str = "https://github.com/gokcol/Seyir/releases";
#[cfg(any(windows, all(test, not(mac_app_store))))]
const STORE_PRODUCT_ID: &str = "9N817551Z1JQ";
#[cfg(any(windows, test))]
const PACKAGE: &str = "OrhanGkl.SeyirImageViewer";
#[cfg(any(windows, test))]
const PUBLISHER: &str = "CN=A9F0208B-CC43-472D-AE82-9FE4556DC935";

// Apple's archive record is 6850062629 (io.github.gokcol.seyir.store).
// No public product page yet. Enable the review row only after verifying it.
#[cfg(mac_app_store)]
const PUBLIC_APPLE_ID: Option<u64> = None;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Edition {
    #[cfg(mac_app_store)]
    Apple,
    #[cfg(not(mac_app_store))]
    Direct,
    #[cfg(any(windows, all(test, not(mac_app_store))))]
    Microsoft,
    #[cfg(any(windows, all(test, not(mac_app_store))))]
    Sideloaded,
    #[cfg(windows)]
    Identifying,
}

#[cfg(any(windows, test))]
fn eligible(name: &str, publisher: &str, signed_by_store: bool, development: bool) -> bool {
    signed_by_store && !development && name == PACKAGE && publisher == PUBLISHER
}

impl Edition {
    pub(crate) fn label(self) -> &'static str {
        match self {
            #[cfg(mac_app_store)]
            Self::Apple => "Mac App Store",
            #[cfg(not(mac_app_store))]
            Self::Direct => "Direct download",
            #[cfg(any(windows, all(test, not(mac_app_store))))]
            Self::Microsoft => "Microsoft Store",
            #[cfg(any(windows, all(test, not(mac_app_store))))]
            Self::Sideloaded => "Windows package",
            #[cfg(windows)]
            Self::Identifying => "Windows",
        }
    }

    pub(crate) fn check_label(self) -> &'static str {
        #[cfg(mac_app_store)]
        {
            "Open Mac App Store"
        }
        #[cfg(not(mac_app_store))]
        {
            "Check for Updates…"
        }
    }

    pub(crate) fn check_detail(self) -> &'static str {
        match self {
            #[cfg(mac_app_store)]
            Self::Apple => "Updates are managed by the App Store",
            #[cfg(not(mac_app_store))]
            Self::Direct => "Check GitHub releases",
            #[cfg(any(windows, all(test, not(mac_app_store))))]
            Self::Microsoft => "Check through Microsoft Store",
            #[cfg(any(windows, all(test, not(mac_app_store))))]
            Self::Sideloaded => "Windows package",
            #[cfg(windows)]
            Self::Identifying => "Windows",
        }
    }

    pub(crate) fn feedback(self) -> Option<(&'static str, &'static str)> {
        match self {
            #[cfg(mac_app_store)]
            Self::Apple => {
                PUBLIC_APPLE_ID.map(|_| ("Rate on the Mac App Store", "Share your experience"))
            }
            #[cfg(not(mac_app_store))]
            Self::Direct => Some(("Star on GitHub", "Open the project page")),
            #[cfg(any(windows, all(test, not(mac_app_store))))]
            Self::Microsoft => Some(("Rate on Microsoft Store", "Share your experience")),
            #[cfg(any(windows, all(test, not(mac_app_store))))]
            Self::Sideloaded => None,
            #[cfg(windows)]
            Self::Identifying => None,
        }
    }

    pub(crate) fn open_feedback(self, ctx: &egui::Context) {
        match self {
            #[cfg(mac_app_store)]
            Self::Apple => {
                if let Some(id) = PUBLIC_APPLE_ID {
                    let link = format!("https://apps.apple.com/app/id{id}?action=write-review");
                    let url = objc2_foundation::NSURL::URLWithString(
                        &objc2_foundation::NSString::from_str(&link),
                    );
                    if !url.is_some_and(|url| {
                        objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url)
                    }) {
                        ctx.open_url(egui::OpenUrl::new_tab(format!(
                            "https://apps.apple.com/app/id{id}"
                        )));
                    }
                }
            }
            #[cfg(not(mac_app_store))]
            Self::Direct => ctx.open_url(egui::OpenUrl::new_tab(PROJECT)),
            #[cfg(any(windows, all(test, not(mac_app_store))))]
            Self::Microsoft => open_microsoft(ctx, true),
            #[cfg(any(windows, all(test, not(mac_app_store))))]
            Self::Sideloaded => (),
            #[cfg(windows)]
            Self::Identifying => (),
        }
    }
}

#[cfg(any(windows, all(test, not(mac_app_store))))]
fn store_uri(review: bool) -> String {
    let action = if review { "review" } else { "pdp" };
    format!("ms-windows-store://{action}/?ProductId={STORE_PRODUCT_ID}")
}

#[cfg(any(windows, all(test, not(mac_app_store))))]
fn open_microsoft(ctx: &egui::Context, review: bool) {
    #[cfg(windows)]
    if windows::open_store_uri(&store_uri(review)).is_ok() {
        return;
    }
    #[cfg(not(windows))]
    {
        let _ = store_uri(review);
    }
    ctx.open_url(egui::OpenUrl::new_tab(format!(
        "https://apps.microsoft.com/detail/{STORE_PRODUCT_ID}"
    )));
}

#[cfg(mac_app_store)]
pub(crate) fn open_apple() -> bool {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;
    let workspace = NSWorkspace::sharedWorkspace();
    workspace
        .URLForApplicationWithBundleIdentifier(&NSString::from_str("com.apple.AppStore"))
        .is_some_and(|url| workspace.openURL(&url))
}

pub(crate) struct State {
    pub(crate) edition: Edition,
    #[cfg(not(mac_app_store))]
    pub(crate) check: checks::Check,
}

impl Default for State {
    fn default() -> Self {
        #[cfg(mac_app_store)]
        let edition = Edition::Apple;
        #[cfg(not(any(windows, mac_app_store)))]
        let edition = Edition::Direct;
        #[cfg(windows)]
        let edition = if cfg!(test) {
            Edition::Direct
        } else {
            Edition::Identifying
        };
        Self {
            edition,
            #[cfg(not(mac_app_store))]
            check: checks::Check::new(edition),
        }
    }
}

#[cfg(windows)]
impl State {
    pub(crate) fn set_edition(&mut self, edition: Edition) {
        self.edition = edition;
        let requested = self.check.requested;
        self.check = checks::Check::new(edition);
        self.check.requested = requested;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_recognize_the_production_store_identity() {
        assert!(eligible(PACKAGE, PUBLISHER, true, false));
        assert!(!eligible("Other", PUBLISHER, true, false));
        assert!(!eligible(PACKAGE, "CN=Other", true, false));
        assert!(!eligible(PACKAGE, PUBLISHER, false, false));
        assert!(!eligible(PACKAGE, PUBLISHER, true, true));
    }

    #[test]
    fn edition_actions() {
        #[cfg(mac_app_store)]
        {
            let apple = State::default().edition;
            assert_eq!(apple.label(), "Mac App Store");
            assert_eq!(apple.check_label(), "Open Mac App Store");
            assert!(apple.feedback().is_none());
        }
        #[cfg(not(mac_app_store))]
        {
            assert_eq!(Edition::Direct.feedback().unwrap().0, "Star on GitHub");
            assert_eq!(
                Edition::Microsoft.feedback().unwrap().0,
                "Rate on Microsoft Store"
            );
            assert!(Edition::Sideloaded.feedback().is_none());
            assert_eq!(
                store_uri(true),
                "ms-windows-store://review/?ProductId=9N817551Z1JQ"
            );
            assert_eq!(
                store_uri(false),
                "ms-windows-store://pdp/?ProductId=9N817551Z1JQ"
            );
        }
    }
}

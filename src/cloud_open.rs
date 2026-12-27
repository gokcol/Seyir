//! Observe an explicit cloud open without polling the filesystem in a UI frame.
//! Dropping the sender at decode completion stops the observer. Providers that
//! expose no useful counters get an indeterminate indicator, never a timer.
use super::{Reply, tr};
use std::{path::Path, sync::mpsc, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Progress {
    Waiting,
    Percent(u8),
}

impl Progress {
    fn percent(value: Option<f64>) -> Self {
        match value {
            Some(p) if p.is_finite() && (0.0..=100.).contains(&p) => Self::Percent(p.floor() as u8),
            _ => Self::Waiting,
        }
    }
    pub(super) fn label(self) -> String {
        match self {
            Self::Waiting => tr("Downloading…").to_owned(),
            Self::Percent(100) => tr("Opening image…").to_owned(),
            Self::Percent(p) => format!("{}  {p}%", tr("Downloading…")),
        }
    }
}

pub(super) fn watch(
    path: &Path,
    token: u64,
    post: impl Fn(Reply) + Send + 'static,
) -> mpsc::Sender<()> {
    post(Reply::Downloading(token, Progress::Waiting));
    let (stop, rx) = mpsc::channel();
    let path = path.to_owned();
    let _ = std::thread::Builder::new()
        .name("cloud-status".into())
        .spawn(move || {
            let mut last = Progress::Waiting;
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                rx.recv_timeout(Duration::from_millis(350))
            {
                let progress = Progress::percent(provider_percent(&path));
                if last != progress {
                    post(Reply::Downloading(token, progress));
                    last = progress;
                }
                if progress == Progress::Percent(100) {
                    break;
                }
            }
        });
    stop
}

#[cfg(target_os = "macos")]
fn provider_percent(path: &Path) -> Option<f64> {
    use objc2::AnyThread;
    use objc2_foundation::{
        NSMetadataItem, NSMetadataUbiquitousItemPercentDownloadedKey, NSNumber, NSURL,
    };
    objc2::rc::autoreleasepool(|_| {
        let url = NSURL::from_file_path(path)?;
        let item = NSMetadataItem::initWithURL(NSMetadataItem::alloc(), &url)?;
        // Foundation owns this immutable metadata attribute name.
        let value =
            item.valueForAttribute(unsafe { NSMetadataUbiquitousItemPercentDownloadedKey })?;
        Some(value.downcast_ref::<NSNumber>()?.doubleValue())
    })
}

#[cfg(windows)]
fn provider_percent(path: &Path) -> Option<f64> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::{CloudFilters::*, FileSystem::*},
    };
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let total = file.metadata().ok()?.len();
    if total == 0 {
        return None;
    }
    // The variable-length identity follows the standard header. Allocate
    // aligned storage for both, but read only the byte count in the header.
    #[repr(C)]
    struct Buffer(
        CF_PLACEHOLDER_STANDARD_INFO,
        [u8; CF_PLACEHOLDER_MAX_FILE_IDENTITY_LENGTH as usize],
    );
    let mut info = Buffer(
        Default::default(),
        [0; CF_PLACEHOLDER_MAX_FILE_IDENTITY_LENGTH as usize],
    );
    unsafe {
        CfGetPlaceholderInfo(
            HANDLE(file.as_raw_handle()),
            CF_PLACEHOLDER_INFO_STANDARD,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<Buffer>() as u32,
            None,
        )
        .ok()?;
    }
    Some(100. * info.0.OnDiskDataSize as f64 / total as f64)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn provider_percent(_: &Path) -> Option<f64> {
    None
}

#[test]
fn progress_is_reported_only_for_valid_provider_values() {
    for invalid in [None, Some(-1.), Some(f64::NAN), Some(101.)] {
        assert_eq!(Progress::percent(invalid), Progress::Waiting);
    }
    assert_eq!(Progress::percent(Some(53.7)), Progress::Percent(53));
    assert_eq!(Progress::percent(Some(100.)), Progress::Percent(100));
}

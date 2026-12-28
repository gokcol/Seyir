//! Only the decode workers sample memory. Leave room for the active photo,
//! renderer, edits and other apps. Never speculatively fetch cloud files.
use super::{ImageCache, Latest, decode};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
const MIB: usize = 1024 * 1024;

#[cfg(target_os = "macos")]
fn memory_mib() -> Option<u64> {
    // Retain one send right for the process instead of acquiring one per photo.
    static HOST: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
    #[allow(deprecated)] // libc still exposes the Mach API on all supported macOS versions.
    let port = HOST.get_or_init(|| unsafe { libc::mach_host_self() });
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: the flavor, buffer type and count in integer_t units match.
    // Start zeroed since some OS versions return only a prefix.
    let mut info: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let result = unsafe {
        libc::host_statistics64(
            *port,
            libc::HOST_VM_INFO64,
            (&raw mut info).cast(),
            &mut count,
        )
    };
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if result != libc::KERN_SUCCESS || page <= 0 {
        return None;
    }
    Some((u64::from(info.free_count) + u64::from(info.inactive_count)) * page as u64 / (MIB as u64))
}

#[cfg(windows)]
fn memory_mib() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: writable structure with the required byte count initialized.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(status.ullAvailPhys / (MIB as u64))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn memory_mib() -> Option<u64> {
    None
}

fn budget(available: Option<u64>) -> (usize, usize) {
    match available {
        Some(0..=511) => (0, 0),
        Some(512..=1023) => (1, 24 * MIB),
        None | Some(1024..=3071) => (2, 64 * MIB),
        Some(_) => (3, 96 * MIB),
    }
}

pub(super) fn worker(cache: Arc<Mutex<ImageCache>>) -> Latest<Vec<PathBuf>> {
    Latest::cancellable(move |paths: Vec<PathBuf>, cancelled| {
        if paths.is_empty() {
            return;
        }
        let (depth, mut spare) = budget(memory_mib());
        // Shrink the resident working set too. Reducing the number of
        // future decodes alone leaves yesterday's high-water mark in memory.
        let limit = match depth {
            0 => 0,
            1 => 48 * MIB,
            2 => 96 * MIB,
            _ => usize::MAX,
        };
        if limit != usize::MAX
            && let Ok(mut state) = cache.lock()
        {
            state.trim_images(limit);
        }
        for path in paths.into_iter().take(depth) {
            if cancelled() {
                break;
            }
            if ImageCache::cached(&cache, &path).is_some() {
                continue;
            }
            if let Some(bytes) = decode::preload_bytes(&path)
                && bytes <= spare
                && !cancelled()
            {
                spare -= bytes;
                let _ = ImageCache::load(&cache, &path);
                if limit != usize::MAX
                    && let Ok(mut state) = cache.lock()
                {
                    state.trim_images(limit);
                }
            }
        }
    })
}

#[test]
fn memory_pressure_limits_background_work() {
    assert_eq!(budget(Some(320)), (0, 0));
    assert_eq!(budget(Some(780)).0, 1);
    assert!(budget(None).1 < budget(Some(8000)).1);
    assert!(budget(Some(u64::MAX)).1 <= 96 * MIB);
}

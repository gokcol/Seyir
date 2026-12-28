//! Explorer can launch a process for each selected photograph. Hand off
//! simultaneous launches before creating a GPU, window or user preferences.
//! Ordinary launches outside the short collection window stay independent.
use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn gate(root: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("gate"))?;
    file.lock()?;
    Ok(file)
}
pub(crate) fn gather(root: &Path, paths: &mut VecDeque<PathBuf>) -> io::Result<bool> {
    fs::create_dir_all(root)?;
    let guard = gate(root)?;
    let owner = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("owner"))?;
    let inbox = root.join("incoming");
    match owner.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => {
            let mut message = serde_json::to_vec(paths)?;
            message.push(b'\n');
            let mut out = OpenOptions::new().append(true).open(&inbox)?;
            if out.metadata()?.len() + message.len() as u64 > 4 * 1024 * 1024 {
                return Ok(true);
            }
            out.write_all(&message)?;
            return Ok(false);
        }
        Err(std::fs::TryLockError::Error(e)) => return Err(e),
        Ok(()) => {}
    }
    // A previous crashed session's requests cannot be replayed. On Windows
    // DELETE_ON_CLOSE also removes the transient path data on process exit.
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE.0);
    }
    let mut open = options.open(&inbox)?;
    drop(guard);
    let start = Instant::now();
    let mut last = start;
    let mut len = 0;
    loop {
        std::thread::sleep(Duration::from_millis(35));
        let guard = gate(root)?;
        let size = open.metadata()?.len();
        if size != len {
            len = size;
            last = Instant::now();
        }
        if last.elapsed() >= Duration::from_millis(175) || start.elapsed() >= Duration::from_secs(2)
        {
            let mut data = Vec::new();
            (&mut open).take(4 * 1024 * 1024).read_to_end(&mut data)?;
            drop(open);
            #[cfg(not(windows))]
            let _ = fs::remove_file(&inbox);
            drop(owner);
            drop(guard);
            for line in data.split(|&byte| byte == b'\n') {
                if let Ok(batch) = serde_json::from_slice::<Vec<PathBuf>>(line) {
                    paths.extend(
                        batch
                            .into_iter()
                            .filter(|p| p.is_absolute() && crate::decode::recognized_path(p)),
                    );
                }
            }
            return Ok(true);
        }
    }
}
#[test]
fn forty_simultaneous_explorer_launches_open_one_viewer() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let barrier = std::sync::Barrier::new(40);
    std::thread::scope(|s| {
        let tasks = (0..40)
            .map(|i| {
                let mut files = VecDeque::from([root.join(format!("Gökyüzü, {i}.jpg"))]);
                let (barrier, root) = (&barrier, &root);
                s.spawn(move || {
                    barrier.wait();
                    gather(root, &mut files).unwrap().then_some(files)
                })
            })
            .collect::<Vec<_>>();
        let sessions = tasks
            .into_iter()
            .filter_map(|t| t.join().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(sessions.len(), 1);
        assert_eq!(
            sessions[0]
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            40
        );
        assert!(!root.join("incoming").exists());
    });
}

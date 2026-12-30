//! Only one conflict can be outstanding. The worker waits for a deliberate
//! choice and never holds the UI or an open output file during that wait.
use super::*;
use crate::output;
use std::{collections::HashSet, fs, io::Write, time::Duration};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Policy {
    Skip,
    Rename,
    Replace,
}

pub(super) struct Conflict {
    path: PathBuf,
    replaceable: bool,
    all: bool,
    reply: mpsc::Sender<(Policy, bool)>,
}
impl Conflict {
    pub(super) fn show(&mut self, ui: &mut egui::Ui) -> bool {
        ui.label(tr("An image already exists there."));
        ui.add(egui::Label::new(path_name(&self.path)).truncate())
            .on_hover_text(self.path.display().to_string());
        ui.checkbox(&mut self.all, tr("Apply to all"));
        let mut done = false;
        ui.horizontal_wrapped(|ui| {
            for (choice, icon, name) in [
                (Policy::Skip, Glyph::Next, "Skip"),
                (Policy::Rename, Glyph::Rename, "Rename automatically"),
                (Policy::Replace, Glyph::Swap, "Replace"),
            ] {
                if (choice != Policy::Replace || self.replaceable)
                    && ui.add(ActionButton::new(icon, name)).clicked()
                {
                    let _ = self.reply.send((choice, self.all));
                    done = true;
                }
            }
        });
        done
    }
}

pub(super) fn template_name(pattern: &str, path: &Path, n: usize, ext: &str) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let clean = |c: char| {
        if c.is_control() || "\\/:*?\"<>|".contains(c) {
            '_'
        } else {
            c
        }
    };
    let pattern = pattern.trim();
    let (prefix, rest) = pattern.split_once('#').unwrap_or((pattern, ""));
    let tail = rest.trim_start_matches('#');
    let digits = if pattern.contains('#') {
        (1 + rest.len() - tail.len()).min(8)
    } else {
        3
    };
    let left = prefix
        .replace("{name}", &stem)
        .chars()
        .map(clean)
        .take(32)
        .collect::<String>();
    let right = tail
        .replace("{name}", &stem)
        .chars()
        .map(clean)
        .take(16)
        .collect::<String>();
    let sep = if pattern.contains('#') { "" } else { "_" };
    let s = format!("{left}{sep}{n:0digits$}{right}");
    let s = s.trim_matches([' ', '.']);
    let base = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    let reserved = matches!(base.as_str(), "CON" | "NUL" | "AUX" | "PRN")
        || (base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")));
    format!("{}{s}.{ext}", if reserved { "_" } else { "" })
}

pub(super) fn target_name(path: &Path, n: usize, ext: &str, pattern: &str) -> PathBuf {
    if !pattern.trim().is_empty() {
        return template_name(pattern, path, n, ext).into();
    }
    let mut name = path.file_stem().unwrap_or_default().to_owned();
    name.push(if n == 1 {
        format!(" copy.{ext}")
    } else {
        format!(" copy {n}.{ext}")
    });
    name.into()
}

fn fingerprint(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_owned())
        .to_string_lossy()
        .nfc()
        .collect::<String>()
        .to_lowercase()
}
pub(super) struct Writer<'a> {
    pub ctx: &'a egui::Context,
    pub tx: &'a mpsc::Sender<Progress>,
    pub cancel: &'a AtomicBool,
    originals: Option<&'a [PathBuf]>,
    protected: HashSet<String>,
    policy: Option<Policy>,
}
impl<'a> Writer<'a> {
    pub fn new(
        ctx: &'a egui::Context,
        tx: &'a mpsc::Sender<Progress>,
        cancel: &'a AtomicBool,
        paths: &'a [PathBuf],
    ) -> Self {
        Self {
            ctx,
            tx,
            cancel,
            originals: Some(paths),
            protected: HashSet::new(),
            policy: None,
        }
    }
    fn resolve(
        &mut self,
        mut path: PathBuf,
    ) -> Result<Option<(PathBuf, Option<fs::Metadata>)>, String> {
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Some((path, None))),
            Err(e) => return Err(e.to_string()),
            Ok(_) => {}
        }
        // Most exports go to an empty folder. Defer resolving all source
        // aliases until we actually need to offer replacement.
        if let Some(paths) = self.originals.take() {
            for p in paths {
                if self.cancel.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                self.protected
                    .insert(fingerprint(crate::archive::source(p)));
            }
        }
        let existing = output::target_metadata(&path).ok().flatten();
        let replaceable = existing.is_some() && !self.protected.contains(&fingerprint(&path));
        let choice =
            if let Some(policy) = self.policy.filter(|&p| p != Policy::Replace || replaceable) {
                policy
            } else {
                let (reply, rx) = mpsc::channel();
                self.tx
                    .send(Progress::Conflict(Conflict {
                        path: path.clone(),
                        reply,
                        replaceable,
                        all: false,
                    }))
                    .map_err(|_| tr("Cancel"))?;
                self.ctx.request_repaint();
                loop {
                    if self.cancel.load(Ordering::Relaxed) {
                        return Ok(None);
                    }
                    match rx.recv_timeout(Duration::from_millis(120)) {
                        Ok((policy, all)) => {
                            if all {
                                self.policy = Some(policy)
                            }
                            break policy;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                }
            };
        match choice {
            Policy::Skip => Ok(None),
            Policy::Replace if replaceable => Ok(Some((path, existing))),
            Policy::Replace => Ok(None),
            Policy::Rename => {
                let stem = path.file_stem().unwrap_or_default().to_owned();
                let ext = path.extension().unwrap_or_default().to_owned();
                for n in 2..=10000 {
                    if self.cancel.load(Ordering::Relaxed) {
                        return Ok(None);
                    }
                    let mut name = stem.clone();
                    name.push(format!(" {n}."));
                    name.push(&ext);
                    path.set_file_name(name);
                    if !path.try_exists().map_err(|e| e.to_string())? {
                        return Ok(Some((path, None)));
                    }
                }
                Err(tr("An image already exists there.").into())
            }
        }
    }
    pub fn write(
        &mut self,
        path: PathBuf,
        sources: &[PathBuf],
        encode: impl FnOnce() -> Result<Vec<u8>, String>,
    ) -> Result<bool, String> {
        self.stream(path, sources, |file| {
            let bytes = encode()?;
            file.write_all(&bytes).map_err(|e| e.to_string())
        })
    }

    pub fn stream(
        &mut self,
        path: PathBuf,
        sources: &[PathBuf],
        write: impl FnOnce(&mut fs::File) -> Result<(), String>,
    ) -> Result<bool, String> {
        let Some((dest, existing)) = self.resolve(path)? else {
            return Ok(false);
        };
        if self.cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let mut size = 0;
        let result = output::write_file(&dest, existing, |f| {
            write(f)?;
            size = f.metadata().map_err(|e| e.to_string())?.len();
            if self.cancel.load(Ordering::Relaxed) {
                return Err(tr("Cancel").into());
            }
            Ok(())
        });
        if result.is_err() && self.cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        result?;
        self.protected.insert(fingerprint(&dest));
        let input = sources
            .iter()
            .filter_map(|p| crate::archive::byte_len(p))
            .sum::<u64>();
        let _ = self.tx.send(Progress::Bytes(input, size));
        Ok(true)
    }
}

impl Batch {
    pub(super) fn filenames_ui(&mut self, ui: &mut egui::Ui) {
        ui.collapsing(tr("Filename template"), |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.delivery.template)
                    .hint_text("Holiday_###")
                    .char_limit(48)
                    .desired_width(ui.available_width()),
            );
            ui.weak("{name} · # → 1 · ### → 001");
            if !self.delivery.template.trim().is_empty() {
                ui.add(
                    egui::Label::new(template_name(
                        &self.delivery.template,
                        &self.paths[self.pos],
                        self.pos + 1,
                        self.effective().suffix(),
                    ))
                    .truncate(),
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_names_are_numbered_portable_and_cannot_escape_destination() {
        let src = Path::new("day/Çiçek.jpg");
        assert_eq!(
            template_name("Trip_###_{name}", src, 8, "png"),
            "Trip_008_Çiçek.png"
        );
        assert_eq!(template_name("Print", src, 1080, "jpg"), "Print_1080.jpg");
        assert_eq!(template_name("CON.#", src, 1, "png"), "_CON.1.png");
        for tpl in ["../secret:###", "d:\\x/###", "📷".repeat(48).as_str()] {
            let s = template_name(tpl, src, 1, "jpg");
            assert_eq!(Path::new(&s).components().count(), 1);
            assert!(s.len() < 255 && !s.contains([':', '\\', '/']));
        }
    }
    #[test]
    fn conflict_policy_reuses_choices_and_protects_inputs_and_new_outputs() {
        let tmp = tempfile::tempdir().unwrap();
        let path = |s: &str| tmp.path().join(s);
        let original = path("input.png");
        let a = path("a.png");
        let b = path("b.png");
        for p in [&a, &b, &original] {
            fs::write(p, b"old").unwrap();
        }
        let (tx, rx) = mpsc::channel();
        let cancel = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let ctx = egui::Context::default();
                let mut w = Writer::new(&ctx, &tx, &cancel, std::slice::from_ref(&original));
                let mut save = |dst: &Path| {
                    w.write(dst.into(), std::slice::from_ref(&original), || {
                        Ok(b"new".to_vec())
                    })
                    .unwrap()
                };
                assert!(save(&a));
                assert!(save(&b));
                assert!(!save(&original));
                assert!(save(&a));
                assert!(save(&a));
            });
            for (choice, all, allowed) in [
                (Policy::Replace, true, true),
                (Policy::Skip, false, false),
                (Policy::Rename, true, false),
            ] {
                loop {
                    if let Progress::Conflict(c) = rx.recv_timeout(Duration::from_secs(3)).unwrap()
                    {
                        assert_eq!(c.replaceable, allowed);
                        c.reply.send((choice, all)).unwrap();
                        break;
                    }
                }
            }
            worker.join().unwrap();
        });
        assert_eq!(fs::read(&original).unwrap(), b"old");
        for p in [a, b, path("a 2.png"), path("a 3.png")] {
            assert_eq!(fs::read(p).unwrap(), b"new");
        }
    }

    #[test]
    fn cancelling_during_conflict_does_not_call_encoder() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("test.png");
        fs::write(&file, b"ok").unwrap();
        let (tx, rx) = mpsc::channel();
        let cancel = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let ctx = egui::Context::default();
                let mut w = Writer::new(&ctx, &tx, &cancel, &[]);
                assert!(!w.write(file.clone(), &[], || panic!("cancelled")).unwrap());
            });
            let msg = rx.recv_timeout(Duration::from_secs(2)).unwrap();
            assert!(matches!(msg, Progress::Conflict(_)));
            cancel.store(true, Ordering::Relaxed);
        });
        assert_eq!(fs::read(file).unwrap(), b"ok");
    }
}

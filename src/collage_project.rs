//! A .seyir project is a versioned manifest and one original per occupied
//! slot. Never follow a path from the manifest or extract a ZIP entry by name.
use super::{Adjustments, Plan, RATIOS, WALL_LIMIT};
use crate::{archive, decode, metadata::Revision, output};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const INVALID: &str = "This collage project is damaged or unsupported.";
const CHANGED: &str = "The project changed on disk. Save a copy with a new name.";
const MANIFEST: &str = "collage.json";
// Each wall slot carries a portable filename and its framing.
const MAX_MANIFEST: u64 = 4 * 1024 * 1024;
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    plan: Plan,
    jpeg: bool,
}

pub(super) struct Document {
    pub path: PathBuf,
    pub revision: Revision,
    pub jpeg: bool,
}

pub(super) struct Opened {
    pub document: Document,
    pub plan: Plan,
    pub sources: tempfile::TempDir,
}

pub(super) fn read_filter<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<&'static str>, D::Error> {
    let Some(name) = Option::<String>::deserialize(d)? else {
        return Ok(None);
    };
    Adjustments::filters()
        .into_iter()
        .chain(Adjustments::presets())
        .find(|(key, _)| *key == name)
        .map(|(key, _)| Some(key))
        .ok_or_else(|| serde::de::Error::custom(INVALID))
}

// The file name is for thumbnail tooltips and format detection only. Keep
// projects portable between Windows and macOS, including long ZIP member names.
pub(super) fn photo_name<S: Serializer>(path: &Path, s: S) -> Result<S::Ok, S::Error> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if safe_name(&name) {
        return s.serialize_str(&name);
    }
    let ext = if decode::recognized_path(path) {
        path.extension().and_then(|e| e.to_str()).unwrap_or("img")
    } else {
        "img"
    };
    s.serialize_str(&format!("Photo.{ext}"))
}

fn safe_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !name.is_empty()
        && name.len() <= 160
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")))
        && (name == "Photo.img" || decode::recognized_path(Path::new(name)))
}

pub(super) fn valid(plan: &Plan) -> bool {
    (1..=plan.limit()).contains(&plan.photos.len())
        && plan.frame_count() <= plan.limit()
        && plan.empty_frames.windows(2).all(|pair| pair[0] < pair[1])
        && plan
            .empty_frames
            .last()
            .is_none_or(|&i| i < plan.frame_count())
        && plan
            .design
            .as_ref()
            .is_none_or(|d| d.valid() && (plan.wall || d.fits_collage()))
        && plan.stamp.as_ref().is_none_or(|s| s.valid())
        && plan
            .vacant
            .iter()
            .all(|(i, frame)| plan.empty_frames.binary_search(i).is_ok() && frame.valid())
        && plan.backdrop.valid()
        && plan.spacing <= 42
        && plan.margin <= 80
        && plan.corners <= 50
        && plan.canvas.is_none_or(Plan::valid_canvas)
        && RATIOS.contains(&plan.ratio)
        && (plan.edges().contains(&plan.long_edge)
            || matches!(plan.long_edge, 1080 | 1350 | 1800 | 1920))
        && (0..=100).contains(&plan.strength)
        && plan.title.chars().count() <= 48
        && plan.photos.iter().all(|photo| {
            photo.text.valid()
                && photo.style.valid()
                && (1.0..=4.0).contains(&photo.zoom)
                && (0.0..=1.0).contains(&photo.focus.x)
                && (0.0..=1.0).contains(&photo.focus.y)
        })
}

fn write_photo(out: &mut impl Write, path: &Path) -> Result<(), String> {
    if archive::parent(path).is_some() {
        return out
            .write_all(&archive::read(path)?)
            .map_err(|e| e.to_string());
    }
    let file = File::open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || !(1..=decode::MAX_FILE_BYTES).contains(&meta.len()) {
        return Err(INVALID.into());
    }
    let written = io::copy(&mut (&file).take(meta.len()), out).map_err(|e| e.to_string())?;
    let after = file.metadata().map_err(|e| e.to_string())?;
    if written != meta.len() || Revision::from(&meta) != Revision::from(&after) {
        return Err("The image changed on disk. Open it again before saving.".into());
    }
    Ok(())
}

pub(super) fn save(
    path: PathBuf,
    plan: Plan,
    jpeg: bool,
    expected: Option<Revision>,
) -> Result<Document, String> {
    if !crate::crop::editable::project_extension(&path) {
        return Err("Choose a .seyir filename.".into());
    }
    if !valid(&plan) || plan.photos.iter().any(|p| archive::source(&p.path) == path) {
        return Err(INVALID.into());
    }
    let target = output::target_metadata(&path)?;
    if target.as_ref().map(Revision::from) != expected {
        return Err(if expected.is_some() {
            CHANGED
        } else {
            "Choose a new filename."
        }
        .into());
    }
    let manifest = Manifest {
        version: VERSION,
        plan,
        jpeg,
    };
    let json = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;
    if json.len() as u64 > MAX_MANIFEST {
        return Err(INVALID.into());
    }
    output::write_file(&path, target, |out| {
        // Most photos are already compressed. Stored entries stream directly
        // to the staging file and ZIP supplies an integrity check for each one.
        let mut zip = ZipWriter::new(out);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file(MANIFEST, opts).map_err(|e| e.to_string())?;
        zip.write_all(&json).map_err(|e| e.to_string())?;
        for (i, photo) in manifest.plan.photos.iter().enumerate() {
            zip.start_file(format!("photos/{i}"), opts)
                .map_err(|e| e.to_string())?;
            write_photo(&mut zip, &photo.path)?;
        }
        zip.finish().map_err(|e| e.to_string())?;
        Ok(())
    })?;
    let revision = Revision::from(&fs::metadata(&path).map_err(|e| e.to_string())?);
    Ok(Document {
        path,
        revision,
        jpeg,
    })
}

pub(super) fn open(path: PathBuf) -> Result<Opened, String> {
    let file = File::open(&path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > WALL_LIMIT as u64 * decode::MAX_FILE_BYTES + 2 * MAX_MANIFEST
    {
        return Err(INVALID.into());
    }
    let mut zip = archive::open_zip(file).map_err(|_| INVALID)?;
    if !(2..=WALL_LIMIT + 1).contains(&zip.len()) {
        return Err(INVALID.into());
    }
    let mut read = |name: &str, limit: u64, mut out: &mut dyn Write| -> Result<(), String> {
        let entry = zip.by_name(name).map_err(|_| INVALID)?;
        let size = entry.size();
        if !entry.is_file()
            || entry.compression() != CompressionMethod::Stored
            || entry.compressed_size() != size
            || !(1..=limit).contains(&size)
            || io::copy(&mut entry.take(size + 1), &mut out).map_err(|_| INVALID)? != size
        {
            return Err(INVALID.into());
        }
        Ok(())
    };
    let mut json = Vec::new();
    read(MANIFEST, MAX_MANIFEST, &mut json)?;
    let Manifest {
        version,
        mut plan,
        jpeg,
    } = serde_json::from_slice(&json).map_err(|_| INVALID)?;
    if version != VERSION || !valid(&plan) {
        return Err(INVALID.into());
    }
    let sources = tempfile::tempdir().map_err(|e| e.to_string())?;
    for (i, photo) in plan.photos.iter_mut().enumerate() {
        let name = photo
            .path
            .to_str()
            .filter(|s| safe_name(s))
            .ok_or(INVALID)?;
        let dir = sources.path().join(i.to_string());
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let target = dir.join(name);
        let mut local = File::create_new(&target).map_err(|e| e.to_string())?;
        read(&format!("photos/{i}"), decode::MAX_FILE_BYTES, &mut local)?;
        photo.path = target;
    }
    if zip.len() != plan.photos.len() + 1 {
        return Err(INVALID.into());
    }
    Ok(Opened {
        document: Document {
            path,
            revision: Revision::from(&meta),
            jpeg,
        },
        plan,
        sources,
    })
}

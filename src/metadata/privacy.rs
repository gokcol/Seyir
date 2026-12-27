//! Preview and commit use the same deterministic, pixel-preserving transform.
//! Retain revisions and display fields, never image buffers, between passes.
mod comparison;
mod editor;
mod rules;
pub(crate) use editor::PAIR;
pub(crate) use rules::{KeywordMode, Rules, keyword_key};
pub(super) mod packets;
pub(crate) use comparison::{Field, Value};
pub(super) mod rewrite;
pub(super) mod tiff;
use super::{
    EditableMetadata, ImageMetadata, MAX_EDIT_FILE_BYTES, Revision,
    container::{self, Format, malformed},
    io_error, read_editable_bytes, verify_original, xmp,
};
use crate::output;
use chrono::{Datelike, NaiveDateTime, TimeDelta};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) const LABELS: [&str; 6] = [
    "Title",
    "Description",
    "Author",
    "Copyright",
    "Keywords (comma separated)",
    "Date taken",
];
pub(crate) const FORMAT_HINT: &str = "YYYY-MM-DD HH:MM:SS";
pub(crate) const INVALID_DATE: &str = "Enter a valid date and time.";
const INVALID_SHIFT: &str = "Invalid or out-of-range capture time.";
pub(crate) const UNSUPPORTED: &str = "Embedded metadata editing supports JPEG, PNG and WebP.";
pub(crate) const LIMIT: &str = "Embedded metadata editing is available for files up to 128 MiB.";
const UNSAFE: &str = "This metadata layout cannot be changed safely.";
pub(crate) type Fields = [Option<String>; 6];

impl EditableMetadata {
    pub(crate) fn values(&self) -> [&str; 6] {
        [
            &self.title,
            &self.description,
            &self.author,
            &self.copyright,
            &self.keywords,
            &self.taken,
        ]
    }
    pub(crate) fn inputs(&mut self) -> [&mut String; 6] {
        [
            &mut self.title,
            &mut self.description,
            &mut self.author,
            &mut self.copyright,
            &mut self.keywords,
            &mut self.taken,
        ]
    }
    pub(crate) fn changes(&self, before: &Self) -> Fields {
        let (after, old) = (self.values(), before.values());
        std::array::from_fn(|n| (after[n] != old[n]).then(|| after[n].to_owned()))
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Change {
    Sync(super::fields::Values),
    Edit(Fields),
    /// Signed wall-clock seconds, applied independently to each capture tag.
    Shift(i64),
    Location,
    Personal,
    All {
        orientation: bool,
        profile: bool,
    },
}
pub(super) fn valid_date(s: &str) -> bool {
    s.len() == 19
        && !s.starts_with("0000")
        && !s.ends_with(":60")
        && NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
            .is_ok_and(|date| date.format("%Y-%m-%d %H:%M:%S").to_string() == s)
}
impl Change {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if let Self::Sync(values) = self {
            for (key, value) in values {
                key.valid(value)?;
            }
        }
        if let Self::Shift(seconds) = self
            && (*seconds == 0 || TimeDelta::try_seconds(*seconds).is_none())
        {
            return Err(INVALID_SHIFT.into());
        }
        if let Self::Edit(fields) = self
            && let Some(s) = &fields[5]
            && !s.is_empty()
            && !valid_date(s)
        {
            return Err(INVALID_DATE.into());
        }
        Ok(())
    }
    fn date(&self) -> Option<&str> {
        if let Self::Edit(v) = self {
            v[5].as_deref()
        } else {
            None
        }
    }
    fn strip(&self) -> bool {
        matches!(self, Self::Personal | Self::All { .. })
    }
    fn drop_profile(&self) -> bool {
        matches!(self, Self::All { profile: false, .. })
    }
}

fn shifted(value: &str, layout: &str, seconds: i64) -> Result<String, String> {
    let date = NaiveDateTime::parse_from_str(value, layout).map_err(|_| INVALID_SHIFT)?;
    if date.year() < 1 || value.ends_with(":60") || date.format(layout).to_string() != value {
        return Err(INVALID_SHIFT.into());
    }
    let delta = TimeDelta::try_seconds(seconds).ok_or(INVALID_SHIFT)?;
    date.checked_add_signed(delta)
        .filter(|next| (1..=9999).contains(&next.year()))
        .map(|next| next.format(layout).to_string())
        .ok_or_else(|| INVALID_SHIFT.into())
}
#[derive(Default, Debug)]
pub(crate) struct Summary(Vec<&'static str>);
impl Summary {
    fn mark(&mut self, name: &'static str) {
        if !self.0.contains(&name) {
            self.0.push(name);
        }
    }
    pub(crate) fn labels(&self) -> &[&'static str] {
        &self.0
    }
    pub(crate) fn changed(&self) -> bool {
        !self.0.is_empty()
    }
}

struct Prepared {
    bytes: Vec<u8>,
    summary: Summary,
    fields: Option<Vec<Field>>,
}

#[cfg(test)]
pub(super) fn transform(data: &[u8], change: &Change) -> Result<(Vec<u8>, Summary), String> {
    prepare(data, change).map(|p| (p.bytes, p.summary))
}

#[cfg(test)]
fn prepare(data: &[u8], change: &Change) -> Result<Prepared, String> {
    prepare_with_rules(data, change, Rules::default())
}

fn prepare_with_rules(data: &[u8], change: &Change, rules: Rules) -> Result<Prepared, String> {
    change.validate()?;
    if let Change::Sync(edits) = change {
        return editor::apply(data, edits, rules);
    }
    let kind = Format::detect(data).ok_or(UNSUPPORTED)?;
    let mut summary = Summary::default();
    let mut result = rewrite::run(kind, data, change, &mut summary)?;
    if let Change::Edit(fields) = change
        && fields[..5].iter().any(Option::is_some)
    {
        let layout = kind.inspect(&result)?;
        if let Some(reason) = layout.edit_note {
            return Err(reason);
        }
        let before = layout
            .packet
            .as_deref()
            .map(xmp::read)
            .transpose()?
            .unwrap_or_default();
        let mut after = before.clone();
        for (i, (out, new)) in after.inputs().into_iter().zip(fields).take(5).enumerate() {
            if let Some(new) = new
                && new != out
            {
                summary.mark(LABELS[i]);
                out.clone_from(new);
            }
        }
        if after != before {
            let updated = xmp::update(layout.packet.as_deref(), &before, &after)?;
            let mut target = Vec::new();
            kind.rewrite(&result, &layout, updated.as_bytes(), &mut target)?;
            result = target;
        }
    }
    if result.len() as u64 > MAX_EDIT_FILE_BYTES {
        return Err(LIMIT.into());
    }
    if data == result {
        summary.0.clear();
    } else if !summary.changed() {
        // Ignore incidental differences such as padding and fill bytes.
        result.clear();
        result.extend_from_slice(data);
    }
    let fields = comparison::compare(data, &result, &summary);
    if matches!(change, Change::Shift(_)) && fields.is_none() {
        return Err(UNSAFE.into());
    }
    Ok(Prepared {
        bytes: result,
        summary,
        fields,
    })
}

#[derive(Debug)]
pub(crate) struct Preview {
    pub(crate) path: PathBuf,
    pub(crate) summary: Summary,
    pub(crate) fields: Option<Vec<Field>>,
    pub(crate) writable: bool,
    revision: Revision,
    change: Arc<Change>,
    rules: Rules,
}
fn source(path: &Path) -> Result<fs::Metadata, String> {
    if crate::archive::parent(path).is_some() {
        return Err("Read-only archive · Use Save As to export a copy.".into());
    }
    let meta = fs::symlink_metadata(path).map_err(io_error)?;
    if !meta.is_file() {
        return Err(UNSAFE.into());
    }
    if meta.len() > MAX_EDIT_FILE_BYTES {
        return Err(LIMIT.into());
    }
    Ok(meta)
}
pub(crate) fn preview(
    path: &Path,
    change: Arc<Change>,
    viewed: Option<&ImageMetadata>,
) -> Result<Preview, String> {
    preview_with_rules(path, change, viewed, Rules::default())
}
pub(crate) fn preview_with_rules(
    path: &Path,
    change: Arc<Change>,
    viewed: Option<&ImageMetadata>,
    rules: Rules,
) -> Result<Preview, String> {
    let meta = source(path)?;
    if let Some(viewed) = viewed {
        if path.canonicalize().map_err(io_error)? != viewed.path {
            return Err(UNSAFE.into());
        }
        viewed.revision.check(&meta)?;
    }
    let revision = Revision::from(&meta);
    let data = read_editable_bytes(path, &revision)?;
    let Prepared {
        summary, fields, ..
    } = prepare_with_rules(&data, &change, rules)?;
    Ok(Preview {
        path: path.to_owned(),
        summary,
        fields,
        writable: !meta.permissions().readonly(),
        revision,
        change,
        rules,
    })
}

impl Preview {
    pub(crate) fn save(&self, folder: Option<&Path>) -> Result<PathBuf, String> {
        let path = &self.path;
        let meta = source(path)?;
        self.revision.check(&meta)?;
        let original = read_editable_bytes(path, &self.revision)?;
        let Prepared {
            bytes: updated,
            summary: report,
            fields,
        } = prepare_with_rules(&original, &self.change, self.rules)?;
        if !self.summary.changed()
            || report.labels() != self.summary.labels()
            || fields != self.fields
        {
            return Err(UNSAFE.into());
        }
        if let Some(dir) = folder {
            let ext = path.extension().ok_or(UNSUPPORTED)?;
            for n in 1..=10000 {
                let mut name = path.file_stem().unwrap_or_default().to_owned();
                name.push(if n == 1 {
                    " copy.".to_owned()
                } else {
                    format!(" copy {n}.")
                });
                name.push(ext);
                let dest = dir.join(name);
                match fs::symlink_metadata(&dest) {
                    Ok(_) => continue,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(io_error(e)),
                }
                output::write_file(&dest, None, |file| {
                    file.write_all(&updated).map_err(io_error)
                })?;
                return Ok(dest);
            }
            return Err("An image already exists there.".into());
        }
        if meta.permissions().readonly() {
            return Err("This file is read-only.".into());
        }
        output::write_file(path, Some(meta), |file| {
            file.write_all(&updated).map_err(io_error)?;
            verify_original(path, &self.revision, &original)
        })?;
        Ok(path.clone())
    }
}
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) fn gps_fixture() -> Vec<u8> {
    tests::jpeg(true)
}

#[cfg(test)]
mod editor_tests;

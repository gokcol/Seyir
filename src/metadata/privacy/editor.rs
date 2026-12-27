//! Construct the per-file patch and read the serialized result back. Only
//! synchronized edits enter this path. General privacy reports omit coordinates.
use super::{Change, Field, Format, Summary, UNSAFE, Value, rewrite, xmp};
use crate::metadata::{
    MAX_EDIT_FILE_BYTES,
    fields::{Key, Sources, Values},
    headers,
};

pub(crate) const PAIR: &str = "Enter or clear latitude and longitude together.";

fn prepare(mut edits: Values, before: &Sources) -> Result<Values, String> {
    use Key::*;
    if edits.contains_key(&Latitude) || edits.contains_key(&Longitude) {
        let present = |key| {
            edits
                .get(&key)
                .map(String::as_str)
                .or_else(|| before.preferred(key))
                .is_some_and(|s| !s.is_empty())
        };
        if present(Latitude) != present(Longitude) {
            return Err(PAIR.into());
        }
        // If only one coordinate is corrected, a new namespace still needs
        // the other one. Never choose between conflicting partners silently.
        for k in [Latitude, Longitude] {
            if !edits.contains_key(&k)
                && let Some(value) = before.preferred(k)
            {
                if before
                    .entries()
                    .iter()
                    .any(|(_, map)| map.get(&k).is_some_and(|v| v != value))
                {
                    return Err(PAIR.into());
                }
                if before.missing_copy(k, false) {
                    edits.insert(k, value.to_owned());
                }
            }
        }
    }
    Ok(edits)
}

fn comparison(before: &Sources, after: &Sources, edits: &Values) -> Vec<Field> {
    let mut out = vec![];
    for &key in Key::ALL {
        if key.coordinates() && !edits.contains_key(&key) {
            continue;
        }
        let mut rows: Vec<Field> = vec![];
        for ((source, old), (_, new)) in before.entries().into_iter().zip(after.entries()) {
            let a = old.get(&key);
            let b = new.get(&key);
            if a.is_none() && b.is_none() {
                continue;
            }
            let from = a.cloned().map(Value::Text);
            let to = b.cloned().map(Value::Text);
            // Collapse equivalent records, while keeping conflicting values
            // visible and labelled by their actual storage format.
            if let Some(same) = rows.iter_mut().find(|f| f.before == from && f.after == to) {
                same.source = match (same.source, source) {
                    ("EXIF", "XMP") => "EXIF · XMP",
                    ("EXIF", "IPTC") => "EXIF · IPTC",
                    ("XMP", "IPTC") => "XMP · IPTC",
                    _ => "EXIF · XMP · IPTC",
                };
            } else {
                rows.push(Field {
                    label: key.label().into(),
                    source,
                    before: from,
                    after: to,
                });
            }
        }
        if key == Key::Resolution
            && let Some((source, _)) = after.density.as_ref().or(before.density.as_ref())
        {
            let native =
                |data: &Sources| data.density.as_ref().map(|(_, v)| Value::Text(v.clone()));
            let from = native(before);
            let to = native(after);
            if !rows.iter().any(|row| row.before == from && row.after == to) {
                rows.push(Field {
                    label: key.label().into(),
                    source,
                    before: from,
                    after: to,
                });
            }
        }
        // Show replacements before copies into empty namespaces, including
        // when a long caption takes up the entire preview viewport.
        rows.sort_by_key(|r| r.before.is_none());
        out.extend(rows);
    }
    out.sort_by_key(|field| !field.changed());
    out
}

pub(super) fn apply(
    data: &[u8],
    edits: &Values,
    rules: super::Rules,
) -> Result<super::Prepared, String> {
    let kind = Format::detect(data).ok_or(super::UNSUPPORTED)?;
    let before = headers::sources(data)?;
    let edits = prepare(rules.resolve(edits.clone(), &before)?, &before)?;
    let mut summary = Summary::default();
    if edits.is_empty() {
        return Ok(super::Prepared {
            bytes: data.to_vec(),
            summary,
            fields: Some(comparison(&before, &before, &edits)),
        });
    }
    let mut result = rewrite::run(kind, data, &Change::Sync(edits.clone()), &mut summary)?;
    let layout = kind.inspect(&result)?;
    if let Some(reason) = layout.edit_note {
        return Err(reason);
    }
    let packet = xmp::sync::update(layout.packet.as_deref(), &edits)?;
    if layout.packet.as_deref().unwrap_or_default() != packet {
        let mut updated = Vec::new();
        kind.rewrite(&result, &layout, &packet, &mut updated)?;
        result = updated;
    }
    if result.len() as u64 > MAX_EDIT_FILE_BYTES {
        return Err(super::LIMIT.into());
    }
    let after = headers::sources(&result)?;
    for (&key, new) in &edits {
        if new.is_empty() {
            if after.preferred(key).is_some() {
                return Err(UNSAFE.into());
            }
        } else if after.missing_copy(key, matches!(kind, Format::Jpeg)) {
            return Err(UNSAFE.into());
        }
    }
    let fields = comparison(&before, &after, &edits);
    for &key in Key::ALL {
        if fields.iter().any(|f| f.changed() && f.label == key.label()) {
            summary.mark(key.label());
        }
    }
    if !summary.changed() {
        result.clear();
        result.extend_from_slice(data);
    }
    Ok(super::Prepared {
        bytes: result,
        summary,
        fields: Some(fields),
    })
}

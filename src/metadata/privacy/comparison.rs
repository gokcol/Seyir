//! Privacy and time-shift reports exclude coordinates, embedded previews,
//! opaque tags and image buffers. Explicit edits use the editor's comparison.
use super::Summary;
use crate::metadata::headers;
use std::io::Cursor;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Value {
    Text(String),
    Embedded,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Field {
    pub label: String,
    pub source: &'static str,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

impl Field {
    pub fn changed(&self) -> bool {
        self.before != self.after
    }
}

type Values = Vec<(String, &'static str, Value)>;

fn values(bytes: &[u8]) -> Option<Values> {
    let info = headers::inspect(Cursor::new(bytes)).filter(|i| !i.inconsistent)?;
    let mut values = Vec::new();
    for (label, mut value) in info.details {
        if label == "Location" {
            continue;
        }
        if label == "Date taken" {
            value = value.replacen(':', "-", 2);
        }
        values.push((label, "", Value::Text(value)));
    }
    if info.gps || info.location {
        values.push((
            "Location".into(),
            "",
            if info.gps {
                Value::Text("GPS".into())
            } else {
                Value::Embedded
            },
        ));
    }
    if info.profile {
        values.push(("ICC profile".into(), "", Value::Embedded));
    }
    if !info.iptc_keywords.is_empty() {
        values.push(("Keywords".into(), "IPTC", Value::Text(info.iptc_keywords)));
    }
    for time in info.xmp_times {
        values.push((
            "Date taken".into(),
            "XMP",
            Value::Text(time.replacen('T', " ", 1)),
        ));
    }
    if let Some(taken) = info.iptc_taken {
        values.push(("Date taken".into(), "IPTC", Value::Text(taken)));
    }
    if info.xmp {
        values.push(("XMP".into(), "", Value::Embedded));
    }
    if info.exif {
        values.push(("EXIF".into(), "", Value::Embedded));
    }
    Some(values)
}

pub(super) fn compare(original: &[u8], result: &[u8], summary: &Summary) -> Option<Vec<Field>> {
    let before = values(original)?;
    let mut after = values(result)?;
    let mut fields = Vec::new();
    for (label, source, old) in before {
        let new = after
            .iter()
            .position(|(name, scope, _)| &label == name && scope == &source)
            .map(|i| after.remove(i).2);
        fields.push(Field {
            label,
            source,
            before: Some(old),
            after: new,
        });
    }
    for (label, source, value) in after {
        fields.push(Field {
            label,
            source,
            before: None,
            after: Some(value),
        });
    }
    // Some stripped, opaque blocks have no textual representation. Show their
    // presence without extracting thumbnails, maker notes or GPS coordinates.
    for &label in summary.labels() {
        if matches!(
            label,
            "Location" | "Thumbnail" | "Comments" | "IPTC" | "ICC profile" | "Color profile"
        ) && !fields.iter().any(|f| f.label == label)
        {
            fields.push(Field {
                label: label.into(),
                source: "",
                before: Some(Value::Embedded),
                after: None,
            });
        }
    }
    fields.sort_by_key(|field| !field.changed());
    Some(fields)
}

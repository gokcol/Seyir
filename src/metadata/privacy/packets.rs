//! Handle location fields duplicated outside EXIF. Match XML local names,
//! irrespective of the namespace prefix used by a particular photo editor.
use super::{Change, Summary, UNSAFE, malformed};

pub(in crate::metadata) fn location(name: &str) -> bool {
    let key = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    key.starts_with("gps")
        || key.starts_with("location")
        || matches!(
            key.as_str(),
            "sublocation" | "contentlocation" | "iptclocation" | "shootinglocation"
        )
        || key.starts_with("ciadr")
        || key.starts_with("geolocation")
        || key.starts_with("geotag")
        || matches!(
            key.as_str(),
            "latitude"
                | "longitude"
                | "altitude"
                | "city"
                | "country"
                | "countrycode"
                | "countryname"
                | "province"
                | "state"
                | "provincestate"
                | "address"
                | "worldregion"
                | "geodata"
                | "regionname"
        )
}
pub(in crate::metadata) fn shift_xml(value: &str, seconds: i64) -> Result<String, String> {
    // Shift the local clock and copy the original precision and UTC offset
    // verbatim. Never interpret a camera time using the computer's time zone.
    let (clock, suffix) = value.split_at_checked(19).ok_or(super::INVALID_SHIFT)?;
    let shifted = super::shifted(clock, "%Y-%m-%dT%H:%M:%S", seconds)?;
    let mut zone = suffix;
    if let Some(fraction) = zone.strip_prefix('.') {
        zone = fraction.trim_start_matches(|c: char| c.is_ascii_digit());
        if zone.len() == fraction.len() {
            return Err(super::INVALID_SHIFT.into());
        }
    }
    if !matches!(zone, "" | "Z")
        && (!matches!(zone.len(), 5 | 6)
            || !zone.starts_with(['-', '+'])
            || chrono::DateTime::parse_from_str(&format!("{clock}{zone}"), "%Y-%m-%dT%H:%M:%S%z")
                .is_err())
    {
        return Err(super::INVALID_SHIFT.into());
    }
    Ok(shifted + suffix)
}
pub(super) fn xml(
    packet: &[u8],
    change: &Change,
    summary: &mut Summary,
) -> Result<Vec<u8>, String> {
    if change.strip() {
        summary.mark("XMP");
        if packet.len() <= 1024 * 1024
            && let Ok(fields) = super::xmp::read(packet)
        {
            for (label, value) in super::LABELS.iter().zip(fields.values()) {
                if !value.is_empty() {
                    summary.mark(label);
                }
            }
        }
        return Ok(vec![]);
    }
    // The synchronized editor updates (or adds) the entire standard packet
    // in one pass after the container metadata has been rewritten.
    if matches!(change, Change::Sync(_))
        || (matches!(change, Change::Edit(_)) && change.date().is_none())
    {
        return Ok(packet.to_vec());
    }
    if packet.len() > 1024 * 1024 {
        return Err(UNSAFE.into());
    }
    let s = std::str::from_utf8(packet)
        .map_err(|_| UNSAFE)?
        .trim_end_matches('\0');
    let doc = roxmltree::Document::parse(s).map_err(|_| UNSAFE)?;
    let capture = matches!(change, Change::Shift(_)) || change.date().is_some();
    let mut edits = Vec::new();
    if capture {
        for field in super::xmp::capture_fields(&doc)? {
            match change {
                Change::Shift(seconds) => {
                    edits.push((field.content, shift_xml(&field.value, *seconds)?))
                }
                _ if change.date() == Some("") => edits.push((field.field, String::new())),
                _ => edits.push((field.content, change.date().unwrap().replace(' ', "T"))),
            }
        }
        // Capture fields are in priority order, not necessarily file order.
        edits.sort_unstable_by_key(|(range, _)| range.start);
    } else {
        // A location scrub must also remove fields in secondary subjects.
        let mut skip = 0;
        for node in doc.descendants().filter(|n| n.is_element()) {
            if node.range().start < skip {
                continue;
            }
            if location(node.tag_name().name()) {
                skip = node.range().end;
                edits.push((node.range(), String::new()));
                continue;
            }
            for attr in node.attributes().filter(|a| location(a.name())) {
                edits.push((attr.range(), String::new()));
            }
        }
    }
    if edits.is_empty() {
        return Ok(packet.to_vec());
    }
    let mut out = s.to_owned();
    for (range, value) in edits.into_iter().rev() {
        out.replace_range(range, &value);
    }
    roxmltree::Document::parse(&out).map_err(|_| UNSAFE)?;
    if out != s {
        summary.mark(if capture { "Date taken" } else { "Location" });
    }
    Ok(out.into_bytes())
}

fn iim(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < data.len() {
        let start = pos;
        let hdr = data.get(start..start + 5).ok_or_else(malformed)?;
        if hdr[0] != 0x1c {
            return Err(UNSAFE.into());
        }
        pos += 5;
        let mut len = u16::from_be_bytes([hdr[3], hdr[4]]) as usize;
        if len & 0x8000 != 0 {
            let n = len & 0x7fff;
            if !(1..=4).contains(&n) {
                return Err(UNSAFE.into());
            }
            let wide = data.get(pos..pos + n).ok_or_else(malformed)?;
            len = wide.iter().fold(0, |a, b| a * 256 + usize::from(*b));
            pos += n;
        }
        pos += len;
        if pos > data.len() {
            return Err(malformed());
        }
        if hdr[1] != 2 || !matches!(hdr[2], 26 | 27 | 90 | 92 | 95 | 100 | 101) {
            out.extend(&data[start..pos]);
        }
    }
    Ok(out)
}
pub(super) fn photoshop(
    data: &[u8],
    change: &Change,
    summary: &mut Summary,
) -> Result<Vec<u8>, String> {
    let prefix = b"Photoshop 3.0\0";
    if !data.starts_with(prefix) {
        return Err(UNSAFE.into());
    }
    let mut pos = prefix.len();
    let mut out = prefix.to_vec();
    while pos < data.len() {
        let start = pos;
        let hdr = data.get(pos..pos + 7).ok_or_else(malformed)?;
        if &hdr[..4] != b"8BIM" {
            return Err(UNSAFE.into());
        }
        let id = u16::from_be_bytes([hdr[4], hdr[5]]);
        pos += 6 + (usize::from(hdr[6]) + 1).next_multiple_of(2);
        let len = u32::from_be_bytes(
            data.get(pos..pos + 4)
                .ok_or_else(malformed)?
                .try_into()
                .unwrap(),
        ) as usize;
        let value = data.get(pos + 4..pos + 4 + len).ok_or_else(malformed)?;
        let end = pos + 4 + len.next_multiple_of(2);
        if end > data.len() {
            return Err(malformed());
        }
        let updated = match id {
            0x0404 => iim(value)?,
            0x0424 => xml(value, change, summary)?,
            0x0422 | 0x0423 => super::tiff::apply(value, change, summary)?,
            _ => value.to_vec(),
        };
        if updated != value {
            summary.mark("Location");
            if !updated.is_empty() {
                out.extend(&data[start..pos]);
                out.extend((updated.len() as u32).to_be_bytes());
                out.extend(&updated);
                if updated.len() % 2 == 1 {
                    out.push(0);
                }
            }
        } else {
            out.extend(&data[start..end]);
        }
        pos = end;
    }
    if out.len() == prefix.len() {
        out.clear();
    }
    Ok(out)
}

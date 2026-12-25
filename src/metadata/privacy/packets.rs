//! Handle location fields duplicated outside EXIF. Match XML local names,
//! irrespective of the namespace prefix used by a particular photo editor.
use super::{Change, Summary, UNSAFE, malformed};

pub(super) fn location(name: &str) -> bool {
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
fn date(name: &str) -> bool {
    matches!(name, "DateTimeOriginal" | "CreateDate" | "DateCreated")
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
    if matches!(change, Change::Edit(_)) && change.date().is_none() {
        return Ok(packet.to_vec());
    }
    if packet.len() > 1024 * 1024 {
        return Err(UNSAFE.into());
    }
    let s = std::str::from_utf8(packet)
        .map_err(|_| UNSAFE)?
        .trim_end_matches('\0');
    let doc = roxmltree::Document::parse(s).map_err(|_| UNSAFE)?;
    let capture = change.date().map(|d| d.replace(' ', "T"));
    let matches = |name: &str| {
        if capture.is_some() {
            date(name)
        } else {
            location(name)
        }
    };
    let set = capture.as_deref().filter(|s| !s.is_empty());
    let mut edits = Vec::new();
    let mut skip = 0;
    for node in doc.descendants().filter(|n| n.is_element()) {
        if node.range().start < skip {
            continue;
        }
        if matches(node.tag_name().name()) {
            skip = node.range().end;
            if let Some(value) = set {
                let n = node
                    .first_child()
                    .filter(|n| n.is_text() && n.next_sibling().is_none())
                    .ok_or(UNSAFE)?;
                edits.push((n.range(), value));
            } else {
                edits.push((node.range(), ""));
            }
            continue;
        }
        for attr in node.attributes().filter(|a| matches(a.name())) {
            if let Some(value) = set {
                edits.push((attr.range_value(), value));
            } else {
                edits.push((attr.range(), ""));
            }
        }
    }
    if edits.is_empty() {
        return Ok(packet.to_vec());
    }
    let mut out = s.to_owned();
    for (range, value) in edits.into_iter().rev() {
        out.replace_range(range, value);
    }
    roxmltree::Document::parse(&out).map_err(|_| UNSAFE)?;
    if out != s {
        summary.mark(if capture.is_some() {
            "Date taken"
        } else {
            "Location"
        });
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

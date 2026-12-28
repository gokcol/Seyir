//! Synchronized fields in a JPEG Photoshop APP13 packet. Preserve the Pascal
//! resource names, unrelated resources and untouched dataset bytes verbatim.
use crate::metadata::{
    fields::{Key, Values},
    privacy::{INVALID_DATE, valid_date},
};
use chrono::{NaiveDateTime, TimeDelta};
use std::collections::BTreeMap;

const PREFIX: &[u8] = b"Photoshop 3.0\0";
const MAX_PACKET: usize = u16::MAX as usize - 2;
const UNSAFE: &str = "This metadata layout cannot be changed safely.";
const INVALID_SHIFT: &str = "Invalid or out-of-range capture time.";
const UTF8: &[u8] = b"\x1b%G";
const FIELDS: &[(u8, Key)] = &[
    (5, Key::Title),
    (25, Key::Keywords),
    (65, Key::Software),
    (80, Key::Author),
    (90, Key::City),
    (101, Key::Country),
    (116, Key::Copyright),
    (120, Key::Description),
];
const CLOCKS: &[(u8, u8, Key)] = &[(55, 60, Key::Taken), (62, 63, Key::Digitized)];

pub(in crate::metadata) fn supports(key: Key) -> bool {
    FIELDS.iter().any(|&(_, k)| k == key) || CLOCKS.iter().any(|&(_, _, k)| k == key)
}

pub(in crate::metadata) fn applies(edits: &Values) -> bool {
    edits.keys().copied().any(supports)
}

fn take<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], String> {
    input
        .split_off(..N)
        .and_then(|a| a.try_into().ok())
        .ok_or_else(|| UNSAFE.to_owned())
}

struct Resource<'a> {
    id: u16,
    raw: &'a [u8],
    header: &'a [u8],
    data: &'a [u8],
}

fn resources(packet: &[u8]) -> Result<Vec<Resource<'_>>, String> {
    if packet.len() > MAX_PACKET {
        return Err(UNSAFE.into());
    }
    let mut rest = packet.strip_prefix(PREFIX).ok_or(UNSAFE)?;
    let mut list = Vec::new();
    let mut seen = false;
    while !rest.is_empty() {
        let raw = rest;
        rest = rest.strip_prefix(b"8BIM").ok_or(UNSAFE)?;
        let id = u16::from_be_bytes(take(&mut rest)?);
        if id == 0x0404 && std::mem::replace(&mut seen, true) {
            return Err(UNSAFE.into());
        }
        let name = (usize::from(*rest.first().ok_or(UNSAFE)?) + 1).next_multiple_of(2);
        rest.split_off(..name).ok_or(UNSAFE)?;
        let header = &raw[..raw.len() - rest.len()];
        let len = u32::from_be_bytes(take(&mut rest)?) as usize;
        let data = rest.split_off(..len).ok_or(UNSAFE)?;
        if len % 2 == 1 {
            rest.split_off(..1).ok_or(UNSAFE)?;
        }
        list.push(Resource {
            id,
            raw: &raw[..raw.len() - rest.len()],
            header,
            data,
        });
    }
    Ok(list)
}

struct Record<'a> {
    id: [u8; 2],
    raw: &'a [u8],
    data: &'a [u8],
}
fn records(mut bytes: &[u8]) -> Result<Vec<Record<'_>>, String> {
    let mut list = Vec::new();
    while !bytes.is_empty() {
        let raw = bytes;
        bytes = bytes.strip_prefix(&[0x1c]).ok_or(UNSAFE)?;
        let id = take(&mut bytes)?;
        let mut len = u16::from_be_bytes(take(&mut bytes)?) as usize;
        if len & 0x8000 != 0 {
            let width = len & 0x7fff;
            if !(1..=4).contains(&width) {
                return Err(UNSAFE.into());
            }
            len = bytes
                .split_off(..width)
                .ok_or(UNSAFE)?
                .iter()
                .fold(0, |n, b| n * 256 + usize::from(*b));
        }
        let data = bytes.split_off(..len).ok_or(UNSAFE)?;
        list.push(Record {
            id,
            raw: &raw[..raw.len() - bytes.len()],
            data,
        });
    }
    Ok(list)
}

fn unique<'a>(records: &[Record<'a>], id: [u8; 2]) -> Result<Option<&'a [u8]>, String> {
    let mut values = records.iter().filter(|r| r.id == id);
    let value = values.next().map(|r| r.data);
    if values.next().is_some() {
        return Err(UNSAFE.into());
    }
    Ok(value)
}

fn text_key([record, id]: [u8; 2]) -> Option<Key> {
    if record != 2 {
        return None;
    }
    FIELDS.iter().find(|&&(n, _)| id == n).map(|&(_, k)| k)
}

fn latin1(records: &[Record<'_>]) -> Result<bool, String> {
    match unique(records, [1, 90])? {
        Some(UTF8) => Ok(false),
        Some(b"\x1b-A") => Ok(true),
        Some(_) => Err(UNSAFE.into()),
        None => Ok(records
            .iter()
            .any(|r| text_key(r.id).is_some() && std::str::from_utf8(r.data).is_err())),
    }
}
fn decode(value: &[u8], latin: bool) -> Result<String, String> {
    let text = if latin {
        value.iter().copied().map(char::from).collect::<String>()
    } else {
        std::str::from_utf8(value).map_err(|_| UNSAFE)?.to_owned()
    };
    let text = text.trim_end_matches('\0');
    if text.contains('\0') {
        return Err(UNSAFE.into());
    }
    Ok(text.to_owned())
}

fn clock(records: &[Record<'_>], date: u8, time: u8) -> Result<Option<NaiveDateTime>, String> {
    let (Some(day), Some(hour)) = (unique(records, [2, date])?, unique(records, [2, time])?) else {
        // An incomplete date is not a midnight timestamp.
        return Ok(None);
    };
    if day.len() != 8 || !matches!(hour.len(), 6 | 11) {
        return Err(INVALID_SHIFT.into());
    }
    let stamp = String::from_utf8([day, &hour[..6]].concat()).map_err(|_| INVALID_SHIFT)?;
    if hour.len() > 6 {
        let zone = std::str::from_utf8(&hour[6..]).map_err(|_| INVALID_SHIFT)?;
        chrono::DateTime::parse_from_str(&format!("{stamp}{zone}"), "%Y%m%d%H%M%S%z")
            .map_err(|_| INVALID_SHIFT)?;
    }
    let value = NaiveDateTime::parse_from_str(&stamp, "%Y%m%d%H%M%S").map_err(|_| INVALID_SHIFT)?;
    if value.format("%Y%m%d%H%M%S").to_string() != stamp
        || stamp.starts_with("0000")
        || stamp.ends_with("60")
    {
        return Err(INVALID_SHIFT.into());
    }
    Ok(Some(value))
}
fn extract(records: &[Record<'_>]) -> Result<Values, String> {
    let mut values = Values::new();
    let latin = latin1(records)?;
    for r in records {
        let Some(key) = text_key(r.id) else { continue };
        let text = decode(r.data, latin)?;
        if text.is_empty() {
            continue;
        }
        if let Some(existing) = values.get_mut(&key) {
            if !matches!(key, Key::Author | Key::Keywords) {
                return Err(UNSAFE.into());
            }
            existing.push_str(", ");
            existing.push_str(&text);
        } else {
            values.insert(key, text);
        }
    }
    for &(date, time, k) in CLOCKS {
        if let Some(value) = clock(records, date, time)? {
            values.insert(k, value.to_string());
        }
    }
    Ok(values)
}

pub(in crate::metadata) fn read(packet: &[u8]) -> Result<Values, String> {
    if !packet.starts_with(PREFIX) {
        return Ok(Values::new());
    }
    for r in resources(packet)? {
        if r.id == 0x0404 {
            return extract(&records(r.data)?);
        }
    }
    Ok(Values::new())
}

fn emit(out: &mut Vec<u8>, id: [u8; 2], bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_PACKET || out.len() + 5 + bytes.len() > MAX_PACKET {
        return Err(UNSAFE.into());
    }
    out.push(0x1c);
    out.extend(id);
    if bytes.len() > 0x7fff {
        out.extend([0x80, 0x02]);
    }
    out.extend((bytes.len() as u16).to_be_bytes());
    out.extend(bytes);
    Ok(())
}

fn changed_iim(input: &[u8], edits: &Values) -> Result<Vec<u8>, String> {
    let fields = records(input)?;
    let before = extract(&fields)?;
    let changed = |key| {
        edits
            .get(&key)
            .filter(|new| new.as_str() != before.get(&key).map_or("", String::as_str))
    };
    let legacy = latin1(&fields)?;
    let upgrade = legacy
        && FIELDS
            .iter()
            .any(|&(_, k)| changed(k).is_some_and(|s| s.chars().any(|c| c as u32 > 255)));
    let mut changes = BTreeMap::new();
    for &(id, key) in FIELDS {
        let Some(s) = changed(key) else {
            continue;
        };
        let mut data = Vec::new();
        let repeated = key == Key::Keywords;
        for item in s.split(|c| repeated && c == ',') {
            let item = if repeated { item.trim() } else { item };
            if item.is_empty() {
                continue;
            }
            if item.len() > MAX_PACKET || item.contains('\0') {
                return Err(UNSAFE.into());
            }
            if legacy && !upgrade {
                emit(
                    &mut data,
                    [2, id],
                    &item.chars().map(|c| c as u8).collect::<Vec<_>>(),
                )?;
            } else {
                emit(&mut data, [2, id], item.as_bytes())?;
            }
        }
        changes.insert(id, data);
    }
    for &(date, time, key) in CLOCKS {
        let Some(s) = edits.get(&key) else {
            continue;
        };
        if before.get(&key) == Some(s) {
            continue;
        }
        let mut day = Vec::new();
        let mut hour = Vec::new();
        if !s.is_empty() {
            if !valid_date(s) {
                return Err(INVALID_DATE.into());
            }
            emit(&mut day, [2, date], s[..10].replace('-', "").as_bytes())?;
            let mut time_data = s[11..].replace(':', "").into_bytes();
            if before.contains_key(&key)
                && let Some(old) = unique(&fields, [2, time])?
                && let Some(zone) = old.get(6..)
            {
                time_data.extend(zone);
            }
            emit(&mut hour, [2, time], &time_data)?;
        }
        changes.insert(date, day);
        changes.insert(time, hour);
    }
    if changes.is_empty() {
        return Ok(input.to_vec());
    }
    let mut out = Vec::new();
    let mut add_charset = unique(&fields, [1, 90])?.is_none()
        && (!legacy || upgrade)
        && FIELDS
            .iter()
            .any(|&(_, k)| changed(k).is_some_and(|s| !s.is_ascii()));
    // A new global character set must not silently reinterpret unsupported
    // fields (for example, a legacy credit or a caption writer's name).
    if (add_charset || upgrade)
        && fields
            .iter()
            .any(|r| r.id[0] == 2 && text_key(r.id).is_none() && !r.data.is_ascii())
    {
        return Err(UNSAFE.into());
    }
    if fields.is_empty() {
        if changes.values().all(Vec::is_empty) {
            return Ok(out);
        }
        emit(&mut out, [1, 90], UTF8)?;
        emit(&mut out, [2, 0], &[0, 4])?;
        add_charset = false;
    }
    for field in &fields {
        if add_charset && field.id[0] >= 2 {
            emit(&mut out, [1, 90], UTF8)?;
            add_charset = false;
        }
        if field.id[0] == 2
            && let Some(bytes) = changes.get_mut(&field.id[1])
        {
            out.append(bytes);
        } else if upgrade && field.id == [1, 90] {
            emit(&mut out, [1, 90], UTF8)?;
        } else if upgrade && text_key(field.id).is_some() && !field.data.is_ascii() {
            emit(&mut out, field.id, decode(field.data, true)?.as_bytes())?;
        } else {
            out.extend(field.raw);
        }
    }
    if add_charset {
        emit(&mut out, [1, 90], UTF8)?;
    }
    for bytes in changes.into_values() {
        out.extend(bytes);
    }
    if records(&out)?
        .iter()
        .all(|r| matches!(r.id, [1, 90] | [2, 0]))
    {
        out.clear();
    }
    Ok(out)
}

fn put_resource(out: &mut Vec<u8>, header: &[u8], iim: &[u8]) {
    if iim.is_empty() {
        return;
    }
    out.extend(header);
    out.extend((iim.len() as u32).to_be_bytes());
    out.extend(iim);
    if iim.len() % 2 == 1 {
        out.push(0);
    }
}

// Only carry the IIM records across pixel changes. Photoshop resources
// may contain a thumbnail or an alternate rendition of the original.
pub(in crate::metadata) fn for_pixels(packet: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = PREFIX.to_vec();
    for r in resources(packet)? {
        if r.id != 0x0404 {
            continue;
        }
        let mut safe = Vec::new();
        for item in records(r.data)? {
            // Envelope and application records, excluding preview 2:200..202.
            if matches!(item.id, [1, _] | [2, 0..=199]) {
                safe.extend_from_slice(item.raw)
            }
        }
        put_resource(&mut out, b"8BIM\x04\x04\0\0", &safe);
    }
    if out.len() == PREFIX.len() {
        out.clear();
    }
    Ok(out)
}

pub(in crate::metadata) fn update(
    original: Option<&[u8]>,
    edits: &Values,
) -> Result<Vec<u8>, String> {
    let packet = original.unwrap_or_default();
    if !applies(edits) {
        return Ok(packet.to_vec());
    }
    let list = resources(original.unwrap_or(PREFIX))?;
    let old = list.iter().find(|r| r.id == 0x0404);
    let data = old.map_or(&[][..], |r| r.data);
    let updated = changed_iim(data, edits)?;
    if data == updated {
        return Ok(packet.to_vec());
    }
    let mut out = PREFIX.to_vec();
    for r in &list {
        match r.id {
            0x0404 => put_resource(&mut out, r.header, &updated),
            0x0425 => {} // An IPTC digest calculated before the edit is stale.
            0x0422..=0x0424 => return Err(UNSAFE.into()), // A second EXIF or XMP copy.
            _ => out.extend(r.raw),
        }
    }
    if old.is_none() {
        put_resource(&mut out, b"8BIM\x04\x04\0\0", &updated);
    }
    if out.len() > MAX_PACKET {
        return Err(UNSAFE.into());
    }
    if out.len() == PREFIX.len() {
        out.clear();
    }
    Ok(out)
}

pub(in crate::metadata) fn capture_time(packet: &[u8]) -> Result<Option<NaiveDateTime>, String> {
    if packet.starts_with(PREFIX) {
        for r in resources(packet)? {
            if r.id == 0x0404 {
                return clock(&records(r.data)?, 55, 60);
            }
        }
    }
    Ok(None)
}

pub(in crate::metadata) fn shift(packet: &[u8], seconds: i64) -> Result<Vec<u8>, String> {
    let Some(taken) = capture_time(packet)? else {
        return Ok(packet.to_vec());
    };
    let delta = TimeDelta::try_seconds(seconds).ok_or(INVALID_SHIFT)?;
    let value = taken
        .checked_add_signed(delta)
        .ok_or(INVALID_SHIFT)?
        .to_string();
    update(Some(packet), &Values::from([(Key::Taken, value)]))
}

#[cfg(test)]
mod tests {
    use super::{Key::*, *};

    fn fixture(data: &[u8]) -> Vec<u8> {
        let mut output = PREFIX.to_vec();
        put_resource(&mut output, b"8BIM\x04\x04\x02AB\0", data);
        output
    }

    #[test]
    fn unicode_capture_and_descriptive_fields_round_trip_and_clear() {
        let values = Values::from([
            (Title, "Familie 📷".into()),
            (Description, "This, and that.\n".repeat(100)),
            (Author, "João, İpek".into()),
            (Copyright, "© 2026".into()),
            (Keywords, "水, jardin, θάλασσα".into()),
            (Taken, "1942-12-24 12:00:05".into()),
            (Digitized, "2026-10-10 17:32:58".into()),
            (City, "İstanbul".into()),
            (Country, "Türkiye".into()),
            (Software, "Scanner".into()),
        ]);
        let bytes = update(None, &values).unwrap();
        let mut keywords = String::new();
        super::super::append(&bytes, &mut keywords).unwrap();
        assert_eq!(keywords, values[&Keywords]);
        assert_eq!(read(&bytes).unwrap(), values);
        assert_eq!(update(Some(&bytes), &values).unwrap(), bytes);
        let empty = values.keys().map(|&key| (key, String::new())).collect();
        assert!(update(Some(&bytes), &empty).unwrap().is_empty());
        assert!(update(None, &empty).unwrap().is_empty());
        assert!(
            update(None, &Values::from([(Make, "Nikon".into())]))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn legacy_packet_retains_resources_and_upgrades_text_only_when_needed() {
        let mut bytes =
            fixture(b"\x1c\x02\x05\0\x04caf\xe9\x1c\x02\x19\x80\x01\x03sea\x1c\x02\x28\0\x04stay");
        put_resource(&mut bytes, b"8BIM\x04\x25\0\0", &[4; 16]);
        let extra = b"8BIM\x04\x0f\x01A\0\0\0\x03ICC\0";
        bytes.extend(extra);
        let edited = update(Some(&bytes), &Values::from([(City, "Málaga".into())])).unwrap();
        assert!(edited.ends_with(extra));
        assert!(edited.starts_with(b"Photoshop 3.0\x008BIM\x04\x04\x02AB\0"));
        assert!(edited.windows(6).any(|s| s == b"M\xe1laga"));
        assert!(resources(&edited).unwrap().iter().all(|r| r.id != 0x0425));
        let upgraded = update(
            Some(&edited),
            &Values::from([(Country, "日本".into()), (Keywords, String::new())]),
        )
        .unwrap();
        let result = read(&upgraded).unwrap();
        assert_eq!(result[&Title], "café");
        assert_eq!(result[&City], "Málaga");
        assert_eq!(result[&Country], "日本");
        assert!(!result.contains_key(&Keywords));
        assert!(upgraded.windows(4).any(|s| s == b"stay"));
        assert!(upgraded.ends_with(extra));
        assert!(!upgraded.windows(3).any(|s| s == b"sea"));
    }

    #[test]
    fn shifts_change_only_the_original_local_clock_and_keep_its_zone() {
        let bytes = fixture(b"\x1c\x02\x37\0\x0820240229\x1c\x02\x3c\0\x0b235959-0230\x1c\x02\x3e\0\x0820260112\x1c\x02\x3f\0\x06112233");
        let after = shift(&bytes, 1).unwrap();
        let metadata = read(&after).unwrap();
        assert_eq!(metadata[&Taken], "2024-03-01 00:00:00");
        assert_eq!(metadata[&Digitized], "2026-01-12 11:22:33");
        assert!(after.windows(11).any(|s| s == b"000000-0230"));
        assert_eq!(shift(&after, -1).unwrap(), bytes);
        let date_only = fixture(b"\x1c\x02\x37\0\x0820240229");
        assert_eq!(shift(&date_only, 3600).unwrap(), date_only);
        assert!(
            update(Some(&date_only), &Values::from([(Taken, String::new())]))
                .unwrap()
                .is_empty()
        );
        let invalid = fixture(b"\x1c\x02\x37\0\x0820240229\x1c\x02\x3c\0\x0b235959+2999");
        assert!(shift(&invalid, 1).is_err());
    }

    #[test]
    fn ambiguous_corrupt_and_oversized_packets_are_never_partially_written() {
        let edits = Values::from([(Keywords, "🍎".into())]);
        let mut repeated = fixture(b"\x1c\x02\x05\0\x01a");
        repeated.extend_from_within(PREFIX.len()..);
        for damaged in [
            repeated,
            fixture(b"\x1c\x02\x05\0\x01a\x1c\x02\x05\0\x01b"),
            fixture(b"\x1c\x02\x19\x80\x04\xff\xff\xff\xff"),
            fixture(b"\x1c\x01\x5a\0\x03\x1b%G\x1c\x02\x19\0\x01\xff"),
            fixture(b"\x1c\x01\x5a\0\x01?"),
            b"Photoshop 3.0\x008BIM\x04\x04\x00\x00\xff\xff\xff\xff".to_vec(),
        ] {
            assert!(read(&damaged).is_err());
            assert!(update(Some(&damaged), &edits).is_err());
        }
        let unknown = fixture(b"\x1c\x02\x05\0\x04caf\xe9\x1c\x02\x28\0\x01\xe9");
        assert!(update(Some(&unknown), &edits).is_err());
        let unknown = fixture(b"\x1c\x02\x28\0\x01\xe9");
        assert!(update(Some(&unknown), &edits).is_err());
        assert!(update(None, &Values::from([(Title, "x".repeat(MAX_PACKET))])).is_err());
    }
}

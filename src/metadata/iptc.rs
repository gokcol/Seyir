//! Read repeatable IIM 2:25 keywords without decoding other datasets for
//! folder searches. The editor handles the full record in the sync module.
pub(super) mod sync;

use std::borrow::Cow;

const LIMIT: usize = 32 * 1024;

pub(super) fn append(packet: &[u8], keywords: &mut String) -> Option<()> {
    let Some(mut bytes) = packet.strip_prefix(b"Photoshop 3.0\0") else {
        return Some(());
    };
    let mut found = String::new();
    while !bytes.is_empty() {
        bytes = bytes.strip_prefix(b"8BIM")?;
        let id = bytes.split_off(..2)?;
        // The Pascal name (including its length byte) and resource each
        // have independent even-byte alignment.
        let name_len = (usize::from(*bytes.first()?) + 1).next_multiple_of(2);
        bytes.split_off(..name_len)?;
        let len = u32::from_be_bytes(bytes.split_off(..4)?.try_into().ok()?) as usize;
        let resource = bytes.split_off(..len)?;
        if len % 2 == 1 {
            bytes.split_off(..1)?;
        }
        if id == [0x04, 0x04] {
            iim(resource, &mut found)?;
        }
    }
    // Only commit complete resources. A malformed trailer invalidates
    // this segment without losing keywords from earlier APP13 segments.
    add(keywords, &found)
}

fn add(out: &mut String, value: &str) -> Option<()> {
    if !value.is_empty() {
        let separator = if out.is_empty() { "" } else { ", " };
        if out.len() + separator.len() + value.len() > LIMIT {
            return None;
        }
        out.push_str(separator);
        out.push_str(value);
    }
    Some(())
}

fn iim(mut bytes: &[u8], out: &mut String) -> Option<()> {
    let mut utf8 = false;
    while !bytes.is_empty() {
        bytes = bytes.strip_prefix(&[0x1c])?;
        let dataset = bytes.split_off(..2)?;
        let mut len = usize::from(u16::from_be_bytes(bytes.split_off(..2)?.try_into().ok()?));
        if len & 0x8000 != 0 {
            let width = len & 0x7fff;
            if !(1..=4).contains(&width) {
                return None;
            }
            len = bytes
                .split_off(..width)?
                .iter()
                .fold(0, |n, &b| n * 256 + usize::from(b));
        }
        let data = bytes.split_off(..len)?;
        match dataset {
            [1, 90] => utf8 = data == b"\x1b%G",
            [2, 25] => {
                let text: Cow<'_, str> = match std::str::from_utf8(data) {
                    Ok(text) => Cow::Borrowed(text),
                    Err(_) if !utf8 => Cow::Owned(data.iter().copied().map(char::from).collect()),
                    Err(_) => return None,
                };
                let keyword = text.trim_end_matches('\0').trim();
                if keyword.chars().any(char::is_control) {
                    return None;
                }
                add(out, keyword)?;
            }
            _ => {}
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn segment(iim: &[u8]) -> Vec<u8> {
        let mut irb = b"Photoshop 3.0\x008BIM\x04\x04\x02AB\0".to_vec();
        irb.extend((iim.len() as u32).to_be_bytes());
        irb.extend(iim);
        if iim.len() % 2 == 1 {
            irb.push(0);
        }
        irb
    }

    #[test]
    fn iptc_search_reads_keywords_without_captions_or_coordinates() {
        let mut bytes = vec![255, 216];
        for datasets in [
            b"\x1c\x01\x5a\0\x03\x1b%G\x1c\x02\x19\0\x03\xe8\x8a\xb1\x1c\x02\x19\x80\x01\x04rain\x1c\x02\x78\0\x02no".as_slice(),
            b"\x1c\x02\x19\0\x04caf\xe9",
        ] {
            let resource = segment(datasets);
            bytes.extend([255, 0xed]);
            bytes.extend(((resource.len() + 2) as u16).to_be_bytes());
            bytes.extend(resource);
        }
        bytes.extend([255, 0xda]);
        let info = super::super::headers::inspect(Cursor::new(&bytes)).unwrap();
        assert!(!info.inconsistent);
        assert_eq!(info.iptc_keywords, "花, rain, café");
        assert!(info.keywords.is_empty());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("iptc.jpg");
        std::fs::write(&path, bytes).unwrap();
        let properties = super::super::read(&path).unwrap();
        assert!(
            properties
                .details
                .contains(&("IPTC keywords".into(), info.iptc_keywords))
        );
        assert!(
            !properties.can_sync(),
            "ambiguous APP13 must stay read-only in the editor"
        );
        assert!(properties.editable.unwrap().keywords.is_empty());
    }

    #[test]
    fn malformed_or_excessive_keywords_do_not_commit_a_partial_result() {
        let mut words = "first".to_owned();
        for bad in [
            b"\x1c\x02\x19\0\x03sea\x1c".as_slice(),
            b"\x1c\x02\x19\x80\x04\xff\xff\xff\xff",
            b"\x1c\x02\x19\x80\x06",
            b"\x1c\x01\x5a\0\x03\x1b%G\x1c\x02\x19\0\x01\xff",
        ] {
            assert!(append(&segment(bad), &mut words).is_none());
            assert_eq!(words, "first");
        }
        let mut full = "a".repeat(LIMIT);
        assert!(append(&segment(b"\x1c\x02\x19\0\x03sea"), &mut full).is_none());
        assert_eq!(full.len(), LIMIT);
    }
}

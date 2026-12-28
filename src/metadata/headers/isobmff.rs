//! Read a bounded, local EXIF item via HEIF/AVIF item tables. Never search
//! the compressed photo for strings or follow external data references.
use super::{MAX_XMP_BYTES, Read, Seek, block};
use std::io::SeekFrom;

fn number(input: &mut &[u8], n: usize) -> Option<u64> {
    if n > 8 {
        return None;
    }
    Some(
        input
            .split_off(..n)?
            .iter()
            .fold(0, |v, b| (v << 8) | u64::from(*b)),
    )
}
fn next<'a>(input: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let len = number(input, 4)? as usize;
    let name = input.split_off(..4)?;
    Some((name, input.split_off(..len.checked_sub(8)?)?))
}
fn exif_id(mut data: &[u8]) -> Option<u64> {
    let version = number(&mut data, 4)? >> 24;
    let count = number(&mut data, if version == 0 { 2 } else { 4 })?;
    if count > 4096 {
        return None;
    }
    for _ in 0..count {
        let (kind, mut item) = next(&mut data)?;
        if kind != b"infe" {
            continue;
        }
        let v = number(&mut item, 4)? >> 24;
        if !matches!(v, 2 | 3) {
            continue;
        }
        let id = number(&mut item, if v == 2 { 2 } else { 4 })?;
        if number(&mut item, 2)? == 0 && item.starts_with(b"Exif") {
            return Some(id);
        }
    }
    None
}
fn location(mut data: &[u8], id: u64) -> Option<(u64, usize)> {
    let v = number(&mut data, 4)? >> 24;
    if v > 2 {
        return None;
    }
    let a = number(&mut data, 1)? as usize;
    let b = number(&mut data, 1)? as usize;
    let width = if v == 2 { 4 } else { 2 };
    let count = number(&mut data, width)?;
    if count > 4096 {
        return None;
    }
    for _ in 0..count {
        let key = number(&mut data, width)?;
        let method = if v > 0 { number(&mut data, 2)? & 15 } else { 0 };
        let reference = number(&mut data, 2)?;
        let base = number(&mut data, b >> 4)?;
        let n = number(&mut data, 2)? as usize;
        let index = if v > 0 { b & 15 } else { 0 };
        if key != id {
            data.split_off(..n * (index + (a >> 4) + (a & 15)))?;
            continue;
        }
        if method != 0 || reference != 0 || n != 1 {
            return None;
        }
        number(&mut data, index)?;
        let offset = base.checked_add(number(&mut data, a >> 4)?)?;
        let len = number(&mut data, a & 15)?;
        if len < 12 || len > MAX_XMP_BYTES as u64 {
            return None;
        }
        return Some((offset, len as usize));
    }
    None
}
pub(super) fn exif(file: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    let end = file.seek(SeekFrom::End(0)).ok()?;
    let mut at = 0u64;
    for _ in 0..512 {
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut header = [0; 8];
        file.read_exact(&mut header).ok()?;
        let mut length = number(&mut &header[..], 4)?;
        let mut size = 8;
        if length == 1 {
            let mut buf = [0; 8];
            file.read_exact(&mut buf).ok()?;
            length = u64::from_be_bytes(buf);
            size = 16;
        }
        at = at.checked_add(length)?;
        if length < size || at > end {
            return None;
        }
        if &header[4..] != b"meta" {
            continue;
        }
        let data = block(file, usize::try_from(length - size).ok()?)?;
        let mut boxes = data.get(4..)?;
        let (mut id, mut loc) = (None, None);
        while !boxes.is_empty() {
            let (kind, body) = next(&mut boxes)?;
            match kind {
                b"iinf" => id = exif_id(body),
                b"iloc" => loc = Some(body),
                _ => {}
            }
        }
        let (offset, len) = location(loc?, id?)?;
        if offset.checked_add(len as u64)? > end {
            return None;
        }
        file.seek(SeekFrom::Start(offset)).ok()?;
        let bytes = block(file, len)?;
        let start = 4usize.checked_add(number(&mut bytes.as_slice(), 4)? as usize)?;
        return Some(bytes.get(start..)?.to_vec());
    }
    None
}

#[test]
fn gps_in_raw_and_heif_uses_the_item_table_not_a_byte_search() {
    fn atom(kind: &[u8], data: &[u8]) -> Vec<u8> {
        [&((8 + data.len()) as u32).to_be_bytes()[..], kind, data].concat()
    }
    let jpg = crate::metadata::privacy::gps_fixture();
    let tiff = &jpg[12..4 + u16::from_be_bytes([jpg[4], jpg[5]]) as usize];
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cam.dng");
    std::fs::write(&file, tiff).unwrap();
    assert!(crate::metadata::keyword_location(&file).unwrap().1);
    let item = atom(b"infe", b"\x02\0\0\0\0\x01\0\0Exif\0");
    let info = atom(b"iinf", &[&b"\0\0\0\0\0\x01"[..], &item].concat());
    for brand in [b"avif", b"heic"] {
        let mut photo = atom(b"ftyp", brand);
        let data = atom(b"mdat", &[&b"\0\0\0\0"[..], tiff].concat());
        photo.extend(&data);
        let mut pos = b"\0\0\0\0\x44\0\0\x01\0\x01\0\0\0\x01".to_vec();
        pos.extend(20u32.to_be_bytes());
        pos.extend(((data.len() - 8) as u32).to_be_bytes());
        let loc = atom(b"iloc", &pos);
        assert!(super::inspect(std::io::Cursor::new(&photo)).is_some_and(|h| !h.gps));
        photo.extend(atom(b"meta", &[&b"\0\0\0\0"[..], &info, &loc].concat()));
        assert!(super::inspect(std::io::Cursor::new(&photo)).unwrap().gps);
    }
}

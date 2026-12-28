//! EXIF byte offsets are relative to the TIFF header. For selective edits keep
//! unmodified payloads at their original offsets (notably camera maker notes).
pub(in crate::metadata) mod sync;

use super::{Change, Summary, UNSAFE, malformed};
use std::ops::Range;

const GPS: u16 = 0x8825;
const EXIF: u16 = 0x8769;
const TAKEN: u16 = 0x9003;
const UP: u16 = 0x112;
#[derive(Clone, Copy)]
struct Endian(bool);
impl Endian {
    fn short(self, b: &[u8]) -> u16 {
        let v = [b[0], b[1]];
        if self.0 {
            u16::from_le_bytes(v)
        } else {
            u16::from_be_bytes(v)
        }
    }
    fn long(self, b: &[u8]) -> u32 {
        let v = b[..4].try_into().unwrap();
        if self.0 {
            u32::from_le_bytes(v)
        } else {
            u32::from_be_bytes(v)
        }
    }
    fn s(self, v: u16) -> [u8; 2] {
        if self.0 {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    }
    fn l(self, v: usize) -> [u8; 4] {
        if self.0 {
            (v as u32).to_le_bytes()
        } else {
            (v as u32).to_be_bytes()
        }
    }
}
struct Field {
    tag: u16,
    at: usize,
    value: Range<usize>,
}
struct Table {
    at: usize,
    fields: Vec<Field>,
    next: usize,
}
impl Table {
    fn find(&self, tag: u16) -> Option<&Field> {
        self.fields.iter().find(|e| e.tag == tag)
    }
    fn end(&self) -> usize {
        self.at + 6 + 12 * self.fields.len()
    }
    fn pointer(&self, b: &[u8], order: Endian, tag: u16) -> Result<usize, String> {
        let Some(f) = self.find(tag) else {
            return Ok(0);
        };
        if order.short(&b[f.at + 2..]) != 4 || f.value.len() != 4 {
            return Err(malformed());
        }
        Ok(order.long(&b[f.value.clone()]) as usize)
    }
    fn remove(&self, b: &mut [u8], order: Endian, drop: impl Fn(u16) -> bool) {
        let mut n = 0;
        for f in &self.fields {
            if drop(f.tag) {
                if f.value.len() > 4 {
                    b[f.value.clone()].fill(0);
                }
            } else {
                b.copy_within(f.at..f.at + 12, self.at + 2 + n * 12);
                n += 1;
            }
        }
        b[self.at..self.at + 2].copy_from_slice(&order.s(n as u16));
        let tail = self.at + 2 + 12 * n;
        b[tail..self.end()].fill(0);
        b[tail..tail + 4].copy_from_slice(&order.l(self.next));
    }
}
fn table(b: &[u8], o: Endian, at: usize) -> Result<Table, String> {
    if at < 8 {
        return Err(malformed());
    }
    let n = o.short(b.get(at..at + 2).ok_or_else(malformed)?) as usize;
    let end = at + 2 + 12 * n;
    if n > 4096 || end + 4 > b.len() {
        return Err(malformed());
    }
    let mut fields = Vec::with_capacity(n);
    let mut tags = std::collections::HashSet::new();
    for p in (at + 2..end).step_by(12) {
        let tag = o.short(&b[p..]);
        if !tags.insert(tag) {
            return Err(UNSAFE.into());
        }
        let size = match o.short(&b[p + 2..]) {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return Err(malformed()),
        };
        let len = o.long(&b[p + 4..]) as usize * size;
        let start = if len <= 4 {
            p + 8
        } else {
            o.long(&b[p + 8..]) as usize
        };
        if start < 8 || start + len > b.len() {
            return Err(malformed());
        }
        fields.push(Field {
            tag,
            at: p,
            value: start..start + len,
        });
    }
    Ok(Table {
        at,
        fields,
        next: o.long(&b[end..]) as usize,
    })
}
fn header(b: &[u8]) -> Result<(Endian, Table), String> {
    let o = match b.get(..4) {
        Some(b"II*\0") => Endian(true),
        Some(b"MM\0*") => Endian(false),
        _ => return Err(malformed()),
    };
    let at = o.long(b.get(4..8).ok_or_else(malformed)?) as usize;
    Ok((o, table(b, o, at)?))
}
pub(in crate::metadata) fn has_preview(bytes: &[u8]) -> bool {
    let tiff = bytes.strip_prefix(b"Exif\0\0").unwrap_or(bytes);
    header(tiff).is_ok_and(|(_, main)| {
        main.next != 0 || main.find(0x201).is_some() || main.find(0x202).is_some()
    })
}
fn check_ranges(tables: &[Table]) -> Result<(), String> {
    let mut spans = vec![];
    for t in tables {
        spans.push(t.at..t.end());
        spans.extend(
            t.fields
                .iter()
                .filter(|f| f.value.len() > 4)
                .map(|f| f.value.clone()),
        );
    }
    spans.sort_unstable_by_key(|r| r.start);
    if spans.windows(2).any(|pair| pair[0].end > pair[1].start) {
        return Err(UNSAFE.into());
    }
    Ok(())
}
fn wipe_gps(b: &mut [u8], o: Endian, root: Table) -> Result<bool, String> {
    let mut tables = vec![root];
    let mut gps = vec![];
    let mut i = 0;
    while i < tables.len() {
        if tables.len() > 16 {
            return Err(UNSAFE.into());
        }
        if [0x14a, 0x2bc, 0x83bb, 0x8649]
            .iter()
            .any(|tag| tables[i].find(*tag).is_some())
        {
            return Err(UNSAFE.into());
        }
        for p in [
            tables[i].next,
            tables[i].pointer(b, o, EXIF)?,
            tables[i].pointer(b, o, 0xa005)?,
        ] {
            if p != 0 {
                tables.push(table(b, o, p)?);
            }
        }
        if tables[i].find(GPS).is_some() {
            let p = tables[i].pointer(b, o, GPS)?;
            if p != 0 {
                let dir = table(b, o, p)?;
                if dir.next != 0 {
                    return Err(UNSAFE.into());
                }
                gps.push(dir);
            }
        }
        i += 1;
    }
    if !tables.iter().any(|d| d.find(GPS).is_some()) {
        return Ok(false);
    }
    let n = tables.len();
    tables.append(&mut gps);
    check_ranges(&tables)?;
    for t in &tables[n..] {
        for f in &t.fields {
            b[f.value.clone()].fill(0);
        }
        b[t.at..t.end()].fill(0);
    }
    for t in &tables[..n] {
        if t.find(GPS).is_some() {
            t.remove(b, o, |tag| tag == GPS);
        }
    }
    Ok(true)
}

// Rebuild a minimal TIFF tree from permitted technical values. No thumbnail,
// orphaned strings, opaque maker notes or pointers into the old buffer survive.
type Entry = (u16, u16, Vec<u8>);
fn pack(o: Endian, main: Vec<Entry>, sub: Vec<Entry>) -> Vec<u8> {
    pack_directories(o, main, sub, vec![])
}

fn pack_directories(o: Endian, mut main: Vec<Entry>, sub: Vec<Entry>, gps: Vec<Entry>) -> Vec<u8> {
    if main.is_empty() && sub.is_empty() && gps.is_empty() {
        return vec![];
    }
    let mut b = if o.0 {
        b"II*\0".to_vec()
    } else {
        b"MM\0*".to_vec()
    };
    b.extend(o.l(8));
    let mut end =
        8 + 6 + 12 * (main.len() + usize::from(!sub.is_empty()) + usize::from(!gps.is_empty()));
    for (tag, dir) in [(EXIF, &sub), (GPS, &gps)] {
        if !dir.is_empty() {
            main.push((tag, 4, o.l(end).to_vec()));
            end += 6 + 12 * dir.len();
        }
    }
    let mut payload = Vec::new();
    for mut list in [main, sub, gps] {
        if list.is_empty() {
            continue;
        }
        list.sort_unstable_by_key(|e| e.0);
        b.extend(o.s(list.len() as u16));
        for (tag, kind, mut value) in list {
            b.extend(o.s(tag));
            b.extend(o.s(kind));
            let width = match kind {
                3 | 8 => 2,
                4 | 9 | 11 => 4,
                5 | 10 | 12 => 8,
                _ => 1,
            };
            b.extend(o.l(value.len() / width));
            if value.len() <= 4 {
                value.resize(4, 0);
                b.extend(value);
            } else {
                b.extend(o.l(end + payload.len()));
                payload.extend(value);
                if payload.len() % 2 != 0 {
                    payload.push(0)
                }
            }
        }
        b.extend(o.l(0));
    }
    b.extend(payload);
    b
}
// Once pixels change, the original IFD1, SubIFDs, MakerNote, strip data
// and unreferenced padding can all contain the old picture. Copy only known
// metadata values into a fresh TIFF. Never pass through the source buffer.
pub(crate) fn for_reencoding(bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let b = bytes.strip_prefix(b"Exif\0\0").unwrap_or(bytes);
    let (o, root) = header(b)?;
    let mut dirs = vec![root];
    for tag in [EXIF, GPS] {
        let at = dirs[0].pointer(b, o, tag)?;
        if at != 0 {
            dirs.push(table(b, o, at)?);
        }
    }
    check_ranges(&dirs)?;
    let values = |dir: &Table, keep: fn(u16) -> bool| {
        dir.fields
            .iter()
            .filter_map(|f| {
                let kind = o.short(&b[f.at + 2..]);
                (keep(f.tag) && kind != 13).then(|| (f.tag, kind, b[f.value.clone()].to_vec()))
            })
            .collect::<Vec<Entry>>()
    };
    // Orientation is baked into the pixels. The new container supplies size.
    let main = values(&dirs[0], |tag| {
        matches!(tag,
            0x10d..=0x110 | 0x11a..=0x11b | 0x128 | 0x131..=0x132 | 0x13b..=0x13c
            | 0x4746 | 0x4749 | 0x8298 | 0x9003..=0x9004 | 0x9c9b..=0x9c9f
        )
    });
    let child = |tag, keep| -> Result<Vec<Entry>, String> {
        let at = dirs[0].pointer(b, o, tag)?;
        Ok(dirs
            .iter()
            .find(|dir| dir.at == at)
            .map_or_else(Vec::new, |dir| values(dir, keep)))
    };
    let exif = child(EXIF, |tag| {
        matches!(tag,
            0x829a | 0x829d | 0x8822 | 0x8824 | 0x8827..=0x8828 | 0x8830..=0x8835
            | 0x9000 | 0x9003..=0x9004 | 0x9010..=0x9012 | 0x9201..=0x920a | 0x9214
            | 0x9286 | 0x9290..=0x9292 | 0x9400..=0x9405 | 0xa000..=0xa001 | 0xa004
            | 0xa20b..=0xa210 | 0xa214..=0xa215 | 0xa217 | 0xa300..=0xa301
            | 0xa401..=0xa40a | 0xa40c | 0xa420 | 0xa430..=0xa435 | 0xa460..=0xa462
        )
    })?;
    let gps = child(GPS, |tag| tag <= 0x1f)?;
    let packed = pack_directories(o, main, exif, gps);
    Ok((!packed.is_empty()).then_some(packed))
}

fn technical(b: &[u8], o: Endian, t: &Table, main: bool) -> Vec<Entry> {
    t.fields
        .iter()
        .filter_map(|f| {
            let tag = f.tag;
            let k = o.short(&b[f.at + 2..]);
            let v = &b[f.value.clone()];
            let ok = match (main, tag) {
                (true, UP) => k == 3 && v.len() == 2 && (1..=8).contains(&o.short(v)),
                (true, 0x10f | 0x110) | (false, 0xa433 | 0xa434) => {
                    k == 2
                        && v.len() <= 256
                        && v.strip_suffix(&[0]).is_some_and(|text| !text.contains(&0))
                }
                (true, 0x132) | (false, 0x9003 | 0x9004) => k == 2 && v.len() == 20,
                (false, 0x9010..=0x9012 | 0x9290..=0x9292) => k == 2 && v.len() <= 12,
                (true, 0x100 | 0x101 | 0x11a | 0x11b | 0x128 | 0x213)
                | (
                    false,
                    0x829a
                    | 0x829d
                    | 0x8822
                    | 0x8827
                    | 0x8830..=0x8835
                    | 0x9201..=0x920a
                    | 0xa001..=0xa003
                    | 0xa20e
                    | 0xa20f
                    | 0xa210
                    | 0xa401..=0xa40a
                    | 0xa432,
                ) => matches!(k, 3 | 4 | 5 | 10) && v.len() <= 32,
                (false, 0x9000 | 0xa000) => k == 7 && v.len() == 4,
                _ => false,
            };
            ok.then(|| (tag, k, v.to_vec()))
        })
        .collect()
}

fn date_bytes(s: &str) -> Vec<u8> {
    let mut value = s.replacen('-', ":", 2).into_bytes();
    value.push(0);
    value
}
fn insert(
    b: &mut Vec<u8>,
    o: Endian,
    dir: &Table,
    tag: u16,
    kind: u16,
    count: usize,
    value: usize,
) -> usize {
    // Grow only the directory. Keep payload offsets, including unknown tags.
    if !b.len().is_multiple_of(2) {
        b.push(0);
    }
    let p = b.len();
    b.extend(o.s((dir.fields.len() + 1) as u16));
    let mut entries = dir
        .fields
        .iter()
        .map(|f| (f.tag, b[f.at..f.at + 12].to_vec()))
        .collect::<Vec<_>>();
    let mut new = o.s(tag).to_vec();
    new.extend(o.s(kind));
    new.extend(o.l(count));
    new.extend(o.l(value));
    entries.push((tag, new));
    entries.sort_by_key(|e| e.0);
    for (_, entry) in entries {
        b.extend(entry);
    }
    b.extend(o.l(dir.next));
    p
}
fn set_date(b: &mut Vec<u8>, o: Endian, root: Table, s: &str) -> Result<(), String> {
    let sub_at = root.pointer(b, o, EXIF)?;
    let mut dirs = vec![root];
    if sub_at != 0 {
        dirs.push(table(b, o, sub_at)?);
    }
    check_ranges(&dirs)?;
    let root = &dirs[0];
    let sub = dirs.get(1);
    for dir in &dirs {
        if let Some(f) = dir.find(TAKEN) {
            if o.short(&b[f.at + 2..]) != 2 || f.value.len() != 20 {
                return Err(UNSAFE.into());
            }
            if !s.is_empty() {
                b[f.value.clone()].copy_from_slice(&date_bytes(s));
            }
        }
    }
    if s.is_empty() {
        for dir in &dirs {
            dir.remove(b, o, |tag| matches!(tag, TAKEN | 0x9011 | 0x9291));
        }
    } else if sub.is_none_or(|d| d.find(TAKEN).is_none()) {
        if sub.is_some_and(|d| d.fields.len() >= 4096)
            || (root.find(EXIF).is_none() && root.fields.len() >= 4096)
        {
            return Err(UNSAFE.into());
        }
        if !b.len().is_multiple_of(2) {
            b.push(0);
        }
        let offset = b.len();
        b.extend(date_bytes(s));
        let empty = Table {
            at: 0,
            fields: vec![],
            next: 0,
        };
        let p = insert(b, o, sub.unwrap_or(&empty), TAKEN, 2, 20, offset);
        if let Some(entry) = root.find(EXIF) {
            b[entry.at + 8..entry.at + 12].copy_from_slice(&o.l(p));
        } else {
            let pos = insert(b, o, root, EXIF, 4, 1, p);
            b[4..8].copy_from_slice(&o.l(pos));
        }
    }
    Ok(())
}

pub(super) fn new_date(date: &str) -> Vec<u8> {
    pack(Endian(true), vec![], vec![(TAKEN, 2, date_bytes(date))])
}
pub(super) fn apply(
    bytes: &[u8],
    change: &Change,
    summary: &mut Summary,
) -> Result<Vec<u8>, String> {
    let prefix = bytes.starts_with(b"Exif\0\0");
    let data = bytes.strip_prefix(b"Exif\0\0").unwrap_or(bytes);
    if matches!(change, Change::Edit(_)) && change.date().is_none() {
        return Ok(bytes.to_vec());
    }
    let mut out = if matches!(
        change,
        Change::All {
            orientation: false,
            ..
        }
    ) {
        vec![]
    } else {
        let (o, root) = header(data)?;
        match change {
            Change::All { .. } => {
                let mut main = technical(data, o, &root, true);
                main.retain(|e| e.0 == UP);
                pack(o, main, vec![])
            }
            Change::Personal => {
                let main = technical(data, o, &root, true);
                let p = root.pointer(data, o, EXIF)?;
                let sub = if p == 0 {
                    Vec::new()
                } else {
                    technical(data, o, &table(data, o, p)?, false)
                };
                pack(o, main, sub)
            }
            Change::Location => {
                let mut b = data.to_vec();
                if wipe_gps(&mut b, o, root)? {
                    summary.mark("Location");
                }
                b
            }
            Change::Shift(seconds) => {
                let mut dirs = vec![root];
                let sub = dirs[0].pointer(data, o, EXIF)?;
                if sub != 0 {
                    dirs.push(table(data, o, sub)?);
                }
                check_ranges(&dirs)?;
                let mut b = data.to_vec();
                for field in dirs.iter().filter_map(|dir| dir.find(TAKEN)) {
                    if o.short(&data[field.at + 2..]) != 2 || field.value.len() != 20 {
                        return Err(super::INVALID_SHIFT.into());
                    }
                    let text = data[field.value.clone()]
                        .strip_suffix(&[0])
                        .and_then(|s| std::str::from_utf8(s).ok())
                        .ok_or(super::INVALID_SHIFT)?;
                    let shifted = super::shifted(text, "%Y:%m:%d %H:%M:%S", *seconds)?;
                    // Keep the existing offset, subsecond precision and all pointers.
                    b[field.value.clone()][..19].copy_from_slice(shifted.as_bytes());
                    summary.mark("Date taken");
                }
                b
            }
            Change::Sync(values) => return sync::update(Some(bytes), values),
            Change::Edit(_) => {
                let mut b = data.to_vec();
                set_date(&mut b, o, root, change.date().unwrap())?;
                if b != data {
                    summary.mark("Date taken");
                }
                b
            }
        }
    };
    if out != data && change.strip() {
        summary.mark("EXIF");
        if let Ok((order, main)) = header(data) {
            if main.next != 0 {
                summary.mark("Thumbnail");
            }
            for (tag, label) in [
                (GPS, "Location"),
                (0x13b, "EXIF artist"),
                (0x8298, "EXIF copyright"),
                (0x10e, "Description"),
            ] {
                if main.find(tag).is_some() {
                    summary.mark(label);
                }
            }
            if let Ok(offset) = main.pointer(data, order, EXIF)
                && let Ok(sub) = table(data, order, offset)
            {
                if sub.find(0x9286).is_some() {
                    summary.mark("Comments");
                }
                if sub.find(TAKEN).is_some() && matches!(change, Change::All { .. }) {
                    summary.mark("Date taken");
                }
            }
        }
    }
    if !out.is_empty() && prefix {
        out.splice(..0, b"Exif\0\0".iter().copied());
    }
    Ok(out)
}

#[cfg(test)]
pub(super) fn sample(little: bool) -> Vec<u8> {
    let o = Endian(little);
    let mut data = pack(
        o,
        vec![
            (UP, 3, o.s(6).to_vec()),
            (GPS, 4, o.l(0).to_vec()),
            (0x13b, 2, b"private artist\0".to_vec()),
            (0x110, 2, b"Test camera\0".to_vec()),
        ],
        vec![
            (TAKEN, 2, date_bytes("2024-02-29 01:02:03")),
            (0xa431, 2, b"private serial\0".to_vec()),
            (0x9286, 7, b"private comment\0".to_vec()),
            (0x927c, 7, b"private MakerNote\0".to_vec()),
        ],
    );
    let pointer = header(&data).unwrap().1.find(GPS).unwrap().at + 8;
    let start = data.len();
    data[pointer..pointer + 4].copy_from_slice(&o.l(start));
    data.extend(o.s(1));
    data.extend(o.s(2));
    data.extend(o.s(5));
    data.extend(o.l(3));
    data.extend(o.l(start + 18));
    data.extend([0; 4]);
    data.extend(b"gps-coordinate-test-data");
    data
}

#[test]
fn reencoding_keeps_camera_data_but_omits_opaque_and_unreferenced_payloads() {
    for little in [false, true] {
        let mut bytes = sample(little);
        bytes.extend(b"orphaned-preview-data");
        let packed = for_reencoding(&bytes).unwrap().unwrap();
        let (o, dir) = header(&packed).unwrap();
        assert_eq!(dir.next, 0);
        assert!(dir.find(UP).is_none());
        assert_eq!(
            &packed[dir.find(0x110).unwrap().value.clone()],
            b"Test camera\0"
        );
        let exif = table(&packed, o, dir.pointer(&packed, o, EXIF).unwrap()).unwrap();
        assert!(exif.find(0x927c).is_none());
        assert!(exif.find(TAKEN).is_some());
        let text = String::from_utf8_lossy(&packed);
        assert!(!text.contains("private MakerNote") && !text.contains("orphaned-preview-data"));
        let (o, dir) = header(&bytes).unwrap();
        let at = dir.find(EXIF).unwrap().at + 8;
        bytes[at..at + 4].copy_from_slice(&o.l(dir.at));
        assert!(for_reencoding(&bytes).is_err());
    }
}

#[test]
fn location_rejects_aliases_and_directory_loops() {
    let mut data = sample(true);
    let (o, main) = header(&data).unwrap();
    let field = main.find(GPS).unwrap();
    let pointer = field.at + 8;
    let gps = main.pointer(&data, o, GPS).unwrap();
    data[gps + 10..gps + 14].copy_from_slice(&o.l(main.at));
    assert!(apply(&data, &Change::Location, &mut Summary::default()).is_err());
    data[pointer..pointer + 4].copy_from_slice(&o.l(123456));
    assert!(apply(&data, &Change::Location, &mut Summary::default()).is_err());
    data[main.end() - 4..main.end()].copy_from_slice(&o.l(main.at));
    data[pointer..pointer + 4].fill(0);
    assert!(apply(&data, &Change::Location, &mut Summary::default()).is_err());
}

#[test]
fn shift_preserves_offset_subseconds_and_camera_modification_time() {
    for little in [false, true] {
        let bytes = pack(
            Endian(little),
            vec![(0x132, 2, date_bytes("2020-06-01 23:30:00"))],
            vec![
                (TAKEN, 2, date_bytes("2020-06-01 23:30:00")),
                (0x9011, 2, b"+05:45\0".to_vec()),
                (0x9291, 2, b"34567\0".to_vec()),
            ],
        );
        let next = apply(&bytes, &Change::Shift(3600), &mut Summary::default()).unwrap();
        let (o, root) = header(&next).unwrap();
        let sub = table(&next, o, root.pointer(&next, o, EXIF).unwrap()).unwrap();
        assert_eq!(
            &next[sub.find(TAKEN).unwrap().value.clone()],
            b"2020:06:02 00:30:00\0"
        );
        assert_eq!(
            &next[root.find(0x132).unwrap().value.clone()],
            b"2020:06:01 23:30:00\0"
        );
        assert_eq!(
            apply(&next, &Change::Shift(-3600), &mut Summary::default()).unwrap(),
            bytes
        );
        assert_eq!(
            apply(
                &new_date("2020-02-30 12:00:00"),
                &Change::Shift(1),
                &mut Summary::default()
            )
            .unwrap_err(),
            super::INVALID_SHIFT
        );
    }
}

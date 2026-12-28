//! The metadata editor can change a small, typed set of TIFF fields. Other
//! entries, including maker notes and thumbnail offsets, remain opaque.
use super::{EXIF, Endian, GPS, TAKEN, Table, UNSAFE, UP, check_ranges, date_bytes, header, table};
use crate::metadata::fields::{
    INVALID,
    Key::{self, *},
    Values,
};
use std::{collections::BTreeMap, ops::Range};

const PREFIX: &[u8] = b"Exif\0\0";
const TITLE: u16 = 0x9c9b;
const COMMENT: u16 = 0x9c9c;
const AUTHOR: u16 = 0x9c9d;
const KEYWORDS: u16 = 0x9c9e;
const USER_COMMENT: u16 = 0x9286;
const RATING: u16 = 0x4746;
const PERCENT: u16 = 0x4749;
const PERCENTAGES: [u16; 6] = [0, 1, 25, 50, 75, 99];
const MAIN_TEXT: &[(Key, u16)] = &[
    (Make, 0x10f),
    (Model, 0x110),
    (Artist, 0x13b),
    (Copyright, 0x8298),
    (Description, 0x10e),
    (Software, 0x131),
];

pub(in crate::metadata) fn applies(edits: &Values) -> bool {
    edits.keys().copied().any(Key::in_exif)
}

fn child(bytes: &[u8], order: Endian, root: &Table, tag: u16) -> Result<Table, String> {
    match root.pointer(bytes, order, tag)? {
        0 => Ok(Table {
            at: 0,
            fields: vec![],
            next: 0,
        }),
        at => table(bytes, order, at),
    }
}

struct Reader<'a> {
    dir: &'a Table,
    bytes: &'a [u8],
    order: Endian,
}
impl<'a> Reader<'a> {
    fn get(&self, tag: u16, kind: u16) -> Option<&'a [u8]> {
        let field = self.dir.find(tag)?;
        (self.order.short(&self.bytes[field.at + 2..]) == kind)
            .then(|| &self.bytes[field.value.clone()])
    }
    fn text(&self, tag: u16) -> Option<String> {
        let v = self.get(tag, 2)?;
        let v = v.split(|n| *n == 0).next()?;
        (v.len() <= 8192).then(|| std::str::from_utf8(v).ok().map(str::to_owned))?
    }
    fn date(&self, tag: u16) -> Option<String> {
        let s = self.text(tag)?;
        chrono::NaiveDateTime::parse_from_str(&s, "%Y:%m:%d %H:%M:%S").ok()?;
        Some(s.replacen(':', "-", 2))
    }
    fn xp(&self, tag: u16) -> Option<String> {
        utf16(self.get(tag, 1)?, Endian(true))
    }
    fn short(&self, tag: u16) -> Option<u16> {
        let bytes = self.get(tag, 3)?;
        (bytes.len() == 2).then(|| self.order.short(bytes))
    }
    fn ratio(&self, v: &[u8]) -> Option<(u32, u32)> {
        if v.len() != 8 {
            return None;
        }
        let (n, d) = (self.order.long(v), self.order.long(&v[4..]));
        (d != 0).then_some((n, d))
    }
    fn number(&self, tag: u16) -> Option<f64> {
        let (n, d) = self.ratio(self.get(tag, 5)?)?;
        Some(f64::from(n) / f64::from(d))
    }
    fn coordinate(&self, tag: u16, pos: &str, neg: &str, max: f64) -> Option<String> {
        let sign = match self.text(tag - 1)?.as_str() {
            s if s == pos => 1.,
            s if s == neg => -1.,
            _ => return None,
        };
        let v = self.get(tag, 5)?;
        if v.len() != 24 {
            return None;
        }
        let mut degrees = 0.;
        for (i, part) in v.as_chunks::<8>().0.iter().enumerate() {
            let (n, d) = self.ratio(part)?;
            let component = f64::from(n) / f64::from(d);
            if i > 0 && component >= 60. {
                return None;
            }
            degrees += component / [1., 60., 3600.][i];
        }
        (degrees <= max).then(|| decimal(sign * degrees, 8))
    }
    fn comment(&self) -> Option<String> {
        let v = self.get(USER_COMMENT, 7)?;
        if let Some(s) = v.strip_prefix(b"UNICODE\0") {
            let (s, o) = if let Some(t) = s.strip_prefix(&[0xff, 0xfe]) {
                (t, Endian(true))
            } else if let Some(t) = s.strip_prefix(&[0xfe, 0xff]) {
                (t, Endian(false))
            } else {
                (s, self.order)
            };
            return utf16(s, o);
        }
        let s = v
            .strip_prefix(b"ASCII\0\0\0")
            .or_else(|| v.strip_prefix(&[0; 8]))
            .unwrap_or(v);
        (s.len() <= 8192).then(|| {
            std::str::from_utf8(s)
                .ok()
                .map(|s| s.trim_end_matches('\0').to_owned())
        })?
    }
}

fn utf16(input: &[u8], order: Endian) -> Option<String> {
    if !input.len().is_multiple_of(2) || input.len() > 2 * 8193 {
        return None;
    }
    let units = input
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| order.short(b))
        .take_while(|&c| c != 0)
        .collect::<Vec<_>>();
    String::from_utf16(&units).ok()
}

fn decimal(v: f64, digits: usize) -> String {
    format!("{v:.digits$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

fn reduced(mut n: u32, mut d: u32) -> (u32, u32) {
    let original = (n, d);
    while d != 0 {
        (n, d) = (d, n % d);
    }
    (original.0 / n, original.1 / n)
}

pub(in crate::metadata) fn read(bytes: &[u8]) -> Result<Values, String> {
    let bytes = bytes.strip_prefix(PREFIX).unwrap_or(bytes);
    let (order, root) = header(bytes)?;
    let sub = child(bytes, order, &root, EXIF)?;
    let gps = child(bytes, order, &root, GPS)?;
    let view = |dir| Reader { dir, bytes, order };
    let (main, exif, geo) = (view(&root), view(&sub), view(&gps));
    let mut result = Values::new();
    let mut add = |key, value: Option<String>| {
        if let Some(s) = value.filter(|s| !s.trim().is_empty() && !s.contains('\0')) {
            result.insert(key, s);
        }
    };
    for &(key, tag) in MAIN_TEXT {
        add(key, main.text(tag));
    }
    add(Title, main.xp(TITLE));
    add(Author, main.xp(AUTHOR));
    add(
        Keywords,
        main.xp(KEYWORDS).map(|s| {
            s.split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        }),
    );
    add(Comment, exif.comment().or_else(|| main.xp(COMMENT)));
    add(Lens, exif.text(0xa434));
    add(Modified, main.date(0x132));
    add(Taken, exif.date(TAKEN).or_else(|| main.date(TAKEN)));
    add(Digitized, exif.date(0x9004).or_else(|| main.date(0x9004)));
    add(
        Orientation,
        main.short(UP)
            .filter(|n| (1..=8).contains(n))
            .map(|n| n.to_string()),
    );
    add(
        Iso,
        exif.short(0x8827).filter(|n| *n > 0).map(|n| n.to_string()),
    );
    add(
        Balance,
        exif.short(0xa403)
            .filter(|n| *n <= 1)
            .map(|n| n.to_string()),
    );
    add(
        Flash,
        exif.short(0x9209)
            .filter(|n| *n <= 127)
            .map(|n| (n & 1).to_string()),
    );
    add(
        Rating,
        main.short(RATING)
            .filter(|n| *n <= 5)
            .map(|n| n.to_string())
            .or_else(|| {
                let percent = main.short(PERCENT)?;
                PERCENTAGES
                    .iter()
                    .position(|n| *n == percent)
                    .map(|n| n.to_string())
            }),
    );
    for (key, tag) in [(Focal, 0x920a), (Aperture, 0x829d)] {
        add(
            key,
            exif.number(tag).filter(|n| *n > 0.).map(|n| decimal(n, 6)),
        );
    }
    if let Some((n, d)) = exif.get(0x829a, 5).and_then(|v| exif.ratio(v))
        && n != 0
    {
        let (n, d) = reduced(n, d);
        add(
            Exposure,
            Some(if n < d {
                format!("{n}/{d}")
            } else {
                decimal(f64::from(n) / f64::from(d), 6)
            }),
        );
    }
    if let (Some(x), Some(y), Some(unit @ (2 | 3))) =
        (main.number(0x11a), main.number(0x11b), main.short(0x128))
        && x == y
        && x > 0.
    {
        add(
            Resolution,
            Some(decimal(if unit == 3 { x * 2.54 } else { x }, 6)),
        );
    }
    add(Latitude, geo.coordinate(2, "N", "S", 90.));
    add(Longitude, geo.coordinate(4, "E", "W", 180.));
    if let (Some(value), Some([flag @ (0 | 1)])) = (geo.number(6), geo.get(5, 1)) {
        add(
            Altitude,
            Some(decimal(if *flag == 1 { -value } else { value }, 6)),
        );
    }
    Ok(result)
}

// Only the entries supplied here are replaced. An empty payload deletes a tag.
#[derive(Default)]
struct Edits(BTreeMap<u16, (u16, Vec<u8>)>);
impl Edits {
    fn set(&mut self, tag: u16, kind: u16, data: Vec<u8>) {
        self.0.insert(tag, (kind, data));
    }
    fn erase(&mut self, tag: u16) {
        self.set(tag, 1, Vec::new());
    }
    fn ascii(&mut self, tag: u16, s: &str) {
        let mut v = s.as_bytes().to_vec();
        if !v.is_empty() {
            v.push(0)
        }
        self.set(tag, 2, v);
    }
    fn xp(&mut self, tag: u16, s: &str) {
        let mut bytes = Vec::new();
        if !s.is_empty() {
            bytes.extend(s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        self.set(tag, 1, bytes);
    }
    fn coordinate(&mut self, o: Endian, tag: u16, s: &str, signs: [&str; 2]) -> Result<(), String> {
        if s.is_empty() {
            self.erase(tag - 1);
            self.erase(tag);
        } else {
            let n = number(s)?;
            self.ascii(tag - 1, signs[usize::from(n < 0.)]);
            // Round once before splitting so seconds and minutes cannot reach 60.
            let ticks = (n.abs() * 36_000_000_000.).round() as usize;
            let mut dms = vec![];
            for (v, d) in [
                (ticks / 36_000_000_000, 1),
                (ticks / 600_000_000 % 60, 1),
                (ticks % 600_000_000, 10_000_000),
            ] {
                dms.extend(o.l(v));
                dms.extend(o.l(d));
            }
            self.set(tag, 5, dms);
        }
        Ok(())
    }
}

fn number(s: &str) -> Result<f64, String> {
    s.parse::<f64>().map_err(|_| INVALID.to_owned())
}

fn ratio(o: Endian, s: &str) -> Result<Vec<u8>, String> {
    if s.is_empty() {
        return Ok(Vec::new());
    }
    let (n, d) = if let Some((a, b)) = s.split_once('/') {
        (
            a.parse::<u32>().map_err(|_| INVALID)?,
            b.parse::<u32>().map_err(|_| INVALID)?,
        )
    } else {
        let value = number(s)?.abs();
        let mut den = 1_000_000_u32;
        while value * f64::from(den) > f64::from(u32::MAX) {
            den /= 10;
        }
        ((value * f64::from(den)).round() as u32, den)
    };
    if d == 0 {
        return Err(INVALID.into());
    }
    let (n, d) = reduced(n, d);
    Ok([o.l(n as usize), o.l(d as usize)].concat())
}

fn encode(o: Endian, root: &Table, sub: &Reader<'_>, edits: &Values) -> Result<[Edits; 3], String> {
    let [mut main, mut exif, mut gps] = [Edits::default(), Edits::default(), Edits::default()];
    for (&key, s) in edits {
        key.valid(s)?;
        let clear = s.is_empty();
        let short = || s.parse::<u16>().map_err(|_| INVALID);
        let scalar = || -> Result<Vec<u8>, String> {
            Ok(if clear {
                vec![]
            } else {
                o.s(short()?).to_vec()
            })
        };
        if let Some((_, tag)) = MAIN_TEXT.iter().find(|(k, _)| *k == key) {
            main.ascii(*tag, s);
            continue;
        }
        match key {
            Title => main.xp(TITLE, s),
            Author => main.xp(AUTHOR, s),
            Keywords => main.xp(
                KEYWORDS,
                &s.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            Comment => {
                main.xp(COMMENT, s);
                let mut value = vec![];
                if !clear {
                    if s.is_ascii() {
                        value.extend(b"ASCII\0\0\0");
                        value.extend(s.as_bytes());
                    } else {
                        value.extend(b"UNICODE\0");
                        value.extend(o.s(0xfeff));
                        value.extend(s.encode_utf16().flat_map(|n| o.s(n)));
                    }
                }
                exif.set(USER_COMMENT, 7, value);
            }
            Lens => exif.ascii(0xa434, s),
            Taken | Modified | Digitized => {
                let (tag, i) = match key {
                    Taken => (TAKEN, 1),
                    Digitized => (0x9004, 2),
                    _ => (0x132, 0),
                };
                let bytes = if clear { vec![] } else { date_bytes(s) };
                if tag == 0x132 || root.find(tag).is_some() {
                    main.set(tag, 2, bytes.clone());
                }
                if tag != 0x132 || sub.dir.find(tag).is_some() {
                    exif.set(tag, 2, bytes);
                }
                if clear {
                    exif.erase(0x9010 + i);
                    exif.erase(0x9290 + i);
                }
            }
            Orientation => main.set(UP, 3, scalar()?),
            Rating => {
                main.set(RATING, 3, scalar()?);
                main.set(
                    PERCENT,
                    3,
                    if clear {
                        vec![]
                    } else {
                        o.s(PERCENTAGES[usize::from(short()?)]).to_vec()
                    },
                );
            }
            Iso => exif.set(0x8827, 3, scalar()?),
            Balance => exif.set(0xa403, 3, scalar()?),
            Flash => {
                let flags = sub.short(0x9209).unwrap_or(0) & !1;
                exif.set(
                    0x9209,
                    3,
                    if clear {
                        vec![]
                    } else {
                        o.s(flags | short()?).to_vec()
                    },
                );
            }
            Resolution => {
                for tag in [0x11a, 0x11b] {
                    main.set(tag, 5, ratio(o, s)?);
                }
                main.set(0x128, 3, if clear { vec![] } else { o.s(2).to_vec() });
            }
            Focal => exif.set(0x920a, 5, ratio(o, s)?),
            Aperture | Exposure => {
                let (tag, apex) = if key == Aperture {
                    (0x829d, 0x9202)
                } else {
                    (0x829a, 0x9201)
                };
                exif.set(tag, 5, ratio(o, s)?);
                // A stale, secondary APEX value would contradict the new setting.
                exif.erase(apex);
            }
            Latitude => gps.coordinate(o, 2, s, ["N", "S"])?,
            Longitude => gps.coordinate(o, 4, s, ["E", "W"])?,
            Altitude => {
                gps.set(
                    5,
                    1,
                    if clear {
                        vec![]
                    } else {
                        vec![u8::from(number(s)? < 0.)]
                    },
                );
                gps.set(6, 5, ratio(o, s)?);
            }
            _ => {}
        }
    }
    Ok([main, exif, gps])
}

// Check the complete reachable directory tree before reusing any of its
// storage. A thumbnail or another directory must not alias a value we clear.
fn validate(bytes: &[u8], o: Endian, root: Table) -> Result<Table, String> {
    let mut dirs = vec![root];
    let mut thumbnails = Vec::new();
    let mut i = 0;
    while i < dirs.len() {
        if dirs.len() > 16 {
            return Err(UNSAFE.into());
        }
        let dir = &dirs[i];
        // Private subimages, strips, tiles and nested metadata are not
        // layouts this editor can safely relocate or synchronize.
        if [0x111, 0x117, 0x144, 0x145, 0x14a, 0x2bc, 0x83bb, 0x8649]
            .iter()
            .any(|tag| dir.find(*tag).is_some())
        {
            return Err(UNSAFE.into());
        }
        if dir.find(0x201).is_some() || dir.find(0x202).is_some() {
            let start = dir.pointer(bytes, o, 0x201)?;
            let length = dir.pointer(bytes, o, 0x202)?;
            if start < 8 || length == 0 || start + length > bytes.len() {
                return Err(UNSAFE.into());
            }
            thumbnails.push(start..start + length);
        }
        for ptr in [
            dir.next,
            dir.pointer(bytes, o, EXIF)?,
            dir.pointer(bytes, o, GPS)?,
            dir.pointer(bytes, o, 0xa005)?,
        ] {
            if ptr != 0 {
                if dirs.iter().any(|d| d.at == ptr) {
                    return Err(UNSAFE.into());
                }
                dirs.push(table(bytes, o, ptr)?);
            }
        }
        i += 1;
    }
    check_ranges(&dirs)?;
    for thumb in thumbnails {
        let overlaps = |r: Range<usize>| r.start < thumb.end && thumb.start < r.end;
        if dirs
            .iter()
            .any(|d| overlaps(d.at..d.end()) || d.fields.iter().any(|f| overlaps(f.value.clone())))
        {
            return Err(UNSAFE.into());
        }
    }
    Ok(dirs.swap_remove(0))
}

// Reuse only spans we own and have scrubbed. No shifting of unrelated
// payloads, including any opaque data with internal offsets.
struct Storage {
    data: Vec<u8>,
    free: Vec<Range<usize>>,
    order: Endian,
}
impl Storage {
    fn release(&mut self, range: Range<usize>) {
        if range.end == self.data.len() {
            self.data.truncate(range.start);
            return;
        }
        self.data[range.clone()].fill(0);
        self.free.push(range);
    }
    fn place(&mut self, value: &[u8]) -> usize {
        for slot in &mut self.free {
            let pos = slot.start.next_multiple_of(2);
            if pos + value.len() <= slot.end {
                self.data[pos..pos + value.len()].copy_from_slice(value);
                slot.start = pos + value.len();
                return pos;
            }
        }
        if !self.data.len().is_multiple_of(2) {
            self.data.push(0)
        }
        let offset = self.data.len();
        self.data.extend(value);
        offset
    }
    fn directory(&mut self, dir: &Table, mut edits: Edits, gps: bool) -> Result<usize, String> {
        let o = self.order;
        if gps && !edits.0.is_empty() {
            let any = dir
                .fields
                .iter()
                .any(|f| f.tag != 0 && !edits.0.contains_key(&f.tag))
                || edits.0.values().any(|(_, v)| !v.is_empty());
            if !any {
                edits.erase(0);
            } else if dir.find(0).is_none() && edits.0.values().any(|(_, v)| !v.is_empty()) {
                edits.set(0, 1, vec![2, 3, 0, 0]);
            }
        }
        edits.0.retain(|&tag, (kind, value)| match dir.find(tag) {
            Some(old) => {
                value.is_empty()
                    || *kind != o.short(&self.data[old.at + 2..])
                    || value.as_slice() != &self.data[old.value.clone()]
            }
            None => !value.is_empty(),
        });
        if edits.0.is_empty() {
            return Ok(dir.at);
        }
        let mut entries = BTreeMap::new();
        for f in &dir.fields {
            if edits.0.contains_key(&f.tag) {
                if f.value.len() > 4 {
                    self.release(f.value.clone());
                }
            } else {
                entries.insert(f.tag, self.data[f.at..f.at + 12].to_vec());
            }
        }
        for (tag, (kind, data)) in edits.0 {
            if data.is_empty() {
                continue;
            }
            let mut entry = o.s(tag).to_vec();
            entry.extend(o.s(kind));
            let width = match kind {
                3 => 2,
                4 => 4,
                5 => 8,
                _ => 1,
            };
            entry.extend(o.l(data.len() / width));
            if data.len() <= 4 {
                entry.extend(data);
                entry.resize(12, 0);
            } else {
                entry.extend(o.l(self.place(&data)));
            }
            entries.insert(tag, entry);
        }
        if entries.len() > 4096 {
            return Err(UNSAFE.into());
        }
        if dir.at != 0 {
            self.release(dir.at..dir.end());
        }
        if entries.is_empty() && dir.next == 0 {
            return Ok(0);
        }
        let mut bytes = o.s(entries.len() as u16).to_vec();
        for entry in entries.into_values() {
            bytes.extend(entry)
        }
        bytes.extend(o.l(dir.next));
        Ok(self.place(&bytes))
    }
}

pub(in crate::metadata) fn update(
    original: Option<&[u8]>,
    edits: &Values,
) -> Result<Vec<u8>, String> {
    if !applies(edits) || (original.is_none() && edits.values().all(String::is_empty)) {
        return Ok(original.unwrap_or_default().to_vec());
    }
    let raw = original.unwrap_or(b"II*\0\x08\0\0\0\0\0\0\0\0\0");
    let bytes = raw.strip_prefix(PREFIX).unwrap_or(raw);
    let (o, root) = header(bytes)?;
    let root = validate(bytes, o, root)?;
    let sub = child(bytes, o, &root, EXIF)?;
    let gps = child(bytes, o, &root, GPS)?;
    let reader = Reader {
        dir: &sub,
        bytes,
        order: o,
    };
    let [mut main, sub_edits, gps_edits] = encode(o, &root, &reader, edits)?;
    let mut storage = Storage {
        data: bytes.to_vec(),
        free: vec![],
        order: o,
    };
    for (tag, dir, changes) in [(EXIF, &sub, sub_edits), (GPS, &gps, gps_edits)] {
        let at = storage.directory(dir, changes, tag == GPS)?;
        if at != dir.at {
            if at == 0 {
                main.erase(tag);
            } else {
                main.set(tag, 4, o.l(at).to_vec());
            }
        }
    }
    let at = storage.directory(&root, main, false)?;
    if at == 0 || (original.is_none() && storage.data == bytes) {
        return Ok(vec![]);
    }
    storage.data[4..8].copy_from_slice(&o.l(at));
    if raw.starts_with(PREFIX) {
        storage.data.splice(..0, PREFIX.iter().copied());
    }
    Ok(storage.data)
}

#[cfg(test)]
mod tests {
    use super::super::{pack, sample};
    use super::*;
    fn fields(pairs: &[(Key, &str)]) -> Values {
        pairs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect()
    }
    #[test]
    fn every_editable_tiff_field_round_trips_and_clears_in_both_byte_orders() {
        let values = fields(&[
            (Title, "Morning, 1980"),
            (Author, "Jóse"),
            (Artist, "Studio Ω"),
            (Copyright, "© 1980"),
            (Comment, "你好 🌷\nLigne 2"),
            (Keywords, "night, flowers"),
            (Description, "On holiday"),
            (Make, "Orion"),
            (Model, "I"),
            (Lens, "Planet 35mm"),
            (Software, "Scan 1.0"),
            (Rating, "5"),
            (Orientation, "6"),
            (Iso, "1600"),
            (Balance, "1"),
            (Flash, "0"),
            (Resolution, "300.5"),
            (Aperture, "2.8"),
            (Focal, "35"),
            (Exposure, "1/125"),
            (Taken, "1980-05-31 07:15:15"),
            (Modified, "1999-10-30 04:00:09"),
            (Digitized, "1998-04-12 06:09:18"),
            (Latitude, "-23.76543211"),
            (Longitude, "-122.42987654"),
            (Altitude, "-4.15"),
        ]);
        let clear = values
            .keys()
            .map(|&key| (key, String::new()))
            .collect::<Values>();
        for little in [true, false] {
            let mut input = PREFIX.to_vec();
            input.extend(if little { b"II*\0" } else { b"MM\0*" });
            input.extend(Endian(little).l(8));
            input.extend([0; 6]);
            let encoded = update(Some(&input), &values).unwrap();
            assert!(encoded.starts_with(&input[..10]));
            assert_eq!(read(&encoded).unwrap(), values);
            let rebuilt = super::super::for_reencoding(&encoded).unwrap().unwrap();
            let mut expected = values.clone();
            expected.remove(&Orientation);
            assert_eq!(read(&rebuilt).unwrap(), expected);
            assert_eq!(update(Some(&encoded), &values).unwrap(), encoded);
            assert!(update(Some(&encoded), &clear).unwrap().is_empty());
        }
        let bytes = update(None, &values).unwrap();
        assert_eq!(read(&bytes).unwrap(), values);
        assert!(update(None, &clear).unwrap().is_empty());
        assert!(
            update(None, &fields(&[(City, "Paris"), (Country, "France")]))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn editing_keeps_maker_offsets_and_unknown_metadata_and_clears_old_values() {
        for little in [true, false] {
            let before = sample(little);
            let offset = |bytes: &[u8]| {
                let (o, main) = header(bytes).unwrap();
                child(bytes, o, &main, EXIF)
                    .unwrap()
                    .find(0x927c)
                    .unwrap()
                    .value
                    .clone()
            };
            let edits = fields(&[
                (Artist, "A"),
                (Comment, ""),
                (Author, "Photographer"),
                (Latitude, "60"),
                (Longitude, "32"),
                (Exposure, "2.5"),
            ]);
            let after = update(Some(&before), &edits).unwrap();
            let maker = offset(&before);
            assert_eq!(maker, offset(&after));
            assert_eq!(before[maker.clone()], after[maker]);
            for old in [
                "private artist",
                "private comment",
                "gps-coordinate-test-data",
            ] {
                assert!(!after.windows(old.len()).any(|w| w == old.as_bytes()));
            }
            let decoded = read(&after).unwrap();
            assert_eq!(decoded[&Taken], "2024-02-29 01:02:03");
            assert_eq!(decoded[&Artist], "A");
            assert_eq!(decoded[&Exposure], "2.5");
            assert_eq!(decoded[&Model], "Test camera");
            assert!(!decoded.contains_key(&Comment));
            let removed = update(
                Some(&after),
                &fields(&[(Author, ""), (Latitude, ""), (Longitude, "")]),
            )
            .unwrap();
            let (_, root) = header(&removed).unwrap();
            assert!(root.find(GPS).is_none());
            let decoded = read(&removed).unwrap();
            assert_eq!(decoded[&Artist], "A");
            assert!(!decoded.contains_key(&Author));
        }
    }

    #[test]
    fn rejects_invalid_fields_overlaps_loops_and_truncated_ifds() {
        for (key, value) in [
            (Exposure, "1/0"),
            (Latitude, "91"),
            (Longitude, "-181"),
            (Rating, "6"),
            (Orientation, "0"),
            (Comment, "a\0b"),
            (Digitized, "2024-02-30 20:00:00"),
        ] {
            assert!(update(None, &fields(&[(key, value)])).is_err());
        }
        let edits = fields(&[(Author, "Test")]);
        for little in [true, false] {
            let mut bytes = sample(little);
            let (o, root) = header(&bytes).unwrap();
            for i in 0..bytes.len() {
                assert!(update(Some(&bytes[..i]), &edits).is_err());
            }
            let pos = root.end() - 4;
            bytes[pos..pos + 4].copy_from_slice(&o.l(root.at));
            assert!(update(Some(&bytes), &edits).is_err());
            bytes[pos..pos + 4].fill(0);
            let pos = root.find(0x110).unwrap().at + 8;
            bytes[pos..pos + 4].copy_from_slice(&o.l(root.at));
            assert!(update(Some(&bytes), &edits).is_err());
        }
    }
    #[test]
    fn repeated_edits_reuse_existing_payloads_and_preserve_flash_flags() {
        for little in [true, false] {
            let order = Endian(little);
            let mut data = pack(order, vec![], vec![(0x9209, 3, order.s(0x18).to_vec())]);
            let mut size = None;
            for turn in 0..100 {
                let flash = turn % 2;
                data = update(
                    Some(&data),
                    &fields(&[
                        (Latitude, &format!("{}0", turn % 5)),
                        (Longitude, "180"),
                        (Flash, &flash.to_string()),
                        (Title, &format!("Photo {turn:03}")),
                    ]),
                )
                .unwrap();
                assert_eq!(*size.get_or_insert(data.len()), data.len());
                let (o, main) = header(&data).unwrap();
                let sub = child(&data, o, &main, EXIF).unwrap();
                assert_eq!(
                    o.short(&data[sub.find(0x9209).unwrap().value.clone()]),
                    0x18 | flash
                );
                let fields = read(&data).unwrap();
                assert_eq!(fields[&Latitude], ((turn % 5) * 10).to_string());
                assert_eq!(fields[&Longitude], "180");
            }
        }
    }

    #[test]
    fn thumbnail_bytes_and_directory_pointers_survive_new_fields() {
        for little in [false, true] {
            let order = Endian(little);
            let mut data = pack(order, vec![(UP, 3, order.s(1).to_vec())], vec![]);
            let thumbnail_dir = data.len();
            let thumbnail_start = thumbnail_dir + 30;
            let original = b"thumbnail-data";
            let next = thumbnail_dir - 4;
            data[next..thumbnail_dir].copy_from_slice(&order.l(thumbnail_dir));
            data.extend(order.s(2));
            for (tag, n) in [(0x201, thumbnail_start), (0x202, original.len())] {
                data.extend(order.s(tag));
                data.extend(order.s(4));
                data.extend(order.l(1));
                data.extend(order.l(n));
            }
            data.extend([0; 4]);
            data.extend(original);
            let edits = fields(&[(Title, "Unrelated text"), (Orientation, "3"), (Flash, "0")]);
            let next = update(Some(&data), &edits).unwrap();
            assert_eq!(header(&next).unwrap().1.next, thumbnail_dir);
            assert_eq!(data[thumbnail_dir..], next[thumbnail_dir..data.len()]);
            assert_eq!(
                image::metadata::Orientation::from_exif_chunk(&next)
                    .unwrap()
                    .to_exif(),
                3
            );
            // Malformed pointer aliases the primary image directory.
            data[thumbnail_dir + 10..thumbnail_dir + 14].copy_from_slice(&order.l(8));
            assert!(update(Some(&data), &edits).is_err());
        }
    }
}

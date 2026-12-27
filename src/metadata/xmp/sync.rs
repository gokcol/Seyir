//! Read and patch the primary RDF subject only. Keep linked images, editing
//! history, unknown namespaces and translations outside the edited fields.
use super::{
    DC, EMPTY_PACKET, RDF, XML, alternate, descriptions, escape, list_members, parse, root, text,
    text_value, validate,
};
use crate::metadata::fields::{Key, Key::*, Values};
use roxmltree::{Attribute, Node};
use std::ops::Range;

pub(super) const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";
const EXIF: &str = "http://ns.adobe.com/exif/1.0/";
const AUX: &str = "http://ns.adobe.com/exif/1.0/aux/";
const EXIF_EX: &str = "http://cipa.jp/exif/1.0/";
const PS: &str = "http://ns.adobe.com/photoshop/1.0/";
const UNSAFE: &str = "This metadata layout cannot be changed safely.";

const PREFIXES: &[(&str, &str)] = &[
    (DC, "dc"),
    (XMP, "xmp"),
    (TIFF, "tiff"),
    (EXIF, "exif"),
    (AUX, "aux"),
    (EXIF_EX, "exifEX"),
    (PS, "photoshop"),
];

// Canonical properties first, then older spelling variants. Reading and
// clearing use the same names. Writes consolidate old aliases.
type Property = (Key, &'static str, &'static str);
const PROPERTIES: &[Property] = &[
    (Title, DC, "title"),
    (Description, DC, "description"),
    (Author, DC, "creator"),
    (Copyright, DC, "rights"),
    (Keywords, DC, "subject"),
    (Taken, EXIF, "DateTimeOriginal"),
    (Taken, PS, "DateCreated"),
    (Make, TIFF, "Make"),
    (Model, TIFF, "Model"),
    (Lens, EXIF_EX, "LensModel"),
    (Lens, AUX, "Lens"),
    (Iso, EXIF, "ISOSpeedRatings"),
    (Aperture, EXIF, "FNumber"),
    (Exposure, EXIF, "ExposureTime"),
    (Focal, EXIF, "FocalLength"),
    (Flash, EXIF, "Flash"),
    (Balance, EXIF, "WhiteBalance"),
    (Digitized, XMP, "CreateDate"),
    (Digitized, EXIF, "DateTimeDigitized"),
    (Modified, XMP, "ModifyDate"),
    (Latitude, EXIF, "GPSLatitude"),
    (Longitude, EXIF, "GPSLongitude"),
    (Altitude, EXIF, "GPSAltitude"),
    (Altitude, EXIF, "GPSAltitudeRef"),
    (City, PS, "City"),
    (Country, PS, "Country"),
    (Artist, TIFF, "Artist"),
    (Comment, EXIF, "UserComment"),
    (Resolution, TIFF, "XResolution"),
    (Resolution, TIFF, "YResolution"),
    (Resolution, TIFF, "ResolutionUnit"),
    (Orientation, TIFF, "Orientation"),
    (Software, XMP, "CreatorTool"),
    (Rating, XMP, "Rating"),
];
const ALIASES: &[Property] = &[
    (Description, TIFF, "ImageDescription"),
    (Copyright, TIFF, "Copyright"),
    (Lens, EXIF, "LensModel"),
    (Iso, EXIF_EX, "PhotographicSensitivity"),
    (Iso, EXIF, "PhotographicSensitivity"),
    (Software, TIFF, "Software"),
    (Modified, TIFF, "DateTime"),
    (Taken, EXIF, "DateCreated"),
    (Taken, EXIF, "CreateDate"),
    (Taken, "", "CreateDate"),
    (Taken, "", "DateCreated"),
    (Taken, "", "DateTimeOriginal"),
    (Latitude, EXIF, "GPSLatitudeRef"),
    (Longitude, EXIF, "GPSLongitudeRef"),
];

#[derive(Copy, Clone)]
enum Item<'a, 'i> {
    Attr(Attribute<'a, 'i>),
    Element(Node<'a, 'i>),
}
impl Item<'_, '_> {
    fn range(self) -> Range<usize> {
        match self {
            Self::Attr(a) => a.range(),
            Self::Element(e) => e.range(),
        }
    }

    fn raw(self) -> String {
        let node = match self {
            Self::Attr(a) => return a.value().to_owned(),
            Self::Element(n) => n,
        };
        if let Some(item) = list_members(node, "Alt")
            .find(|item| item.attribute((XML, "lang")) == Some("x-default"))
            .or_else(|| list_members(node, "Alt").next())
        {
            return text_value(item);
        }
        for name in ["Seq", "Bag"] {
            let mut items = list_members(node, name).map(text_value);
            if let Some(first) = items.next() {
                if node.has_tag_name((EXIF, "ISOSpeedRatings")) {
                    return first;
                }
                return items.fold(first, |mut s, v| {
                    s.push_str(", ");
                    s.push_str(&v);
                    s
                });
            }
        }
        node.attribute((RDF, "resource"))
            .map_or_else(|| text_value(node), str::to_owned)
    }
}

fn find<'a, 'i>(subject: &[Node<'a, 'i>], ns: &str, property: &str) -> Vec<Item<'a, 'i>> {
    let mut found = vec![];
    for desc in subject {
        for attr in desc.attributes() {
            if attr.name() == property && attr.namespace().unwrap_or("") == ns {
                found.push(Item::Attr(attr));
            }
        }
        for node in desc.children().filter(Node::is_element) {
            let tag = node.tag_name();
            if tag.name() == property && tag.namespace().unwrap_or("") == ns {
                found.push(Item::Element(node));
            }
        }
    }
    found
}

fn number(s: &str) -> Option<f64> {
    let v = if let Some((n, d)) = s.split_once('/') {
        n.trim().parse::<f64>().ok()? / d.trim().parse::<f64>().ok()?
    } else {
        s.trim().parse().ok()?
    };
    v.is_finite().then_some(v)
}
fn decimal(n: f64, places: usize) -> String {
    format!("{n:.places$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

fn ratio(s: &str) -> Option<String> {
    let n = number(s)?.abs();
    if let Some((a, b)) = s.split_once('/')
        && let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>())
    {
        return Some(reduced(a, b));
    }
    let mut d = 1_000_000;
    while d > 1 && n * f64::from(d) > f64::from(u32::MAX) {
        d /= 10;
    }
    let v = (n * f64::from(d)).round();
    if v > f64::from(u32::MAX) || (v == 0. && n != 0.) {
        return None;
    }
    Some(reduced(v as u32, d))
}

fn reduced(n: u32, d: u32) -> String {
    let (mut a, mut b) = (n, d);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    format!("{}/{}", n / a, d / a)
}

// XMP GPSCoordinate is degrees and decimal minutes or D,M,S, with a
// trailing compass direction. The editor uses signed decimal degrees.
fn gps(s: &str, latitude: bool, reference: &str) -> Option<String> {
    let suffix = s.trim().chars().last()?;
    let (value, direction) = if matches!(suffix, 'N' | 'S' | 'E' | 'W') {
        (s.trim().strip_suffix(suffix)?, Some(suffix))
    } else {
        (s, reference.chars().next())
    };
    let mut parts = value.split(',');
    let d = number(parts.next()?)?;
    let m = number(parts.next().unwrap_or("0"))?;
    let sec = number(parts.next().unwrap_or("0"))?;
    let degrees = d.abs() + (m + sec / 60.) / 60.;
    if parts.next().is_some()
        || !(0.0..60.).contains(&m)
        || !(0.0..60.).contains(&sec)
        || degrees > if latitude { 90. } else { 180. }
    {
        return None;
    }
    let sign = match (latitude, direction) {
        (_, None) => d.signum(),
        (true, Some('N')) | (false, Some('E')) => 1.,
        (true, Some('S')) | (false, Some('W')) => -1.,
        _ => return None,
    };
    Some(decimal(degrees * sign, 8))
}

fn fired<'a, 'i>(item: Item<'a, 'i>) -> Vec<Item<'a, 'i>> {
    let Item::Element(node) = item else {
        return vec![];
    };
    let mut nodes = vec![node];
    nodes.extend(
        node.children()
            .filter(|n| n.has_tag_name((RDF, "Description"))),
    );
    find(&nodes, EXIF, "Fired")
}

fn decode(key: Key, item: Item<'_, '_>, nodes: &[Node<'_, '_>]) -> Option<String> {
    let raw = item.raw();
    let s = raw.trim();
    let other = |ns, name| find(nodes, ns, name).first().map(|i| i.raw());
    let value = match key {
        Taken | Digitized | Modified => {
            let clock = s.get(..19)?.replace(' ', "T");
            super::capture_time(&[clock])?
        }
        Exposure if number(s)? < 1. => ratio(s)?,
        Exposure | Aperture | Focal => decimal(number(s)?, 6),
        Flash => {
            let flag = fired(item).first().map(|i| i.raw()).unwrap_or(raw);
            match flag.trim() {
                "True" | "true" => "1".into(),
                "False" | "false" => "0".into(),
                n => (n.parse::<u16>().ok()? & 1).to_string(),
            }
        }
        Latitude | Longitude => {
            let name = if key == Latitude {
                "GPSLatitudeRef"
            } else {
                "GPSLongitudeRef"
            };
            gps(s, key == Latitude, &other(EXIF, name).unwrap_or_default())?
        }
        Altitude => {
            let multiplier = if other(EXIF, "GPSAltitudeRef").as_deref() == Some("1") {
                -1.
            } else {
                1.
            };
            decimal(number(s)? * multiplier, 6)
        }
        Resolution => {
            let x = number(s)?;
            if let Some(y) = other(TIFF, "YResolution")
                && number(&y)? != x
            {
                return None;
            }
            let factor = match other(TIFF, "ResolutionUnit").as_deref() {
                Some("3") => 2.54,
                Some("2") | None => 1.,
                _ => return None,
            };
            decimal(x * factor, 6)
        }
        _ => raw,
    };
    (!value.trim().is_empty()).then_some(value)
}

pub(in crate::metadata) fn read(packet: &[u8]) -> Result<Values, String> {
    let doc = parse(text(packet)?)?;
    let Subject { nodes, .. } = subject(&doc)?;
    let mut out = Values::new();
    for &(key, ns, name) in PROPERTIES.iter().chain(ALIASES) {
        if out.contains_key(&key)
            || matches!(
                name,
                "GPSAltitudeRef"
                    | "GPSLatitudeRef"
                    | "GPSLongitudeRef"
                    | "YResolution"
                    | "ResolutionUnit"
            )
        {
            continue;
        }
        let items = find(&nodes, ns, name);
        if items.len() > 1 {
            return Err(UNSAFE.into());
        }
        if let Some(value) = items.first().and_then(|i| decode(key, *i, &nodes)) {
            out.insert(key, value);
        }
    }
    Ok(out)
}

fn encode(
    (key, _, name): Property,
    input: &str,
    previous: Option<Item<'_, '_>>,
) -> Result<String, String> {
    if matches!(key, Title | Description | Copyright | Comment) {
        let translations = previous
            .into_iter()
            .filter_map(|item| match item {
                Item::Element(node) => Some(node),
                _ => None,
            })
            .flat_map(|node| list_members(node, "Alt"))
            .filter_map(|li| {
                let lang = li.attribute((XML, "lang")).filter(|s| *s != "x-default")?;
                Some((lang.to_owned(), text_value(li)))
            });
        let items = alternate(translations, input);
        return Ok(if items.is_empty() {
            items
        } else {
            format!("<rdf:Alt>{items}</rdf:Alt>")
        });
    }
    if input.is_empty() {
        return Ok(String::new());
    }
    Ok(match key {
        Keywords | Author | Iso => {
            let container = if key == Keywords { "Bag" } else { "Seq" };
            let mut children = String::new();
            // The author is a single credit and can contain a comma.
            for member in input
                .split(|c| key == Keywords && c == ',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                children.push_str(&format!("<rdf:li>{}</rdf:li>", escape(member)));
            }
            format!("<rdf:{container}>{children}</rdf:{container}>")
        }
        Taken | Modified | Digitized => {
            let mut date = input.replace(' ', "T");
            if let Some(item) = previous
                && let Ok(old) = crate::metadata::privacy::packets::shift_xml(&item.raw(), 0)
            {
                date.push_str(&old[19..]);
            }
            date
        }
        Latitude | Longitude => {
            let n = number(input).ok_or(UNSAFE)?;
            let dir = match (key, n < 0.) {
                (Latitude, true) => 'S',
                (Latitude, false) => 'N',
                (_, true) => 'W',
                (_, false) => 'E',
            };
            let d = n.abs();
            format!("{},{}{dir}", d.trunc(), decimal(d.fract() * 60.0, 8))
        }
        Resolution if name == "ResolutionUnit" => "2".into(),
        Altitude if name == "GPSAltitudeRef" => {
            u8::from(number(input).ok_or(UNSAFE)? < 0.).to_string()
        }
        Resolution | Altitude | Focal | Aperture | Exposure => ratio(input).ok_or(UNSAFE)?,
        Flash => format!(
            "<rdf:Description exif:Fired='{}'/>",
            if input == "1" { "True" } else { "False" }
        ),
        _ => escape(input),
    })
}

type Patch = (Range<usize>, String);

fn append_child(node: Node<'_, '_>, xml: &str, desc: String) -> Result<Patch, String> {
    let span = node.range();
    let fragment = &xml[span.clone()];
    if fragment.ends_with("/>") {
        let qname = fragment[1..]
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .ok_or(UNSAFE)?;
        Ok((span.end - 2..span.end, format!(">{desc}</{qname}>")))
    } else {
        let at = span.start + fragment.rfind("</").ok_or(UNSAFE)?;
        Ok((at..at, desc))
    }
}

/// Edit only Fired inside a structured Flash. Other information such as
/// metering mode and red-eye reduction belongs to the original exposure.
fn flash_parts(
    item: Item<'_, '_>,
    xml: &str,
    input: &str,
    changes: &mut Vec<Patch>,
) -> Result<bool, String> {
    let bits = fired(item);
    let truth = if input == "1" { "True" } else { "False" };
    let element = || format!("<exif:Fired xmlns:exif='{EXIF}'>{truth}</exif:Fired>");
    if bits.is_empty() {
        let Item::Element(node) = item else {
            return Ok(false);
        };
        let desc = node
            .children()
            .find(|n| n.has_tag_name((RDF, "Description")));
        if let Some(parent) = desc
            .or_else(|| (node.attribute((RDF, "parseType")) == Some("Resource")).then_some(node))
        {
            if !input.is_empty() {
                changes.push(append_child(parent, xml, element())?);
            }
            return Ok(true);
        }
        if node.children().any(|n| n.is_element()) {
            return Err(UNSAFE.into());
        }
        return Ok(false);
    }
    for flag in bits {
        if input.is_empty() {
            changes.push((flag.range(), String::new()));
        } else if let Item::Attr(a) = flag {
            changes.push((a.range_value(), truth.into()));
        } else if let Item::Element(node) = flag {
            changes.push((node.range(), element()));
        }
    }
    Ok(true)
}

struct Subject<'a, 'i> {
    rdf: Node<'a, 'i>,
    about: &'a str,
    nodes: Vec<Node<'a, 'i>>,
}
fn subject<'a, 'i>(doc: &'a roxmltree::Document<'i>) -> Result<Subject<'a, 'i>, String> {
    let rdf = root(doc)?;
    let (subject, group) = descriptions(rdf);
    if doc
        .descendants()
        .filter(|n| n.has_tag_name((RDF, "RDF")))
        .count()
        != 1
        || (!subject.is_empty()
            && rdf.children().any(|n| {
                n.has_tag_name((RDF, "Description")) && n.attribute((RDF, "about")) != Some(subject)
            }))
    {
        return Err(UNSAFE.into());
    }
    Ok(Subject {
        rdf,
        about: subject,
        nodes: group.collect(),
    })
}

pub(in crate::metadata) fn update(
    original: Option<&[u8]>,
    edits: &Values,
) -> Result<Vec<u8>, String> {
    if edits.is_empty() {
        return Ok(original.unwrap_or_default().to_vec());
    }
    let xml = text(original.unwrap_or(EMPTY_PACKET))?;
    let doc = parse(xml)?;
    let Subject { rdf, about, nodes } = subject(&doc)?;
    let mut changes = Vec::new();
    let mut additions = String::new();
    for &(key, ns, name) in ALIASES {
        if edits.contains_key(&key) {
            for item in find(&nodes, ns, name) {
                changes.push((item.range(), String::new()));
            }
        }
    }
    if crate::metadata::iptc::sync::applies(edits) {
        for item in find(&nodes, PS, "LegacyIPTCDigest") {
            changes.push((item.range(), String::new()));
        }
    }
    for &spec @ (key, ns, name) in PROPERTIES {
        let Some(input) = edits.get(&key) else {
            continue;
        };
        key.valid(input)?;
        validate(input)?;
        let existing = find(&nodes, ns, name);
        if existing.len() > 1 {
            return Err(UNSAFE.into());
        }
        let old = existing.first().copied();
        if key == Author && old.is_some_and(|item| item.raw() == *input) {
            // Preserve existing creator lists when filling missing namespaces.
            continue;
        }
        if key == Flash
            && let Some(item) = old
            && flash_parts(item, xml, input, &mut changes)?
        {
            continue;
        }
        let body = encode(spec, input, old)?;
        if body.is_empty() {
            if let Some(item) = old {
                changes.push((item.range(), String::new()));
            }
            continue;
        }
        let prefix = PREFIXES.iter().find(|p| p.0 == ns).ok_or(UNSAFE)?.1;
        let qualified = format!("{prefix}:{name}");
        let tag = format!("<{qualified}>{body}</{qualified}>");
        match old {
            Some(Item::Attr(attr)) if !body.starts_with('<') => {
                changes.push((attr.range_value(), body));
            }
            Some(Item::Element(node)) => {
                // A packet may bind the same namespaces under other prefixes.
                let mut xmlns = String::new();
                for (p, uri) in [(prefix, ns), ("rdf", RDF)] {
                    if node.parent().and_then(|n| n.lookup_namespace_uri(Some(p))) != Some(uri) {
                        xmlns.push_str(&format!(" xmlns:{p}='{uri}'"));
                    }
                }
                changes.push((
                    node.range(),
                    format!("<{qualified}{xmlns}>{body}</{qualified}>"),
                ));
            }
            other => {
                if let Some(attr) = other {
                    changes.push((attr.range(), String::new()));
                }
                additions.push_str(&tag);
            }
        }
    }
    if !additions.is_empty() {
        let mut declarations = format!("xmlns:rdf='{RDF}'");
        for &(uri, p) in PREFIXES {
            if additions.contains(&format!("<{p}:")) {
                declarations.push_str(&format!(" xmlns:{p}='{uri}'"));
            }
        }
        let desc = format!(
            "<rdf:Description {declarations} rdf:about='{}'>{additions}</rdf:Description>",
            escape(about)
        );
        changes.push(append_child(rdf, xml, desc)?);
    }
    if changes.is_empty() {
        return Ok(original.unwrap_or_default().to_vec());
    }
    changes.sort_unstable_by_key(|(r, _)| r.start);
    let mut result = String::new();
    let mut from = 0;
    for (range, replacement) in changes {
        result.push_str(xml.get(from..range.start).ok_or(UNSAFE)?);
        result.push_str(&replacement);
        from = range.end;
    }
    result.push_str(&xml[from..]);
    if result == xml {
        return Ok(original.unwrap_or_default().to_vec());
    }
    parse(&result)?;
    Ok(result.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(edits: &[(Key, &str)]) -> Values {
        edits.iter().map(|&(k, v)| (k, v.to_owned())).collect()
    }

    #[test]
    fn complete_edit_round_trip_including_exif_types() {
        let changes = values(&[
            (Title, "<One> & 'Two'"),
            (Description, "Café 🐱"),
            (Author, "A, B"),
            (Copyright, "©"),
            (Keywords, "white, snow"),
            (Taken, "1980-12-04 01:02:03"),
            (Digitized, "2023-10-12 04:05:06"),
            (Modified, "2024-03-01 04:02:00"),
            (Make, "A"),
            (Model, "B"),
            (Lens, "C"),
            (Iso, "320"),
            (Exposure, "1/250"),
            (Aperture, "2.8"),
            (Focal, "31.25"),
            (Flash, "1"),
            (Balance, "0"),
            (Latitude, "-3.98765432"),
            (Longitude, "-159.12345678"),
            (Altitude, "-19.03"),
            (City, "İstanbul"),
            (Country, "Türkiye"),
            (Artist, "D"),
            (Comment, "My comment"),
            (Resolution, "300"),
            (Orientation, "6"),
            (Software, "Editor"),
            (Rating, "5"),
        ]);
        assert_eq!(changes.len(), Key::ALL.len());
        let original = update(None, &changes).unwrap();
        assert_eq!(read(&original).unwrap(), changes);
        let packet = text(&original).unwrap();
        assert!(packet.contains("<exif:FNumber>14/5</exif:FNumber>"));
        assert!(packet.contains("<tiff:ResolutionUnit>2</tiff:ResolutionUnit>"));
        assert!(packet.contains("<exif:GPSAltitudeRef>1</exif:GPSAltitudeRef>"));
        assert_eq!(update(Some(&original), &changes).unwrap(), original);
        let reset = changes.keys().map(|&k| (k, String::new())).collect();
        let cleared = update(Some(&original), &reset).unwrap();
        assert!(read(&cleared).unwrap().is_empty());
        assert!(update(None, &reset).unwrap().is_empty());
        assert_eq!(
            read(&update(Some(&cleared), &changes).unwrap()).unwrap(),
            changes
        );
    }

    #[test]
    fn subject_translations_flash_auxiliary_fields_and_utc_offsets_survive() {
        let packet = format!(
            r#"<r:RDF xmlns:r="{RDF}" xmlns:d="{DC}" xmlns:e="{EXIF}" xmlns:p="{PS}">
            <r:Description r:about="thumbnail" e:DateTimeOriginal="2000-05-03T00:00:00"/>
            <r:Description p:LegacyIPTCDigest="obsolete" e:DateTimeOriginal="2001-01-01T00:00:00.084+02:00" e:GPSLongitude="42,30,00W">
                <d:title><r:Alt><r:li xml:lang="fr">Bonjour</r:li><r:li xml:lang="x-default">old</r:li></r:Alt></d:title>
                <e:Flash r:parseType="Resource"><e:Fired>False</e:Fired><e:Mode>3</e:Mode></e:Flash>
                <e:History><e:DateTimeOriginal>old history</e:DateTimeOriginal></e:History>
            </r:Description></r:RDF>"#
        );
        let mut expected = values(&[
            (Title, "old"),
            (Flash, "0"),
            (Taken, "2001-01-01 00:00:00"),
            (Longitude, "-42.5"),
        ]);
        assert_eq!(read(packet.as_bytes()).unwrap(), expected);
        let edits = values(&[(Title, "New"), (Flash, "1"), (Taken, "2024-02-29 12:00:00")]);
        let changed = update(Some(packet.as_bytes()), &edits).unwrap();
        expected.extend(edits);
        assert_eq!(read(&changed).unwrap(), expected);
        let s = text(&changed).unwrap();
        for value in [
            "Bonjour",
            "<e:Mode>3</e:Mode>",
            "old history",
            "2000-05-03T00:00:00",
            "2024-02-29T12:00:00.084+02:00",
        ] {
            assert!(s.contains(value), "{s}");
        }
        assert!(!s.contains("obsolete"));
    }

    #[test]
    fn digitization_survives_capture_shift_and_clear_without_becoming_a_capture_date() {
        let edits = values(&[
            (Digitized, "2025-03-06 07:08:09"),
            (Taken, "1975-12-01 00:00:00"),
        ]);
        let packet = update(None, &edits).unwrap();
        let doc = parse(text(&packet).unwrap()).unwrap();
        assert_eq!(
            super::super::capture_values(&doc).unwrap(),
            ["1975-12-01T00:00:00", "1975-12-01T00:00:00"]
        );
        let removed = update(Some(&packet), &values(&[(Taken, "")])).unwrap();
        let doc = parse(text(&removed).unwrap()).unwrap();
        assert!(super::super::capture_values(&doc).unwrap().is_empty());
        assert_eq!(read(&removed).unwrap()[&Digitized], edits[&Digitized]);
    }

    #[test]
    fn malformed_packets_and_non_finite_coordinates_are_rejected() {
        assert!(update(Some(b"<broken"), &values(&[(Model, "X")])).is_err());
        assert!(update(None, &values(&[(Latitude, "NaN")])).is_err());
        let xml = format!(
            "<r:RDF xmlns:r='{RDF}' xmlns:d='{DC}'><r:Description d:title='old'><d:title>another</d:title></r:Description></r:RDF>"
        );
        assert!(update(Some(xml.as_bytes()), &values(&[(Title, "changed")])).is_err());
        let xml = format!("<r:RDF xmlns:r='{RDF}'/>");
        let new = update(Some(xml.as_bytes()), &values(&[(Title, "changed")])).unwrap();
        assert_eq!(read(&new).unwrap()[&Title], "changed");
    }
}

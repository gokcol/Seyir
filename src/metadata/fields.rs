//! Metadata editor units: local wall-clock dates, seconds, millimetres,
//! decimal degrees, metres and pixels per inch. Storage codecs own conversion.
use super::privacy;
use std::collections::BTreeMap;

macro_rules! keys {
    ($($name:ident => $label:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, serde::Serialize, serde::Deserialize)]
        pub(crate) enum Key { $($name),* }
        impl Key {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$name),*];
            pub(crate) fn label(self) -> &'static str {
                match self { $(Self::$name => $label),* }
            }
        }
    }
}

keys! {
    Title => "Title", Taken => "Date taken", Description => "Description",
    Keywords => "Keywords", Rating => "Rating", Author => "Author",
    Copyright => "Copyright", Artist => "Artist", Comment => "Comments",
    City => "City", Country => "Country", Latitude => "Latitude",
    Longitude => "Longitude", Altitude => "Altitude", Make => "Camera make",
    Model => "Camera model", Lens => "Lens model", Iso => "ISO",
    Aperture => "Aperture", Exposure => "Exposure", Focal => "Focal length",
    Flash => "Flash fired", Balance => "White balance", Digitized => "Date digitized",
    Modified => "EXIF modified", Resolution => "Print resolution",
    Orientation => "Orientation", Software => "Software",
}

/// A missing key means leave unchanged. An empty value explicitly clears it.
pub(crate) type Values = BTreeMap<Key, String>;
pub(crate) const INVALID: &str = "Check the value and units.";
pub(crate) const TOO_LONG: &str = "Text is too long or contains unsupported characters.";

fn decimal(s: &str, places: usize) -> Option<f64> {
    let raw = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (a, b) = raw.split_once('.').unwrap_or((raw, ""));
    if b.len() > places || !a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse::<f64>().ok().filter(|n| n.is_finite())
}

impl Key {
    pub(crate) fn in_exif(self) -> bool {
        !matches!(self, Self::City | Self::Country)
    }

    pub(crate) fn coordinates(self) -> bool {
        matches!(self, Self::Latitude | Self::Longitude | Self::Altitude)
    }

    pub(crate) fn valid(self, s: &str) -> Result<(), &'static str> {
        use Key::*;
        if s.is_empty() {
            return Ok(());
        }
        if s.len() > 8192
            || s.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(TOO_LONG);
        }
        let integer = |lo, hi| {
            s.parse::<u16>()
                .is_ok_and(|v| (lo..=hi).contains(&v) && v.to_string() == s)
        };
        let positive = |max| decimal(s, 6).is_some_and(|v| v > 0. && v <= max);
        let ok = match self {
            Taken | Digitized | Modified => {
                if !privacy::valid_date(s) {
                    return Err(privacy::INVALID_DATE);
                }
                true
            }
            Rating => integer(0, 5),
            Orientation => integer(1, 8),
            Iso => integer(1, 65535),
            Flash | Balance => integer(0, 1),
            Exposure => {
                if let Some((n, d)) = s.split_once('/') {
                    [n, d].iter().all(|p| p.parse::<u32>().is_ok_and(|v| v > 0))
                } else {
                    positive(86400.)
                }
            }
            Resolution | Focal => positive(100_000.),
            Aperture => positive(1024.),
            Latitude => decimal(s, 8).is_some_and(|v| v.abs() <= 90.),
            Longitude => decimal(s, 8).is_some_and(|v| v.abs() <= 180.),
            Altitude => decimal(s, 6).is_some_and(|v| v.abs() <= 100_000.),
            Keywords => s.split(',').any(|k| !k.trim().is_empty()),
            _ => true,
        };
        if ok { Ok(()) } else { Err(INVALID) }
    }
}

#[derive(Clone, Default, Debug)]
pub(crate) struct Sources {
    pub exif: Values,
    pub xmp: Values,
    pub iptc: Values,
    pub density: Option<(&'static str, String)>,
}
impl Sources {
    pub(crate) fn entries(&self) -> [(&'static str, &Values); 3] {
        [
            ("EXIF", &self.exif),
            ("XMP", &self.xmp),
            ("IPTC", &self.iptc),
        ]
    }

    pub(crate) fn missing_copy(&self, key: Key, jpeg: bool) -> bool {
        !self.xmp.contains_key(&key)
            || (key.in_exif() && !self.exif.contains_key(&key))
            || (jpeg && super::iptc::sync::supports(key) && !self.iptc.contains_key(&key))
    }

    pub(crate) fn preferred(&self, key: Key) -> Option<&str> {
        use Key::*;
        let order = if matches!(
            key,
            Title | Author | Description | Copyright | Keywords | Comment | Rating | City | Country
        ) {
            [&self.xmp, &self.exif, &self.iptc]
        } else {
            [&self.exif, &self.xmp, &self.iptc]
        };
        order
            .into_iter()
            .find_map(|map| map.get(&key))
            .map(String::as_str)
            .or_else(|| {
                self.density
                    .as_ref()
                    .filter(|_| key == Resolution)
                    .map(|(_, v)| v.as_str())
            })
    }
}

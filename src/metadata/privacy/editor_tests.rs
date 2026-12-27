use super::*;
use crate::metadata::{
    self,
    fields::{
        Key::{self, *},
        Values,
    },
    headers,
};
use image::ImageFormat;
use std::{fs, io::Cursor};

fn sample(format: ImageFormat) -> Vec<u8> {
    let rgb = image::RgbImage::from_fn(11, 7, |x, y| {
        image::Rgb([(13 * x) as u8, (21 * y) as u8, 73])
    });
    let mut out = Cursor::new(Vec::new());
    rgb.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn patch(pairs: &[(Key, &str)]) -> Change {
    Change::Sync(pairs.iter().map(|&(k, v)| (k, v.to_owned())).collect())
}

fn all() -> Values {
    [
        (Title, "Spring portrait"),
        (Taken, "1989-04-19 15:04:03"),
        (Description, "An afternoon by the lake"),
        (Keywords, "lake, family"),
        (Rating, "4"),
        (Author, "Jo"),
        (Artist, "A. Example"),
        (Copyright, "Studio"),
        (Comment, "Scanned print"),
        (Make, "Example"),
        (Model, "P4"),
        (Lens, "Wide 28"),
        (City, "İstanbul"),
        (Country, "Türkiye"),
        (Latitude, "41.0082"),
        (Longitude, "28.9784"),
        (Altitude, "-8.5"),
        (Iso, "400"),
        (Aperture, "2.8"),
        (Exposure, "1/125"),
        (Focal, "28"),
        (Flash, "0"),
        (Balance, "1"),
        (Digitized, "2021-12-01 12:34:56"),
        (Modified, "2024-04-19 14:04:44"),
        (Resolution, "300"),
        (Orientation, "6"),
        (Software, "Archive"),
    ]
    .into_iter()
    .map(|(k, v)| (k, v.into()))
    .collect()
}

#[test]
fn synchronized_preview_is_a_readback_of_all_fields_and_preserves_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let values = all();
    assert_eq!(values.len(), Key::ALL.len());
    for (format, name) in [
        (ImageFormat::Jpeg, "image.jpg"),
        (ImageFormat::Png, "image.png"),
        (ImageFormat::WebP, "image.webp"),
    ] {
        let path = dir.path().join(name);
        let bytes = sample(format);
        fs::write(&path, &bytes).unwrap();
        let review = preview(
            &path,
            Change::Sync(values.clone()).into(),
            Some(&metadata::read(&path).unwrap()),
        )
        .unwrap();
        let fields = review.fields.as_ref().unwrap();
        for (&key, value) in &values {
            assert!(
                fields
                    .iter()
                    .any(|f| f.label == key.label() && f.after == Some(Value::Text(value.clone()))),
                "{key:?} {format:?} {fields:?}"
            );
        }
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let copy = review.save(Some(dir.path())).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let written = fs::read(&copy).unwrap();
        let back = metadata::read(&copy).unwrap();
        assert!(back.can_sync());
        if format == ImageFormat::Png {
            let chunk = |tag: &[u8]| written.windows(4).position(|s| s == tag).unwrap();
            assert!(chunk(b"iTXt") < chunk(b"IDAT"));
        }
        assert_eq!(back.sources.xmp, values);
        assert_eq!(back.sources.exif.len(), 26);
        assert_eq!(
            back.sources.iptc.len(),
            if format == ImageFormat::Jpeg { 10 } else { 0 }
        );
        for (ns, map) in back.sources.entries() {
            for (key, value) in map {
                assert_eq!(values[key], *value, "{key:?} {ns} {format:?}");
            }
        }
        assert_eq!(
            metadata::keyword_location(&copy).unwrap(),
            ("lake, family".to_owned(), true)
        );
        assert_eq!(
            image::load_from_memory(&bytes).unwrap().to_rgb8(),
            image::load_from_memory(&written).unwrap().to_rgb8()
        );
        if format == ImageFormat::Jpeg {
            let scans = |b: &[u8]| b.windows(2).position(|s| s == [255, 218]).unwrap();
            assert_eq!(&bytes[scans(&bytes)..], &written[scans(&written)..]);
        }
        let unchanged = prepare(&written, &Change::Sync(values.clone())).unwrap();
        assert!(!unchanged.summary.changed());
        assert_eq!(unchanged.bytes, written);
        let remove = Change::Sync(values.keys().map(|&k| (k, String::new())).collect());
        let review = preview(&copy, remove.into(), Some(&back)).unwrap();
        assert!(review.fields.unwrap().iter().all(|f| f.after.is_none()));
        let cleared = transform(
            &written,
            &Change::Sync(values.keys().map(|&k| (k, String::new())).collect()),
        )
        .unwrap()
        .0;
        let check = headers::sources(&cleared).unwrap();
        for (_, map) in check.entries() {
            assert!(map.is_empty(), "{map:?}");
        }
        for text in [
            "Spring portrait",
            "Studio",
            "An afternoon by the lake",
            "Scanned print",
            "1989",
        ] {
            assert!(
                !cleared.windows(text.len()).any(|b| b == text.as_bytes()),
                "{text}"
            );
        }
    }
}

#[test]
fn single_field_batch_edits_preserve_per_photo_credits_and_hide_unedited_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let change = Arc::new(patch(&[
        (Author, "New author"),
        (Rating, ""),
        (Keywords, "school, 1989"),
    ]));
    for i in 1..=4 {
        let mut values = all();
        values.insert(Artist, format!("Artist {i}"));
        let original = transform(&sample(ImageFormat::Jpeg), &Change::Sync(values.clone()))
            .unwrap()
            .0;
        let file = dir.path().join(format!("{i}.jpg"));
        fs::write(&file, &original).unwrap();
        let review = preview(&file, change.clone(), None).unwrap();
        let rows = review.fields.as_ref().unwrap();
        assert!(!format!("{rows:?}").contains("41.0082"));
        assert!(
            rows.iter()
                .any(|f| f.label == "Rating" && f.after.is_none())
        );
        assert!(
            rows.iter()
                .any(|f| f.label == "Author" && f.source == "EXIF · XMP · IPTC")
        );
        if i == 4 {
            fs::write(&file, b"Externally changed").unwrap();
            assert!(review.save(None).is_err());
            assert_eq!(fs::read(file).unwrap(), b"Externally changed");
            continue;
        }
        review.save(None).unwrap();
        let back = metadata::read(&file).unwrap();
        values.insert(Author, "New author".into());
        values.insert(Keywords, "school, 1989".into());
        values.remove(&Rating);
        assert_eq!(back.sources.xmp, values);
        assert_eq!(back.sources.exif[&Artist], format!("Artist {i}"));
        assert_eq!(back.sources.iptc[&Author], "New author");
    }
}

#[test]
fn independent_capture_and_scanner_dates_survive_shift_and_location_removal() {
    let original = sample(ImageFormat::Jpeg);
    let synced = transform(&original, &Change::Sync(all())).unwrap().0;
    let shifted = transform(&synced, &Change::Shift(3600)).unwrap().0;
    let after = headers::sources(&shifted).unwrap();
    for (_, map) in after.entries() {
        assert_eq!(map[&Taken], "1989-04-19 16:04:03");
        assert_eq!(map[&Digitized], "2021-12-01 12:34:56");
    }
    let no_location = transform(&shifted, &Change::Location).unwrap().0;
    let after = headers::sources(&no_location).unwrap();
    for (_, map) in after.entries() {
        for k in [City, Country, Latitude, Longitude, Altitude] {
            assert!(!map.contains_key(&k), "{k:?}");
        }
        assert_eq!(map[&Title], "Spring portrait");
    }
    let personal = transform(&synced, &Change::Personal).unwrap().0;
    let after = headers::sources(&personal).unwrap();
    assert!(after.xmp.is_empty() && after.iptc.is_empty());
    for k in [
        Artist, Author, Title, Comment, Keywords, Rating, Latitude, Longitude,
    ] {
        assert!(!after.exif.contains_key(&k));
    }
    assert_eq!(after.exif[&Iso], "400");
}

#[test]
fn invalid_input_is_rejected_before_writing() {
    for (key, input) in [
        (Rating, "6"),
        (Orientation, "0"),
        (Flash, "yes"),
        (Iso, "100000"),
        (Exposure, "1/0"),
        (Aperture, "-1"),
        (Focal, "NaN"),
        (Balance, "2"),
        (Resolution, "0"),
        (Latitude, "91"),
        (Longitude, "180.1"),
        (Altitude, "inf"),
        (Modified, "2025-02-29 22:30:00"),
        (Digitized, "2010"),
        (Title, "abc\0def"),
    ] {
        assert!(
            patch(&[(key, input)]).validate().is_err(),
            "{key:?} {input}"
        );
    }
    assert!(transform(&sample(ImageFormat::Png), &patch(&[(Latitude, "41")])).is_err());
    assert!(transform(&sample(ImageFormat::Gif), &patch(&[(Title, "X")])).is_err());
}

fn with_app_segment(marker: u8, contents: &[u8]) -> Vec<u8> {
    let mut data = sample(ImageFormat::Jpeg);
    let len = u16::try_from(contents.len() + 2).unwrap();
    data.splice(
        2..2,
        [255, marker]
            .into_iter()
            .chain(len.to_be_bytes())
            .chain(contents.iter().copied()),
    );
    data
}

#[test]
fn iptc_only_capture_can_be_found_previewed_and_shifted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("print.jpg");
    let stamp = "1989-12-31 23:59:59";
    let iim =
        metadata::iptc::sync::update(None, &Values::from([(Taken, stamp.to_owned())])).unwrap();
    let data = with_app_segment(0xed, &iim);
    fs::write(&path, &data).unwrap();
    let original = metadata::read(&path).unwrap();
    assert_eq!(original.editable.as_ref().unwrap().taken, stamp);
    assert_eq!(metadata::date_taken(&path).unwrap().to_string(), stamp);
    let review = preview(&path, Change::Shift(1).into(), Some(&original)).unwrap();
    let change = review
        .fields
        .as_ref()
        .unwrap()
        .iter()
        .find(|r| r.label == "Date taken" && r.source == "IPTC")
        .unwrap();
    assert_eq!(change.before, Some(Value::Text(stamp.into())));
    assert_eq!(
        change.after,
        Some(Value::Text("1990-01-01 00:00:00".into()))
    );
    assert_eq!(fs::read(&path).unwrap(), data);
    review.save(None).unwrap();
    assert_eq!(
        metadata::date_taken(&path).unwrap().to_string(),
        "1990-01-01 00:00:00"
    );
}

#[test]
fn correcting_a_coordinate_keeps_a_complete_pair_in_each_format() {
    let points = Values::from([(Latitude, "41.12".into()), (Longitude, "-10.25".into())]);
    let exif = tiff::sync::update(None, &points).unwrap();
    let data = with_app_segment(0xe1, &[b"Exif\0\0".as_slice(), &exif].concat());
    assert!(headers::sources(&data).unwrap().xmp.is_empty());
    let after = prepare(&data, &patch(&[(Latitude, "-0.5")])).unwrap();
    let values = headers::sources(&after.bytes).unwrap();
    for m in [values.exif, values.xmp] {
        assert_eq!(m[&Latitude], "-0.5");
        assert_eq!(m[&Longitude], "-10.25");
    }
    assert!(prepare(&data, &patch(&[(Latitude, "")])).is_err());
}

#[test]
fn author_preserves_commas_and_never_changes_an_unchecked_artist() {
    let bytes = sample(ImageFormat::Jpeg);
    let name = "Doe, Jane";
    let updated = prepare(&bytes, &patch(&[(Author, name)])).unwrap().bytes;
    let sources = headers::sources(&updated).unwrap();
    for (_, map) in sources.entries() {
        assert_eq!(map[&Author], name);
        assert!(!map.contains_key(&Artist));
    }
    assert!(
        updated
            .windows(name.len())
            .filter(|s| *s == name.as_bytes())
            .count()
            >= 2
    );
    let with_artist = prepare(&updated, &patch(&[(Artist, name)])).unwrap().bytes;
    let cleared = prepare(&with_artist, &patch(&[(Author, "")]))
        .unwrap()
        .bytes;
    let sources = headers::sources(&cleared).unwrap();
    assert_eq!(sources.exif[&Artist], name);
    assert_eq!(sources.xmp[&Artist], name);
    assert!(sources.preferred(Author).is_none());
}

#[test]
fn updating_a_late_png_packet_makes_it_visible_to_early_readers() {
    let base = sample(ImageFormat::Png);
    let mut original = base[..base.len() - 12].to_vec();
    let xml = xmp::sync::update(
        None,
        &Values::from([(Title, "Old".into()), (City, "Paris".into())]),
    )
    .unwrap();
    let late = [container::PNG_XMP, &[0; 4], &xml].concat();
    rewrite::png_chunk(&mut original, b"iTXt", &late);
    original.extend_from_slice(&base[base.len() - 12..]);
    let after = prepare(&original, &patch(&[(Title, "New")])).unwrap().bytes;
    let positions = |s: &[u8]| after.windows(4).position(|w| w == s).unwrap();
    assert!(positions(b"iTXt") < positions(b"IDAT"));
    let read = headers::sources(&after).unwrap();
    assert_eq!(read.xmp[&Title], "New");
    assert_eq!(read.xmp[&City], "Paris");
    assert_eq!(
        image::load_from_memory(&base).unwrap(),
        image::load_from_memory(&after).unwrap()
    );
}

#[test]
fn batch_rules_merge_per_photo_before_preview_and_recheck_the_revision_on_save() {
    let dir = tempfile::tempdir().unwrap();
    let request = Arc::new(patch(&[(Author, "Nora"), (Keywords, "Scans, garden")]));
    let rules = Rules {
        missing_only: false,
        keywords: KeywordMode::Add,
    };
    for (format, name, old, new) in [
        (
            ImageFormat::Jpeg,
            "garden.jpg",
            "Flowers, Garden",
            "Flowers, Garden, Scans",
        ),
        (ImageFormat::Png, "lake.png", "Lake", "Lake, Scans, garden"),
        (ImageFormat::WebP, "untagged.webp", "", "Scans, garden"),
    ] {
        let path = dir.path().join(name);
        let source = sample(format);
        let original = if old.is_empty() {
            source
        } else {
            transform(&source, &patch(&[(Keywords, old), (Author, "Alex")]))
                .unwrap()
                .0
        };
        fs::write(&path, &original).unwrap();
        let fill = preview_with_rules(
            &path,
            request.clone(),
            None,
            Rules {
                missing_only: true,
                ..rules
            },
        )
        .unwrap();
        assert_eq!(fill.summary.changed(), old.is_empty());
        let preview = preview_with_rules(&path, request.clone(), None, rules).unwrap();
        assert!(
            preview
                .fields
                .as_ref()
                .unwrap()
                .iter()
                .any(|f| f.label == "Keywords" && f.after == Some(Value::Text(new.into())))
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        let copy = preview.save(Some(dir.path())).unwrap();
        let source = metadata::read(&copy).unwrap().sources;
        for (ns, map) in source.entries() {
            if ns == "IPTC" && format != ImageFormat::Jpeg {
                continue;
            }
            assert_eq!(map[&Keywords], new);
            assert_eq!(map[&Author], "Nora");
        }
        assert_eq!(fs::read(&path).unwrap(), original);
        let remove = preview_with_rules(
            &copy,
            Arc::new(patch(&[(Keywords, "scans, garden")])),
            None,
            Rules {
                keywords: KeywordMode::Remove,
                ..Default::default()
            },
        )
        .unwrap();
        remove.save(None).unwrap();
        let source = metadata::read(&copy).unwrap().sources;
        assert_eq!(
            source.preferred(Keywords),
            match format {
                ImageFormat::Jpeg => Some("Flowers"),
                ImageFormat::Png => Some("Lake"),
                _ => None,
            }
        );
        assert_eq!(source.preferred(Author), Some("Nora"));
        assert_eq!(
            image::open(&copy).unwrap().to_rgb8(),
            image::open(&path).unwrap().to_rgb8()
        );
        fs::write(&path, b"An external change").unwrap();
        assert!(preview.save(None).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"An external change");
    }
}

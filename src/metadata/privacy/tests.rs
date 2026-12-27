use super::*;
use crate::metadata::{date_taken, read};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use std::io::Cursor;

const CLEAR: Change = Change::All {
    orientation: false,
    profile: false,
};
fn edit(pairs: &[(usize, &str)]) -> Change {
    let mut values = Fields::default();
    for (i, v) in pairs {
        values[*i] = Some(v.to_string());
    }
    Change::Edit(values)
}

fn photo(format: ImageFormat) -> Vec<u8> {
    let rgb = RgbImage::from_fn(31, 29, |x, y| Rgb([(7 * x) as u8, (3 * y) as u8, 99]));
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(rgb)
        .write_to(&mut out, format)
        .unwrap();
    out.into_inner()
}
fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|s| s == needle)
}
pub(super) fn jpeg(little: bool) -> Vec<u8> {
    let src = photo(ImageFormat::Jpeg);
    let mut bytes = src[..2].to_vec();
    rewrite::jpeg_segment(&mut bytes, 0xe1, b"Exif\0\0", &tiff::sample(little)).unwrap();
    rewrite::jpeg_segment(&mut bytes, 0xe2, b"ICC_PROFILE\0\x01\x01", b"test profile").unwrap();
    rewrite::jpeg_segment(&mut bytes, 0xfe, b"", b"secret comment").unwrap();
    let packet=br#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <rdf:Description xmlns:e="http://ns.adobe.com/exif/1.0/" xmlns:s="urn:test" e:GPSLatitude="secret-latitude" e:DateTimeOriginal="2024-02-29T01:02:03">
    <s:LocationShown><s:City>secret-city</s:City></s:LocationShown><s:Tag>fishing</s:Tag>
    </rdf:Description></rdf:RDF>"#;
    rewrite::jpeg_segment(&mut bytes, 0xe1, container::JPEG_XMP, packet).unwrap();
    let mut photoshop = b"Photoshop 3.0\0".to_vec();
    photoshop.extend(b"8BIM\x04\x04\0\0");
    let iptc = b"\x1c\x02\x5a\x00\x07NewYork\x1c\x02\x19\x00\x05beach";
    photoshop.extend((iptc.len() as u32).to_be_bytes());
    photoshop.extend(iptc);
    rewrite::jpeg_segment(&mut bytes, 0xed, b"", &photoshop).unwrap();
    bytes.extend(&src[2..]);
    bytes
}

#[test]
fn location_removes_exif_gps_payload_xmp_and_iptc_in_both_byte_orders() {
    for little in [true, false] {
        let original = jpeg(little);
        let (result, summary) = transform(&original, &Change::Location).unwrap();
        assert_eq!(summary.labels(), ["Location"]);
        for s in [
            "gps-coordinate-test-data",
            "GPSLatitude",
            "secret-latitude",
            "secret-city",
            "NewYork",
            "LocationShown",
        ] {
            assert!(!contains(&result, s.as_bytes()), "{s}");
        }
        for s in [
            "private artist",
            "private serial",
            "Test camera",
            "private MakerNote",
            "beach",
            "fishing",
            "test profile",
            "2024:02:29",
            "secret comment",
        ] {
            assert!(contains(&result, s.as_bytes()), "{s}");
        }
        assert!(!transform(&result, &Change::Location).unwrap().1.changed());
        assert_eq!(
            transform(&result, &CLEAR).unwrap().0,
            photo(ImageFormat::Jpeg)
        );
    }
}

#[test]
fn personal_wipes_opaque_data_but_retains_technical_values() {
    for little in [true, false] {
        let (result, summary) = transform(&jpeg(little), &Change::Personal).unwrap();
        for key in ["Location", "EXIF artist", "XMP", "IPTC", "Comments"] {
            assert!(summary.labels().contains(&key));
        }
        for s in [
            "private",
            "secret",
            "gps-",
            "NewYork",
            "beach",
            "fishing",
            "Photoshop",
        ] {
            assert!(!contains(&result, s.as_bytes()), "{s}");
        }
        for s in ["Test camera", "test profile", "2024:02:29"] {
            assert!(contains(&result, s.as_bytes()), "{s}");
        }
        assert!(!transform(&result, &Change::Personal).unwrap().1.changed());
        assert_eq!(
            transform(&result, &CLEAR).unwrap().0,
            photo(ImageFormat::Jpeg)
        );
    }
}

#[test]
fn all_four_orientation_and_profile_choices_preserve_the_exact_jpeg() {
    use image::ImageDecoder;
    for little in [true, false] {
        let original = jpeg(little);
        for orientation in [true, false] {
            for profile in [true, false] {
                let (out, summary) = transform(
                    &original,
                    &Change::All {
                        orientation,
                        profile,
                    },
                )
                .unwrap();
                assert!(summary.labels().contains(&"Date taken"));
                assert_eq!(contains(&out, b"test profile"), profile);
                let mut decoder = image::codecs::jpeg::JpegDecoder::new(Cursor::new(&out)).unwrap();
                assert_eq!(
                    decoder.orientation().unwrap().to_exif(),
                    if orientation { 6 } else { 1 }
                );
                assert!(!contains(&out, b"2024:"));
                assert!(!contains(&out, b"Test camera"));
                assert_eq!(transform(&out, &CLEAR).unwrap().0, photo(ImageFormat::Jpeg));
            }
        }
    }
}

#[test]
fn jpeg_scan_stuffing_restart_and_inter_scan_comments_are_handled() {
    let mut data = photo(ImageFormat::Jpeg);
    data.truncate(data.len() - 2);
    data.extend([255, 0, 22, 255, 0xd1, 99]);
    let mut expected = data.clone();
    rewrite::jpeg_segment(&mut data, 0xfe, b"", b"private").unwrap();
    let scan = [255, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 42, 255, 0, 0, 255, 0xd9];
    data.extend(scan);
    expected.extend(scan);
    assert_eq!(transform(&data, &CLEAR).unwrap().0, expected);
}

#[test]
fn capture_date_and_descriptions_roundtrip_without_reencoding() {
    let dir = tempfile::tempdir().unwrap();
    for (format, ext) in [
        (ImageFormat::Jpeg, "jpg"),
        (ImageFormat::Png, "png"),
        (ImageFormat::WebP, "webp"),
    ] {
        let path = dir.path().join(format!("photo.{ext}"));
        let original = photo(format);
        fs::write(&path, &original).unwrap();
        let first = edit(&[
            (0, "Deniz & gökyüzü"),
            (2, "Arda"),
            (5, "2024-02-29 01:02:03"),
        ]);
        let review = preview(&path, first.into(), Some(&read(&path).unwrap())).unwrap();
        assert!(review.summary.labels().contains(&"Author"));
        review.save(None).unwrap();
        let info = read(&path).unwrap();
        let fields = info.editable.as_ref().unwrap();
        assert_eq!(fields.title, "Deniz & gökyüzü");
        assert_eq!(fields.taken, "2024-02-29 01:02:03", "{format:?}");
        assert!(date_taken(&path).is_some());
        let second = edit(&[(2, ""), (5, "2026-11-03 04:05:06")]);
        preview(&path, second.into(), Some(&info))
            .unwrap()
            .save(None)
            .unwrap();
        let next = read(&path).unwrap().editable.unwrap();
        assert_eq!(next.title, fields.title);
        assert!(next.author.is_empty());
        assert_eq!(next.taken, "2026-11-03 04:05:06");
        preview(&path, edit(&[(5, "")]).into(), None)
            .unwrap()
            .save(None)
            .unwrap();
        assert!(date_taken(&path).is_none());
        let cleaned = transform(&fs::read(&path).unwrap(), &CLEAR).unwrap().0;
        assert_eq!(
            image::load_from_memory(&cleaned).unwrap().to_rgb8(),
            image::load_from_memory(&original).unwrap().to_rgb8()
        );
        if format != ImageFormat::WebP {
            assert_eq!(cleaned, original);
        } else {
            assert_eq!(cleaned[20] & 0x2c, 0);
            assert!(contains(&cleaned, &original[12..]));
        }
    }
}

#[test]
fn date_validation_and_xmp_synchronisation() {
    for bad in [
        "2025-02-29 12:00:00",
        "2026-12-01",
        "123",
        "0000-01-01 00:00:00",
        "2026-12-01 25:00:00",
        "2026-12-01 12:01:60",
    ] {
        assert!(edit(&[(5, bad)]).validate().is_err());
    }
    let result = transform(&jpeg(false), &edit(&[(5, "2026-12-01 11:21:35")]))
        .unwrap()
        .0;
    assert!(contains(&result, b"2026:12:01 11:21:35"));
    assert!(contains(&result, b"2026-12-01T11:21:35"));
    assert!(!contains(&result, b"2024"));
    let cleared = transform(&result, &edit(&[(5, "")])).unwrap().0;
    assert!(!contains(&cleared, b"2026"));
    assert!(contains(&cleared, b"private artist"));
}

#[test]
fn png_keeps_unrelated_text_and_refuses_invalid_crc() {
    let src = photo(ImageFormat::Png);
    let mut bytes = src[..33].to_vec();
    rewrite::png_chunk(&mut bytes, b"tEXt", b"GPSLongitude\0private");
    rewrite::png_chunk(&mut bytes, b"tEXt", b"Author\0Mert");
    bytes.extend(&src[33..]);
    let result = transform(&bytes, &Change::Location).unwrap().0;
    assert!(contains(&result, b"Mert") && !contains(&result, b"private"));
    assert_eq!(transform(&result, &CLEAR).unwrap().0, src);
    bytes[45] ^= 1;
    assert!(transform(&bytes, &CLEAR).is_err());
}

#[test]
fn copy_conflicts_and_stale_work_are_safe() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.jpg");
    let original = jpeg(true);
    fs::write(&path, &original).unwrap();
    let old = read(&path).unwrap();
    let review = preview(&path, CLEAR.into(), Some(&old)).unwrap();
    let one = review.save(Some(dir.path())).unwrap();
    let two = review.save(Some(dir.path())).unwrap();
    assert_ne!(one, two);
    assert_eq!(fs::read(one).unwrap(), photo(ImageFormat::Jpeg));
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::write(&path, b"replaced").unwrap();
    assert!(review.save(None).is_err());
    assert!(review.save(Some(dir.path())).is_err());
    assert!(preview(&path, CLEAR.into(), Some(&old)).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"replaced");
}

#[test]
fn truncated_files_and_unsupported_payloads_are_rejected() {
    for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
        let src = photo(format);
        for i in 0..src.len() {
            assert!(transform(&src[..i], &CLEAR).is_err(), "{format:?} {i}");
        }
    }
    let mut src = jpeg(true);
    src.extend(b"second image");
    assert!(transform(&src, &CLEAR).is_err());
    assert!(transform(b"unsupported", &CLEAR).is_err());
}

#[test]
fn read_only_original_can_be_cleaned_to_a_copy_and_geotag_is_visible() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("trip.jpg");
    let bytes = jpeg(false);
    fs::write(&path, &bytes).unwrap();
    let original = fs::metadata(&path).unwrap().permissions();
    let mut protected = original.clone();
    protected.set_readonly(true);
    fs::set_permissions(&path, protected).unwrap();
    let info = read(&path).unwrap();
    assert!(
        info.details
            .iter()
            .any(|(key, value)| key == "Location" && value == "GPS")
    );
    let p = preview(&path, Change::Location.into(), Some(&info)).unwrap();
    assert!(!p.writable);
    assert!(p.save(None).is_err());
    let copy = p.save(Some(dir.path())).unwrap();
    assert!(
        !read(&copy)
            .unwrap()
            .details
            .iter()
            .any(|(key, _)| key == "Location")
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::set_permissions(&path, original).unwrap();
}

#[test]
fn unsupported_files_are_never_replaced_or_expanded_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.png");
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_EDIT_FILE_BYTES + 1)
        .unwrap();
    assert_eq!(preview(&path, CLEAR.into(), None).unwrap_err(), LIMIT);
    assert!(preview(dir.path(), CLEAR.into(), None).is_err());
    let mut jpeg = photo(ImageFormat::Jpeg);
    jpeg.splice(2..2, *b"\xff\xe2\0\x06MPF\0");
    assert!(transform(&jpeg, &CLEAR).is_err());
    let clean = photo(ImageFormat::Jpeg);
    fs::write(&path, &clean).unwrap();
    let p = preview(&path, Change::Location.into(), None).unwrap();
    assert!(!p.summary.changed());
    assert!(p.save(Some(dir.path())).is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn location_edits_compressed_png_xmp_and_webp_without_losing_other_fields() {
    use flate2::{Compression, write::ZlibEncoder};
    let packet=br#"<info xmlns:k="urn:keys" k:GPSLongitude="secret" k:Allocation="preserved"><k:LocationCreated>secret</k:LocationCreated><k:Title>unchanged</k:Title></info>"#;
    let png = photo(ImageFormat::Png);
    let mut encoded = ZlibEncoder::new(Vec::new(), Compression::default());
    encoded.write_all(packet).unwrap();
    let mut value = container::PNG_XMP.to_vec();
    value.extend([1, 0, 0, 0]);
    value.extend(encoded.finish().unwrap());
    let mut png_tagged = png[..33].to_vec();
    rewrite::png_chunk(&mut png_tagged, b"iTXt", &value);
    png_tagged.extend(&png[33..]);
    let webp = photo(ImageFormat::WebP);
    let mut webp_tagged = Vec::new();
    Format::Webp
        .rewrite(
            &webp,
            &Format::Webp.inspect(&webp).unwrap(),
            packet,
            &mut webp_tagged,
        )
        .unwrap();
    for (source, tagged, format) in [
        (png, png_tagged, Format::Png),
        (webp, webp_tagged, Format::Webp),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo");
        fs::write(&path, &tagged).unwrap();
        assert_eq!(
            crate::metadata::keyword_location(&path),
            Some((String::new(), true))
        );
        assert!(
            read(&path)
                .unwrap()
                .details
                .contains(&("Location".into(), "GPS".into()))
        );
        let (updated, report) = transform(&tagged, &Change::Location).unwrap();
        fs::write(&path, &updated).unwrap();
        assert_eq!(
            crate::metadata::keyword_location(&path),
            Some((String::new(), false))
        );
        assert_eq!(report.labels(), ["Location"]);
        let xmp = format.inspect(&updated).unwrap().packet.unwrap();
        assert!(contains(&xmp, b"preserved") && contains(&xmp, b"unchanged"));
        assert!(!contains(&xmp, b"secret"));
        assert_eq!(
            image::load_from_memory(&updated).unwrap().to_rgb8(),
            image::load_from_memory(&source).unwrap().to_rgb8()
        );
    }
}

fn field<'a>(review: &'a Preview, key: &str) -> &'a Field {
    review
        .fields
        .as_ref()
        .unwrap()
        .iter()
        .find(|f| f.label == key)
        .unwrap()
}

#[test]
fn compare_readback_matches_properties_for_edit_clear_and_cleaning() {
    use crate::metadata::keyword_location;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sunset.jpg");
    let (photo, _) = transform(
        &jpeg(true),
        &edit(&[(0, "Sunset"), (2, "María"), (4, "sun, sea")]),
    )
    .unwrap();
    fs::write(&path, &photo).unwrap();
    let (keywords, gps) = keyword_location(&path).unwrap();
    assert!(gps);
    assert_eq!(keywords, "sun, sea, beach");
    let review = preview(
        &path,
        edit(&[(0, "Sunset & sky 🌅"), (2, ""), (4, "blue,  sea, sky")]).into(),
        None,
    )
    .unwrap();
    assert_eq!(
        field(&review, "Author").before,
        Some(Value::Text("María".into()))
    );
    assert_eq!(field(&review, "Author").after, None);
    assert_eq!(
        field(&review, "Title").before,
        Some(Value::Text("Sunset".into()))
    );
    assert_eq!(
        field(&review, "Title").after,
        Some(Value::Text("Sunset & sky 🌅".into()))
    );
    assert!(!field(&review, "Camera model").changed());
    assert!(
        review
            .fields
            .as_ref()
            .unwrap()
            .iter()
            .any(|f| f.label == "Keywords"
                && f.source == "IPTC"
                && !f.changed()
                && f.after == Some(Value::Text("beach".into())))
    );
    assert_eq!(fs::read(&path).unwrap(), photo);
    let copy = review.save(Some(dir.path())).unwrap();
    let viewer = read(&copy).unwrap().editable.unwrap();
    assert_eq!(
        field(&review, "Keywords").after,
        Some(Value::Text(viewer.keywords))
    );
    assert_eq!(
        field(&review, "Title").after,
        Some(Value::Text(viewer.title))
    );

    for change in [Change::Location, Change::Personal, CLEAR] {
        let review = preview(&path, change.clone().into(), None).unwrap();
        let location = field(&review, "Location");
        assert_eq!(location.before, Some(Value::Text("GPS".into())));
        assert_eq!(location.after, None);
        assert_eq!(field(&review, "Author").changed(), change.strip());
        assert_eq!(
            field(&review, "Orientation").changed(),
            change.drop_profile()
        );
        assert_eq!(
            field(&review, "ICC profile").changed(),
            change.drop_profile()
        );
        assert_eq!(
            field(&review, "Camera model").changed(),
            change.drop_profile()
        );
        let text = format!("{:?}", review.fields);
        for hidden in ["secret", "gps-coordinate", "NewYork", "MakerNote"] {
            assert!(!text.contains(hidden), "{hidden}");
        }
        let copy = review.save(Some(dir.path())).unwrap();
        let (keywords, gps) = keyword_location(&copy).unwrap();
        assert!(!gps);
        assert_eq!(
            keywords,
            if change.strip() {
                ""
            } else {
                "sun, sea, beach"
            }
        );
    }
    assert_eq!(fs::read(&path).unwrap(), photo);
}

#[test]
fn relative_shifts_roundtrip_exif_xmp_and_preserve_unrelated_bytes() {
    for little in [false, true] {
        let photo = jpeg(little);
        let (earlier, report) = transform(&photo, &Change::Shift(-3724)).unwrap();
        assert_eq!(report.labels(), ["Date taken"]);
        assert!(contains(&earlier, b"2024:02:28 23:59:59"));
        assert!(contains(&earlier, b"2024-02-28T23:59:59"));
        assert_eq!(transform(&earlier, &Change::Shift(3724)).unwrap().0, photo);
    }
    let packet = br#"<info DateTimeOriginal="2024-12-31T23:59:59.186+05:45">
        <CreateDate>2024-12-31T23:59:58Z</CreateDate>
        <DateCreated>2024-12-31T23:59:57-0230</DateCreated></info>"#;
    let later = packets::xml(packet, &Change::Shift(3), &mut Summary::default()).unwrap();
    for expected in [
        "2025-01-01T00:00:02.186+05:45",
        "2025-01-01T00:00:01Z",
        "2025-01-01T00:00:00-0230",
    ] {
        assert!(contains(&later, expected.as_bytes()));
    }
    assert_eq!(
        packets::xml(&later, &Change::Shift(-3), &mut Summary::default()).unwrap(),
        packet
    );
    for bad in [
        "2025-02-29T00:00:00",
        "2024-01-02",
        "2023-01-02T23:59:60Z",
        "9999-12-31T23:59:59Z",
        "2026-03-04T12:13:14+28:00",
        "2026-03-04T12:13:14.em",
    ] {
        let packet = format!("<info DateTimeOriginal='{bad}'/>");
        assert!(
            packets::xml(
                packet.as_bytes(),
                &Change::Shift(1),
                &mut Summary::default()
            )
            .is_err(),
            "{bad}"
        );
    }
}

#[test]
fn shifted_dates_and_browse_keywords_match_in_all_editable_formats() {
    let dir = tempfile::tempdir().unwrap();
    for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
        let path = dir.path().join(format!("test.{format:?}"));
        let src = photo(format);
        fs::write(&path, &src).unwrap();
        let shift = Change::Shift(86400);
        let missing = preview(&path, shift.clone().into(), None).unwrap();
        assert!(!missing.summary.changed());
        assert!(missing.save(None).is_err());
        assert!(preview(&path, Change::Shift(0).into(), None).is_err());
        let (dated, _) =
            transform(&src, &edit(&[(5, "2024-02-28 12:00:00"), (4, "Flora, 花")])).unwrap();
        fs::write(&path, &dated).unwrap();
        let p = preview(&path, shift.into(), Some(&read(&path).unwrap())).unwrap();
        assert_eq!(
            field(&p, "Date taken").after,
            Some(Value::Text("2024-02-29 12:00:00".into()))
        );
        p.save(None).unwrap();
        assert_eq!(
            crate::metadata::keyword_location(&path),
            Some(("Flora, 花".into(), false))
        );
        assert_eq!(
            read(&path).unwrap().editable.unwrap().taken,
            "2024-02-29 12:00:00"
        );
        let reverted = transform(&fs::read(&path).unwrap(), &Change::Shift(-86400))
            .unwrap()
            .0;
        assert_eq!(reverted, dated);
    }
}

#[test]
fn xmp_only_camera_clock_matches_sort_filter_properties_and_review() {
    let dir = tempfile::tempdir().unwrap();
    let packet = br#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
      <rdf:Description xmlns:e="http://ns.adobe.com/exif/1.0/" e:CreateDate="2026-12-31T00:01:00">
        <e:DateTimeOriginal>2024-12-31T23:59:59.001-05:00</e:DateTimeOriginal>
      </rdf:Description></rdf:RDF>"#;
    for (format, codec) in [
        (ImageFormat::Jpeg, Format::Jpeg),
        (ImageFormat::Png, Format::Png),
        (ImageFormat::WebP, Format::Webp),
    ] {
        let path = dir.path().join(format!("capture.{format:?}"));
        let image = photo(format);
        let mut data = Vec::new();
        codec
            .rewrite(&image, &codec.inspect(&image).unwrap(), packet, &mut data)
            .unwrap();
        fs::write(&path, data).unwrap();
        let before = read(&path).unwrap();
        assert_eq!(
            before.editable.as_ref().unwrap().taken,
            "2024-12-31 23:59:59"
        );
        assert_eq!(
            date_taken(&path).unwrap().to_string(),
            "2024-12-31 23:59:59"
        );
        let p = preview(&path, Change::Shift(1).into(), Some(&before)).unwrap();
        let clock = field(&p, "Date taken");
        assert_eq!(clock.source, "XMP");
        assert_eq!(
            clock.after,
            Some(Value::Text("2025-01-01 00:00:00.001-05:00".into()))
        );
        p.save(None).unwrap();
        let expected = ("Date taken".into(), "2025:01:01 00:00:00".into());
        assert!(read(&path).unwrap().details.contains(&expected));
        assert!(
            crate::metadata::capture_tags(&path)
                .unwrap()
                .contains(&expected)
        );
        assert_eq!(
            date_taken(&path).unwrap().to_string(),
            "2025-01-01 00:00:00"
        );
    }
    let photo = jpeg(true);
    let mut data = Vec::new();
    Format::Jpeg
        .rewrite(
            &photo,
            &Format::Jpeg.inspect(&photo).unwrap(),
            packet,
            &mut data,
        )
        .unwrap();
    let path = dir.path().join("camera.jpg");
    fs::write(&path, data).unwrap();
    assert_eq!(
        date_taken(&path).unwrap().to_string(),
        "2024-02-29 01:02:03"
    );
    assert_eq!(
        read(&path).unwrap().editable.unwrap().taken,
        "2024-02-29 01:02:03"
    );
}

#[test]
fn capture_shift_only_updates_the_primary_photo_and_previews_all_of_its_dates() {
    let packet = br#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:e="http://ns.adobe.com/exif/1.0/">
        <rdf:Description rdf:about="thumbnail" e:DateTimeOriginal="2000-01-01T00:00:00"/>
        <rdf:Description rdf:about="" e:CreateDate="2025-01-01T00:10:00">
          <e:DateTimeOriginal>2025-01-01T00:00:00</e:DateTimeOriginal>
          <e:History><e:CreateDate>1980-01-01T01:20:00</e:CreateDate></e:History>
        </rdf:Description>
        <rdf:Description rdf:about="" e:DateCreated="2025-01-01T00:05:00"/>
    </rdf:RDF>"#;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("multi.jpg");
    let image = photo(ImageFormat::Jpeg);
    let mut data = Vec::new();
    Format::Jpeg
        .rewrite(
            &image,
            &Format::Jpeg.inspect(&image).unwrap(),
            packet,
            &mut data,
        )
        .unwrap();
    fs::write(&path, data).unwrap();
    let p = preview(&path, Change::Shift(-60).into(), None).unwrap();
    let times = p
        .fields
        .as_ref()
        .unwrap()
        .iter()
        .filter(|f| f.label == "Date taken")
        .collect::<Vec<_>>();
    assert_eq!(times.len(), 3);
    for (field, end) in times.into_iter().zip([
        "2024-12-31 23:59:00",
        "2025-01-01 00:04:00",
        "2025-01-01 00:09:00",
    ]) {
        assert_eq!(field.after, Some(Value::Text(end.into())));
    }
    p.save(None).unwrap();
    let saved = fs::read(&path).unwrap();
    assert!(contains(&saved, b"2000-01-01T00:00:00"));
    assert!(contains(&saved, b"1980-01-01T01:20:00"));
    assert_eq!(
        date_taken(&path).unwrap().to_string(),
        "2024-12-31 23:59:00"
    );
}

#[test]
fn malformed_and_duplicate_packets_never_look_like_empty_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ambiguous.jpg");
    let source = photo(ImageFormat::Jpeg);
    let tag: &[u8] = br#"<info CreateDate="2025-02-01T00:00:00"/>"#;
    let conflict: &[u8] = br#"<info CreateDate="2025-02-01T00:00:00"><CreateDate>2000-01-01T00:00:00</CreateDate></info>"#;
    let subjects: &[u8] = br#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
        <rdf:Description rdf:about="a" CreateDate="2000-01-01T00:00:00"/>
        <rdf:Description rdf:about="b" CreateDate="2025-02-01T00:00:00"/>
        </rdf:RDF>"#;
    for packets in [
        vec![tag, tag],
        vec![conflict],
        vec![subjects],
        vec![b"<broken" as &[u8]],
    ] {
        let mut data = source[..2].to_vec();
        for packet in packets {
            rewrite::jpeg_segment(&mut data, 0xe1, container::JPEG_XMP, packet).unwrap();
        }
        data.extend(&source[2..]);
        fs::write(&path, &data).unwrap();
        assert!(preview(&path, Change::Shift(1).into(), None).is_err());
        let clean = preview(&path, CLEAR.into(), None).unwrap();
        assert!(clean.fields.is_none());
        assert!(clean.summary.labels().contains(&"XMP"));
        assert_eq!(
            fs::read(clean.save(Some(dir.path())).unwrap()).unwrap(),
            source
        );
        assert_eq!(fs::read(&path).unwrap(), data);
    }
}

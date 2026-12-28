//! Bounded header-only reads for folder filters and metadata comparisons.
//! In particular, PNG XMP can come after the image data. Seek past it rather
//! than loading every image in a folder or stopping at the first pixel block.
use super::{
    container::{self, Format, JPEG_XMP, MAX_XMP_BYTES, PNG_XMP},
    exif_details,
    fields::Sources,
    iptc,
    privacy::{packets, rewrite::density},
    xmp,
};
use image::ImageDecoder;
use std::io::{BufReader, Read, Seek};

mod isobmff;
#[derive(Default)]
pub(super) struct Headers {
    pub details: Vec<(String, String)>,
    pub keywords: String,
    pub iptc_keywords: String,
    pub inconsistent: bool,
    pub gps: bool,
    pub location: bool,
    pub profile: bool,
    pub preview: bool,
    pub xmp_times: Vec<String>,
    pub iptc_taken: Option<String>,
    pub xmp: bool,
    pub exif: bool,
    // Full editable values (including coordinates) are never collected
    // by a folder scan or the general metadata privacy report.
    editor: Option<Sources>,
}

impl Headers {
    fn exif(&mut self, data: &[u8]) {
        self.exif = true;
        self.preview |= super::privacy::tiff::has_preview(data);
        if let Some(s) = &mut self.editor {
            match super::privacy::tiff::sync::read(data) {
                Ok(v) => s.exif = v,
                Err(_) => self.inconsistent = true,
            }
            return;
        }
        let tags = exif_details(data);
        self.gps |= tags.iter().any(|(name, _)| name == "Location");
        self.details.extend(tags);
    }

    fn xmp(&mut self, packet: &[u8]) {
        self.xmp = true;
        if let Some(s) = &mut self.editor {
            match xmp::sync::read(packet) {
                Ok(v) => s.xmp = v,
                Err(_) => self.inconsistent = true,
            }
            return;
        }
        let Ok(text) = std::str::from_utf8(packet) else {
            self.inconsistent = true;
            return;
        };
        let Ok(doc) = roxmltree::Document::parse(text.trim_end_matches('\0')) else {
            self.inconsistent = true;
            return;
        };
        if let Ok(fields) = xmp::read_document(&doc) {
            super::append_xmp_details(&mut self.details, &fields);
            self.keywords = fields.keywords;
        }
        match xmp::capture_values(&doc) {
            Ok(values) => self.xmp_times = values,
            Err(_) => self.inconsistent = true,
        }
        let (gps, location) = xmp::location_flags(&doc);
        self.gps |= gps;
        self.location |= location;
    }
}

fn block(file: &mut impl Read, len: usize) -> Option<Vec<u8>> {
    if len > MAX_XMP_BYTES {
        return None;
    }
    let mut bytes = vec![0; len];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

pub(super) fn inspect(file: impl Read + Seek) -> Option<Headers> {
    scan(file, None)
}

pub(super) fn sources(data: &[u8]) -> Result<Sources, String> {
    scan(std::io::Cursor::new(data), Some(Sources::default()))
        .filter(|info| !info.inconsistent)
        .and_then(|info| info.editor)
        .ok_or_else(|| "This metadata layout cannot be changed safely.".into())
}

fn scan(mut file: impl Read + Seek, editor: Option<Sources>) -> Option<Headers> {
    let mut info = Headers {
        editor,
        ..Default::default()
    };
    let mut photoshop = false;
    let mut app13_budget = MAX_XMP_BYTES;
    let mut signature = [0; 12];
    file.read_exact(&mut signature).ok()?;
    if &signature[4..8] == b"ftyp" {
        if let Some(data) = isobmff::exif(&mut file) {
            info.exif(&data);
        }
        return Some(info);
    }
    // Most RAW containers start with a TIFF header. The GPS pointer in
    // IFD0 can be read even if the decoder does not support the sensor.
    if matches!(&signature[..4], b"II*\0" | b"MM\0*") {
        file.rewind().ok()?;
        let mut data = Vec::new();
        file.by_ref()
            .take(MAX_XMP_BYTES as u64)
            .read_to_end(&mut data)
            .ok()?;
        info.exif(&data);
        if info.gps {
            return Some(info);
        }
    }
    let Some(kind) = Format::detect(&signature) else {
        file.rewind().ok()?;
        let mut reader = image::ImageReader::new(BufReader::new(file))
            .with_guessed_format()
            .ok()?;
        if !matches!(
            reader.format(),
            Some(image::ImageFormat::Tiff | image::ImageFormat::Gif)
        ) {
            return None;
        }
        reader.limits(crate::decode::decoder_limits());
        let Ok(mut decoder) = reader.into_decoder() else {
            return info.exif.then_some(info);
        };
        if let Some(exif) = decoder.exif_metadata().ok()? {
            info.exif(&exif);
        }
        if let Some(xmp) = decoder.xmp_metadata().ok()?
            && xmp.len() <= MAX_XMP_BYTES
        {
            info.xmp(&xmp);
        }
        return Some(info);
    };
    let mut remaining = match kind {
        Format::Jpeg => {
            file.seek_relative(-10).ok()?;
            0
        }
        Format::Png => {
            file.seek_relative(-4).ok()?;
            0
        }
        Format::Webp => {
            u32::from_le_bytes(signature[4..8].try_into().ok()?).checked_sub(4)? as usize
        }
    };
    for _ in 0..65536 {
        match kind {
            Format::Jpeg => {
                let mut marker = [0; 2];
                file.read_exact(&mut marker).ok()?;
                if marker[0] != 255 {
                    return None;
                }
                while marker[1] == 255 {
                    file.read_exact(&mut marker[1..]).ok()?;
                }
                if marker[1] == 0xda {
                    return Some(info);
                }
                if marker[1] == 1 {
                    continue;
                }
                let mut size = [0; 2];
                file.read_exact(&mut size).ok()?;
                let len = usize::from(u16::from_be_bytes(size)).checked_sub(2)?;
                if marker[1] == 0xe0
                    && let Some(s) = &mut info.editor
                {
                    let bytes = block(&mut file, len)?;
                    if let Some(value) = density::read_jfif(&bytes) {
                        s.density = Some(("JFIF", value));
                    }
                } else if marker[1] == 0xed {
                    if len <= app13_budget {
                        app13_budget -= len;
                        let bytes = block(&mut file, len)?;
                        if let Some(s) = &mut info.editor {
                            if bytes.starts_with(b"Photoshop 3.0\0") {
                                if photoshop {
                                    return None;
                                }
                                photoshop = true;
                                s.iptc = iptc::sync::read(&bytes).ok()?;
                            }
                        } else if iptc::append(&bytes, &mut info.iptc_keywords).is_none() {
                            info.inconsistent = true;
                        } else if info.iptc_taken.is_none() {
                            info.iptc_taken = iptc::sync::capture_time(&bytes)
                                .ok()
                                .flatten()
                                .map(|t| t.to_string());
                        }
                    } else {
                        info.inconsistent = true;
                        file.seek_relative(len as i64).ok()?;
                    }
                } else if matches!(marker[1], 0xe1 | 0xe2) {
                    let bytes = block(&mut file, len)?;
                    if marker[1] == 0xe2 {
                        info.profile |= bytes.starts_with(b"ICC_PROFILE\0");
                    } else if let Some(data) = bytes.strip_prefix(b"Exif\0\0") {
                        if info.exif {
                            return None;
                        }
                        info.exif(data);
                    } else if let Some(packet) = bytes.strip_prefix(JPEG_XMP) {
                        if info.xmp {
                            return None;
                        }
                        info.xmp(packet);
                    }
                } else {
                    file.seek_relative(len as i64).ok()?;
                }
            }
            Format::Png => {
                let mut header = [0; 8];
                file.read_exact(&mut header).ok()?;
                let len = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
                let tag = &header[4..];
                match tag {
                    b"IEND" => return Some(info),
                    b"eXIf" | b"iTXt" | b"tEXt" | b"zTXt" | b"pHYs" if len <= MAX_XMP_BYTES => {
                        let bytes = block(&mut file, len)?;
                        let mut checksum = [0; 4];
                        file.read_exact(&mut checksum).ok()?;
                        let mut hash = crc32fast::Hasher::new();
                        hash.update(tag);
                        hash.update(&bytes);
                        if hash.finalize().to_be_bytes() != checksum {
                            return None;
                        }
                        if tag == b"pHYs" {
                            if let Some(s) = &mut info.editor
                                && let Some(value) = density::read_phys(&bytes)
                            {
                                s.density = Some(("pHYs", value));
                            }
                        } else if tag == b"eXIf" {
                            if info.exif {
                                return None;
                            }
                            info.exif(&bytes);
                        } else if tag == b"iTXt"
                            && let Some(text) = bytes.strip_prefix(PNG_XMP)
                        {
                            if info.xmp {
                                return None;
                            }
                            info.xmp(&container::png_packet(text).ok()?);
                        } else if let Some(name) = bytes.split(|v| *v == 0).next() {
                            info.location |= packets::location(&String::from_utf8_lossy(name));
                            info.gps |= name
                                .get(..3)
                                .is_some_and(|s| s.eq_ignore_ascii_case(b"gps"));
                        }
                    }
                    _ => {
                        info.profile |= tag == b"iCCP";
                        info.inconsistent |= matches!(tag, b"eXIf" | b"iTXt");
                        file.seek_relative(len as i64 + 4).ok()?;
                    }
                }
            }
            Format::Webp => {
                if remaining == 0 {
                    return Some(info);
                }
                let mut header = [0; 8];
                file.read_exact(&mut header).ok()?;
                let len = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
                remaining = remaining.checked_sub(8 + len + len % 2)?;
                match &header[..4] {
                    b"EXIF" if !info.exif => info.exif(&block(&mut file, len)?),
                    b"XMP " if !info.xmp => info.xmp(&block(&mut file, len)?),
                    b"EXIF" | b"XMP " => return None,
                    tag => {
                        info.profile |= tag == b"ICCP";
                        file.seek_relative(len as i64).ok()?;
                    }
                }
                if !len.is_multiple_of(2) {
                    file.seek_relative(1).ok()?;
                }
            }
        }
    }
    None
}

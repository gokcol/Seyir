//! Rewrite container metadata without running a pixel encoder. JPEG scan
//! payloads (including stuffed bytes and restart markers) are copied verbatim.
pub(in crate::metadata) mod density;

use super::{
    Change, Format, Summary, UNSAFE,
    container::{JPEG_EXTENDED_XMP, JPEG_XMP, PNG_XMP, WebpHeader},
    malformed, packets, tiff,
};
use crate::metadata::iptc;

pub(super) fn run(
    kind: Format,
    b: &[u8],
    change: &Change,
    report: &mut Summary,
) -> Result<Vec<u8>, String> {
    let mut job = Job {
        change,
        report,
        exif: false,
    };
    match kind {
        Format::Jpeg => job.jpeg(b),
        Format::Png => job.png(b),
        Format::Webp => job.webp(b),
    }
}

struct Job<'a> {
    change: &'a Change,
    report: &'a mut Summary,
    exif: bool,
}
impl Job<'_> {
    fn exif(&mut self, data: &[u8]) -> Result<Vec<u8>, String> {
        if self.exif
            && !matches!(
                self.change,
                Change::All {
                    orientation: false,
                    ..
                }
            )
        {
            return Err(UNSAFE.into());
        }
        self.exif = true;
        tiff::apply(data, self.change, self.report)
    }
    fn missing_exif(&mut self) -> Result<Option<Vec<u8>>, String> {
        if self.exif {
            return Ok(None);
        }
        let data = if let Change::Sync(edits) = self.change {
            tiff::sync::update(None, edits)?
        } else if let Some(date) = self.change.date().filter(|s| !s.is_empty()) {
            self.report.mark("Date taken");
            tiff::new_date(date)
        } else {
            return Ok(None);
        };
        self.exif = !data.is_empty();
        Ok(self.exif.then_some(data))
    }

    fn jpeg(&mut self, b: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(b.len());
        out.extend(&b[..2]);
        let mut cursor = 2;
        let mut scanned = false;
        let mut frame = false;
        let mut photoshop = false;
        let mut jfif_seen = false;
        let resolution = density::requested(self.change);
        loop {
            let start = cursor;
            if b.get(cursor) != Some(&0xff) {
                return Err(malformed());
            }
            while b.get(cursor) == Some(&0xff) {
                cursor += 1;
            }
            let marker = *b.get(cursor).ok_or_else(malformed)?;
            cursor += 1;
            match marker {
                0xd9 if scanned && frame => {
                    if b[cursor..].iter().any(|n| !matches!(n, 0 | 255)) {
                        return Err(UNSAFE.into());
                    }
                    out.extend(&b[start..]);
                    return Ok(out);
                }
                0 | 0xd0..=0xd9 => return Err(malformed()),
                1 => {
                    out.extend(&b[start..cursor]);
                    continue;
                }
                _ => {}
            }
            let len = u16::from_be_bytes(
                b.get(cursor..cursor + 2)
                    .ok_or_else(malformed)?
                    .try_into()
                    .unwrap(),
            ) as usize;
            if len < 2 {
                return Err(malformed());
            }
            let end = cursor + len;
            let value = b.get(cursor + 2..end).ok_or_else(malformed)?;
            cursor = end;
            if marker == 0xda {
                if !frame || len < 8 {
                    return Err(malformed());
                }
                if !scanned
                    && !photoshop
                    && let Change::Sync(edits) = self.change
                {
                    let new = iptc::sync::update(None, edits)?;
                    if !new.is_empty() {
                        jpeg_segment(&mut out, 0xed, b"", &new)?;
                    }
                }
                if let Some(data) = self.missing_exif()? {
                    jpeg_segment(&mut out, 0xe1, b"Exif\0\0", &data)?;
                }
                scanned = true;
                loop {
                    let at = cursor
                        + b[cursor..]
                            .iter()
                            .position(|&v| v == 255)
                            .ok_or_else(malformed)?;
                    cursor = at + 1;
                    while b.get(cursor) == Some(&255) {
                        cursor += 1;
                    }
                    match b.get(cursor) {
                        Some(0 | 0xd0..=0xd7) => cursor += 1,
                        Some(_) => {
                            cursor = at;
                            break;
                        }
                        None => return Err(malformed()),
                    }
                }
                out.extend(&b[start..cursor]);
                continue;
            }
            if matches!(marker,0xc0..=0xc3|0xc5..=0xc7|0xc9..=0xcb|0xcd..=0xcf) {
                frame = true;
            }
            if matches!(marker, 0xe1 | 0xe2) && value.starts_with(b"MPF\0") {
                return Err(UNSAFE.into());
            }
            let strip = self.change.strip();
            match marker {
                0xe1 if value.starts_with(b"Exif\0\0") => {
                    let new = self.exif(&value[6..])?;
                    if !new.is_empty() {
                        jpeg_segment(&mut out, marker, b"Exif\0\0", &new)?;
                    }
                }
                0xe1 if value.starts_with(JPEG_XMP) => {
                    if scanned
                        && matches!(
                            self.change,
                            Change::Edit(_) | Change::Sync(_) | Change::Shift(_)
                        )
                    {
                        return Err(UNSAFE.into());
                    }
                    let new = packets::xml(&value[JPEG_XMP.len()..], self.change, self.report)?;
                    if !new.is_empty() {
                        jpeg_segment(&mut out, marker, JPEG_XMP, &new)?;
                    }
                }
                0xe1 if value.starts_with(JPEG_EXTENDED_XMP) => {
                    if !strip {
                        return Err(UNSAFE.into());
                    }
                    self.report.mark("XMP");
                }
                0xe1 if matches!(self.change, Change::Location) => return Err(UNSAFE.into()),
                0xe2 if value.starts_with(b"ICC_PROFILE\0") => {
                    if self.change.drop_profile() {
                        self.report.mark("ICC profile");
                    } else {
                        out.extend(&b[start..end]);
                    }
                }
                0xed if value.starts_with(b"Photoshop 3.0\0")
                    && matches!(self.change, Change::Sync(_) | Change::Shift(_)) =>
                {
                    if photoshop || scanned {
                        return Err(UNSAFE.into());
                    }
                    photoshop = true;
                    let new = match self.change {
                        Change::Sync(edits) => iptc::sync::update(Some(value), edits)?,
                        Change::Shift(seconds) => {
                            let new = iptc::sync::shift(value, *seconds)?;
                            if new != value {
                                self.report.mark("Date taken");
                            }
                            new
                        }
                        _ => unreachable!(),
                    };
                    if !new.is_empty() {
                        jpeg_segment(&mut out, marker, b"", &new)?;
                    }
                }
                0xed if matches!(self.change, Change::Location) => {
                    let new = packets::photoshop(value, self.change, self.report)?;
                    if !new.is_empty() {
                        jpeg_segment(&mut out, marker, b"", &new)?;
                    }
                }
                0xe0 if value.starts_with(b"JFIF\0") && resolution.is_some() => {
                    if scanned || jfif_seen {
                        return Err(UNSAFE.into());
                    }
                    jfif_seen = true;
                    let new = density::edit_jfif(value, resolution.unwrap())?;
                    if new != value {
                        self.report.mark("Print resolution");
                    }
                    out.extend(&b[start..end - value.len()]);
                    out.extend(new);
                }
                0xe0 if strip && value.starts_with(b"JFIF\0") && value.len() >= 14 => {
                    // Keep the JFIF interpretation and density, omit its thumbnail.
                    if value.len() > 14 || value[12..14] != [0, 0] {
                        self.report.mark("Thumbnail");
                    }
                    jpeg_segment(&mut out, marker, &value[..12], &[0, 0])?;
                }
                0xee if value.starts_with(b"Adobe") && value.len() == 12 => {
                    out.extend(&b[start..end])
                }
                0xe0..=0xef | 0xfe if strip => {
                    self.report.mark(match marker {
                        0xed => "IPTC",
                        0xfe => "Comments",
                        _ => "Metadata",
                    });
                }
                _ => out.extend(&b[start..end]),
            }
        }
    }
    fn png(&mut self, b: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(b.len());
        out.extend_from_slice(&b[..8]);
        let mut pos = 8;
        let mut pixels = false;
        let mut has_header = false;
        let mut xmp_seen = false;
        let mut phys_seen = false;
        let resolution = density::requested(self.change);

        while pos < b.len() {
            let header = b.get(pos..pos + 8).ok_or_else(malformed)?;
            let len = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
            let tag = &header[4..8];
            let end = pos + 12 + len;
            let block = b.get(pos..end).ok_or_else(malformed)?;
            let value = &block[8..8 + len];
            if crc32fast::hash(&block[4..8 + len]).to_be_bytes() != block[8 + len..] {
                return Err(malformed());
            }
            if !has_header && tag != b"IHDR" {
                return Err(malformed());
            }
            let strip = self.change.strip();
            match tag {
                b"IHDR" if has_header || len != 13 => return Err(malformed()),
                b"IHDR" => {
                    has_header = true;
                    out.extend(block);
                }
                b"IDAT" => {
                    if !pixels
                        && !phys_seen
                        && let Some(target) = resolution
                        && let Some(data) = density::edit_phys(None, target)?
                    {
                        png_chunk(&mut out, b"pHYs", &data);
                        self.report.mark("Print resolution");
                    }
                    pixels = true;
                    out.extend(block);
                }
                b"pHYs" if resolution.is_some() => {
                    if pixels || phys_seen {
                        return Err(UNSAFE.into());
                    }
                    phys_seen = true;
                    let new = density::edit_phys(Some(value), resolution.unwrap())?;
                    if new.as_ref().map(|v| v.as_slice()) != Some(value) {
                        self.report.mark("Print resolution");
                    }
                    if let Some(data) = new {
                        png_chunk(&mut out, tag, &data);
                    }
                }
                b"IEND" => {
                    if !pixels || len != 0 || end != b.len() {
                        return Err(malformed());
                    }
                    if let Some(v) = self.missing_exif()? {
                        let mut chunk = Vec::new();
                        png_chunk(&mut chunk, b"eXIf", &v);
                        out.splice(33..33, chunk);
                    }
                    out.extend(block);
                    return Ok(out);
                }
                b"eXIf" => {
                    let new = self.exif(value)?;
                    if !new.is_empty() {
                        png_chunk(&mut out, tag, &new);
                    }
                }
                b"iTXt" if value.starts_with(PNG_XMP) => {
                    if strip {
                        self.report.mark("XMP");
                    } else {
                        if xmp_seen {
                            return Err(UNSAFE.into());
                        }
                        xmp_seen = true;
                        let packet = Format::Png.inspect(b)?.packet.ok_or(UNSAFE)?;
                        let new = packets::xml(&packet, self.change, self.report)?;
                        if new == packet {
                            out.extend(block);
                        } else {
                            let mut payload = PNG_XMP.to_vec();
                            payload.extend([0; 4]);
                            payload.extend(new);
                            png_chunk(&mut out, tag, &payload);
                        }
                    }
                }
                b"tEXt" | b"zTXt" | b"iTXt" => {
                    let name = String::from_utf8_lossy(
                        value.split(|v| *v == 0).next().unwrap_or_default(),
                    );
                    if strip {
                        self.report.mark("Comments");
                    } else if matches!(self.change, Change::Location) && packets::location(&name) {
                        self.report.mark("Location");
                    } else if matches!(self.change, Change::Location)
                        && (name.to_ascii_lowercase().contains("profile")
                            || name.eq_ignore_ascii_case("XML:com.adobe.xmp")
                            || name.eq_ignore_ascii_case("exif"))
                    {
                        return Err(UNSAFE.into());
                    } else {
                        out.extend(block);
                    }
                }
                b"iCCP" | b"sRGB" | b"gAMA" | b"cHRM" | b"cICP" | b"mDCV" | b"cLLI" => {
                    if self.change.drop_profile() {
                        self.report.mark("Color profile");
                    } else {
                        out.extend(block);
                    }
                }
                b"PLTE" | b"tRNS" | b"acTL" | b"fcTL" | b"fdAT" | b"sBIT" | b"bKGD" => {
                    out.extend(block)
                }
                _ if strip && tag[0].is_ascii_lowercase() => self.report.mark("Metadata"),
                _ => out.extend(block),
            }
            pos = end;
        }
        Err(malformed())
    }

    fn webp(&mut self, b: &[u8]) -> Result<Vec<u8>, String> {
        if b.len() != 8 + u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize {
            return Err(malformed());
        }
        let mut out = Vec::with_capacity(b.len());
        out.extend_from_slice(&b[..12]);
        let mut pos = 12;
        let mut pixels = false;
        let mut extended = false;
        let mut flags = 0u8;
        while pos < b.len() {
            let h = b.get(pos..pos + 8).ok_or_else(malformed)?;
            let tag = &h[..4];
            let len = u32::from_le_bytes(h[4..].try_into().unwrap()) as usize;
            let end = pos + 8 + len.next_multiple_of(2);
            let block = b.get(pos..end).ok_or_else(malformed)?;
            let value = &block[8..8 + len];
            match tag {
                b"VP8X" => {
                    if pos != 12 || len != 10 {
                        return Err(malformed());
                    }
                    extended = true;
                    out.extend(block);
                }
                b"VP8 " | b"VP8L" | b"ANMF" => {
                    if value.is_empty() {
                        return Err(malformed());
                    }
                    if tag == b"ANMF" {
                        check_frame(value)?;
                    }
                    pixels = true;
                    out.extend(block);
                }
                b"ALPH" | b"ANIM" => out.extend(block),
                b"EXIF" => {
                    let new = self.exif(value)?;
                    if !new.is_empty() {
                        flags |= 8;
                        webp_chunk(&mut out, tag, &new);
                    }
                }
                b"XMP " => {
                    let new = packets::xml(value, self.change, self.report)?;
                    if !new.is_empty() {
                        flags |= 4;
                        webp_chunk(&mut out, tag, &new);
                    }
                }
                b"ICCP" => {
                    if self.change.drop_profile() {
                        self.report.mark("ICC profile");
                    } else {
                        flags |= 0x20;
                        out.extend(block);
                    }
                }
                _ if self.change.strip() => self.report.mark("Metadata"),
                _ => out.extend(block),
            }
            pos = end;
        }
        if !pixels || (!extended && flags != 0) {
            return Err(malformed());
        }
        if let Some(date) = self.missing_exif()? {
            if !extended {
                let Some(WebpHeader::Add(header)) = Format::Webp.inspect(b)?.webp else {
                    return Err(malformed());
                };
                let mut h = Vec::new();
                webp_chunk(&mut h, b"VP8X", &header);
                out.splice(12..12, h);
                extended = true;
            }
            webp_chunk(&mut out, b"EXIF", &date);
            flags |= 8;
        }
        if extended {
            out[20] = (out[20] & !0x2c) | flags;
        }
        let len = out.len() - 8;
        out[4..8].copy_from_slice(&(len as u32).to_le_bytes());
        Ok(out)
    }
}
fn check_frame(value: &[u8]) -> Result<(), String> {
    let mut pos = 16;
    let mut pixels = false;
    while pos < value.len() {
        let h = value.get(pos..pos + 8).ok_or_else(malformed)?;
        if !matches!(&h[..4], b"ALPH" | b"VP8 " | b"VP8L") {
            return Err(UNSAFE.into());
        }
        pixels |= &h[..4] != b"ALPH";
        pos += 8 + (u32::from_le_bytes(h[4..].try_into().unwrap()) as usize).next_multiple_of(2);
    }
    if pos != value.len() || !pixels {
        return Err(malformed());
    }
    Ok(())
}
pub(super) fn jpeg_segment(
    out: &mut Vec<u8>,
    marker: u8,
    prefix: &[u8],
    bytes: &[u8],
) -> Result<(), String> {
    let n = u16::try_from(prefix.len() + bytes.len() + 2).map_err(|_| UNSAFE)?;
    out.extend([255, marker]);
    out.extend(n.to_be_bytes());
    out.extend(prefix);
    out.extend(bytes);
    Ok(())
}
pub(super) fn png_chunk(out: &mut Vec<u8>, tag: &[u8], bytes: &[u8]) {
    out.extend((bytes.len() as u32).to_be_bytes());
    let from = out.len();
    out.extend(tag);
    out.extend(bytes);
    out.extend(crc32fast::hash(&out[from..]).to_be_bytes());
}
pub(super) fn webp_chunk(out: &mut Vec<u8>, tag: &[u8], bytes: &[u8]) {
    out.extend(tag);
    out.extend((bytes.len() as u32).to_le_bytes());
    out.extend(bytes);
    if !bytes.len().is_multiple_of(2) {
        out.push(0);
    }
}

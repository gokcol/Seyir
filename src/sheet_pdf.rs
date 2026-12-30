//! Stream one A4 contact sheet at a time. User text is rendered by the same
//! font engine as PNG sheets and never interpolated into PDF commands.
use super::{AtomicBool, Ordering, PathBuf, egui, presets, tr};
use crate::viewer::collage::render::{Theme, title_image};
use std::io::{self, Seek, Write};

#[derive(Clone, Default)]
pub(super) struct Options {
    pub enabled: bool,
    dates: bool,
    header: String,
    footer: String,
}
impl Options {
    pub fn ui(&mut self, ui: &mut egui::Ui, pages: usize) {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.dates, tr("Date taken"));
            ui.separator();
            ui.weak(format!("{pages} × A4"));
        });
        for (name, value) in [("Header", &mut self.header), ("Footer", &mut self.footer)] {
            ui.label(tr(name));
            ui.add(
                egui::TextEdit::singleline(value)
                    .desired_width(f32::INFINITY)
                    .char_limit(64),
            );
        }
    }

    pub fn write(
        &self,
        file: &mut (impl Write + Seek),
        paths: &[PathBuf],
        names: bool,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let pages = paths.len().div_ceil(presets::PER_PAGE);
        if pages == 0 {
            return Err(tr("No images").into());
        }
        let mut pdf = Document {
            file,
            offsets: Vec::new(),
        };
        pdf.begin(pages).map_err(message)?;
        for (index, group) in paths.chunks(presets::PER_PAGE).enumerate() {
            let mut paper = presets::sheet_page(group, names, self.dates, cancel)?;
            let page = format!("{} / {}", index + 1, pages);
            for (value, x, y, w) in [
                (&self.header, 1240, 41, 2100),
                (&self.footer, 1120, 3410, 1920),
                (&page, 2220, 3410, 260),
            ] {
                if value.trim().is_empty() {
                    continue;
                }
                let text = title_image(value, Theme::White, [40, 51, 68])?;
                let line = image::DynamicImage::ImageRgba8(text)
                    .resize(w, 64, image::imageops::FilterType::Lanczos3)
                    .into_rgba8();
                image::imageops::overlay(&mut paper, &line, x - i64::from(line.width()) / 2, y);
            }
            let mut data = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 94)
                .encode_image(&image::DynamicImage::ImageRgba8(paper).into_rgb8())
                .map_err(|e| e.to_string())?;
            if cancel.load(Ordering::Relaxed) {
                return Err(tr("Cancel").into());
            }
            pdf.add(&data).map_err(message)?;
        }
        pdf.finish().map_err(message)
    }
}
fn message(e: io::Error) -> String {
    e.to_string()
}

struct Document<'a, W> {
    file: &'a mut W,
    offsets: Vec<u64>,
}
impl<W: Write + Seek> Document<'_, W> {
    fn object(&mut self) -> io::Result<()> {
        let offset = self.file.stream_position()?;
        if offset > 9_999_999_999 {
            return Err(io::Error::other("PDF size limit"));
        }
        self.offsets.push(offset);
        writeln!(self.file, "{} 0 obj", self.offsets.len())
    }
    fn begin(&mut self, pages: usize) -> io::Result<()> {
        self.file.write_all(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
        self.object()?;
        writeln!(self.file, "<< /Type /Catalog /Pages 2 0 R >>\nendobj")?;
        self.object()?;
        write!(self.file, "<< /Type /Pages /Count {pages} /Kids [")?;
        for i in 0..pages {
            write!(self.file, "{} 0 R ", 3 + 3 * i)?;
        }
        writeln!(self.file, "] >>\nendobj")
    }
    fn add(&mut self, jpeg: &[u8]) -> io::Result<()> {
        self.object()?;
        let contents = self.offsets.len() + 1;
        let image = contents + 1;
        writeln!(
            self.file,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595.28 841.89] /Resources << /XObject << /Sheet {image} 0 R >> >> /Contents {contents} 0 R >>\nendobj"
        )?;
        self.object()?;
        let ops = "q 595.28 0 0 841.89 0 0 cm /Sheet Do Q\n";
        writeln!(
            self.file,
            "<< /Length {} >>\nstream\n{ops}endstream\nendobj",
            ops.len()
        )?;
        self.object()?;
        writeln!(
            self.file,
            "<< /Type /XObject /Subtype /Image /Width 2480 /Height 3508 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream",
            jpeg.len()
        )?;
        self.file.write_all(jpeg)?;
        writeln!(self.file, "\nendstream\nendobj")
    }
    fn finish(self) -> io::Result<()> {
        let offset = self.file.stream_position()?;
        let size = self.offsets.len() + 1;
        writeln!(self.file, "xref\n0 {size}\n0000000000 65535 f ")?;
        for pos in self.offsets {
            writeln!(self.file, "{pos:010} 00000 n ")?;
        }
        writeln!(
            self.file,
            "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF"
        )
    }
}

#[test]
fn printable_contact_sheet_has_two_pages_and_valid_offsets() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Sample.png");
    image::RgbaImage::from_pixel(40, 30, image::Rgba([0, 90, 160, 255]))
        .save(&path)
        .unwrap();
    let opts = Options {
        enabled: true,
        header: "Spring & Summer".into(),
        footer: "Proof".into(),
        dates: true,
    };
    let mut bytes = io::Cursor::new(Vec::new());
    let paths = vec![path; 21];
    assert!(
        opts.write(&mut bytes, &paths, false, &AtomicBool::new(true))
            .is_err()
    );
    bytes.set_position(0);
    opts.write(&mut bytes, &paths, false, &AtomicBool::new(false))
        .unwrap();
    let data = bytes.into_inner();
    let txt = String::from_utf8_lossy(&data);
    assert!(txt.contains("/Count 2 /Kids [3 0 R 6 0 R "));
    let offset = txt
        .split("startxref\n")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let xref = std::str::from_utf8(&data[offset..]).unwrap();
    assert!(xref.starts_with("xref\n0 9\n"));
    for (i, line) in xref.lines().skip(3).take(8).enumerate() {
        let pos = line[..10].parse::<usize>().unwrap();
        assert!(data[pos..].starts_with(format!("{} 0 obj\n", i + 1).as_bytes()))
    }
    assert!(!txt.contains("Sample.png"));
}

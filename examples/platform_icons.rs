//! Rebuild the desktop and Store icons with cargo run --locked --example platform_icons.
use image::{
    ExtendedColorType::Rgba8,
    ImageEncoder,
    codecs::{
        ico::{IcoEncoder, IcoFrame},
        png::PngEncoder,
    },
    imageops::{FilterType, resize},
};
use std::{collections::BTreeMap, error::Error, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let mut master = image::open("assets/seyir-calico.png")?.into_rgba8();
    assert_eq!(master.width(), master.height());
    // Resample in premultiplied alpha so the transparent border doesn't add dark fringes.
    for p in master.pixels_mut() {
        let a = u16::from(p[3]);
        for c in &mut p.0[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    let mut png = BTreeMap::new();
    for size in [16, 24, 32, 40, 44, 48, 50, 64, 128, 150, 256, 512, 1024] {
        let mut icon = resize(&master, size, size, FilterType::Lanczos3);
        for p in icon.pixels_mut() {
            let a = u16::from(p[3]);
            if let Some(alpha) = std::num::NonZeroU16::new(a) {
                for c in &mut p.0[..3] {
                    *c = ((u16::from(*c) * 255 + a / 2) / alpha).min(255) as u8;
                }
            }
        }
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes).write_image(&icon, size, size, Rgba8)?;
        png.insert(size, bytes);
    }
    fs::write("assets/seyir.png", &png[&256])?;
    for (name, size) in [
        ("Square44x44Logo", 44),
        ("Square150x150Logo", 150),
        ("StoreLogo", 50),
    ] {
        fs::write(
            format!("packaging/windows/msix/Assets/{name}.png"),
            &png[&size],
        )?;
    }
    let frames = [16, 24, 32, 40, 48, 64, 128, 256]
        .into_iter()
        .map(|size| IcoFrame::with_encoded(png[&size].as_slice(), size, size, Rgba8))
        .collect::<Result<Vec<_>, _>>()?;
    let mut ico = Vec::new();
    IcoEncoder::new(&mut ico).encode_images(&frames)?;
    // Match the original resource's single color plane. image writes zero here.
    for entry in ico[6..]
        .as_chunks_mut::<16>()
        .0
        .iter_mut()
        .take(frames.len())
    {
        entry[4..6].copy_from_slice(&1_u16.to_le_bytes());
    }
    fs::write("packaging/windows/Seyir.ico", ico)?;

    // Let iconutil choose the native encoding for each resolution.
    let set = std::path::Path::new("target/Seyir.iconset");
    fs::create_dir_all(set)?;
    for size in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            fs::write(
                set.join(format!("icon_{size}x{size}{suffix}.png")),
                &png[&(size * scale)],
            )?;
        }
    }
    println!(
        "On macOS, finish with iconutil -c icns target/Seyir.iconset -o packaging/macos/Seyir.icns"
    );
    Ok(())
}

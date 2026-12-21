//! Perceptual candidates, never used as proof of identity or to delete a file.
use super::*;
use image::{RgbaImage, imageops};
struct Print {
    light: [i16; 64],
    rgb: [i16; 3],
    aspect: f32,
}
impl Print {
    fn from(pixels: &RgbaImage) -> Self {
        let aspect = pixels.width() as f32 / pixels.height() as f32;
        let small = imageops::resize(pixels, 8, 8, imageops::FilterType::Triangle);
        let mut rgb = [0i16; 3];
        let mut light = [0; 64];
        for (i, p) in small.pixels().enumerate() {
            for j in 0..3 {
                rgb[j] += i16::from(p[j]);
            }
            light[i] = (i16::from(p[0]) + 2 * i16::from(p[1]) + i16::from(p[2])) / 4;
        }
        let mean = light.iter().sum::<i16>() / 64;
        Self {
            aspect,
            light: light.map(|x| x - mean),
            rgb: rgb.map(|x| x / 64),
        }
    }
    fn similar(&self, other: &Self) -> bool {
        (self.aspect / other.aspect - 1.).abs() < 0.14
            && (0..3).all(|j| self.rgb[j].abs_diff(other.rgb[j]) <= 38)
            && (0..64)
                .map(|j| i32::from(self.light[j] - other.light[j]).pow(2))
                .sum::<i32>()
                < 64 * 17 * 17
    }
    fn bands(&self) -> [u8; 4] {
        std::array::from_fn(|b| {
            (0..8).fold(0, |key, k| {
                let i = (k * 4 + b) * 2;
                key | (u8::from(self.light[i] + self.light[i + 1] >= 0) << k)
            })
        })
    }
}
pub(super) fn scan_similar(folder: &Path, recursive: bool, p: &Progress) -> Result {
    let files = scan(folder, recursive, false, p)?.pop().unwrap_or_default();
    let mut groups = Groups::new();
    let mut prints = Vec::<Print>::new();
    let mut buckets = std::collections::HashMap::<(usize, u8), Vec<usize>>::new();
    for path in files {
        p.check()?;
        let Ok(px) = decode::thumbnail(&path, 96) else {
            p.skip();
            continue;
        };
        let item = Print::from(&px);
        let keys = item.bands();
        // Cap each lookup so a large set of flat graphics stays linear in size.
        let same = keys
            .iter()
            .enumerate()
            .flat_map(|(b, k)| buckets.get(&(b, *k)).into_iter().flatten().rev().take(96))
            .find(|&&i| item.similar(&prints[i]))
            .copied();
        if let Some(i) = same {
            groups[i].push(path);
        } else {
            for (b, k) in keys.into_iter().enumerate() {
                buckets.entry((b, k)).or_default().push(groups.len());
            }
            groups.push(vec![path]);
            prints.push(item);
        }
    }
    groups.retain(|group| group.len() > 1);
    Ok(groups)
}
#[test]
fn separates_resized_photos_from_different_colours() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, side, color) in [("a", 50, 10), ("b", 26, 12), ("c", 30, 170)] {
        RgbaImage::from_fn(side, side, |x, y| {
            image::Rgba([color, (x * 200 / side) as u8, (y * 200 / side) as u8, 255])
        })
        .save(tmp.path().join(format!("{name}.png")))
        .unwrap();
    }
    let groups = scan_similar(tmp.path(), false, &Progress::default()).unwrap();
    assert_eq!(
        groups,
        vec![vec![tmp.path().join("a.png"), tmp.path().join("b.png")]]
    );
}

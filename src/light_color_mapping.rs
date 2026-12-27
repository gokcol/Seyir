//! Manual tone maps for the shared 256-entry Light & Color lookup table.
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Levels {
    pub(super) black: u8,
    pub(super) gamma: u16,
    pub(super) white: u8,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            black: 0,
            gamma: 100,
            white: 255,
        }
    }
}

impl Levels {
    pub(super) fn is_identity(&self) -> bool {
        self == &Self::default()
    }

    pub(super) fn valid(self) -> bool {
        self.white.saturating_sub(self.black) >= 2 && (10..=500).contains(&self.gamma)
    }

    pub(super) fn map(self, value: f32) -> f32 {
        // Exposure and contrast can temporarily push values outside the
        // display range. A neutral adjustment must preserve that headroom.
        if self.is_identity() || !self.valid() {
            return value;
        }
        let input = (value - f32::from(self.black)) / f32::from(self.white - self.black);
        255. * input.clamp(0., 1.).powf(100. / f32::from(self.gamma))
    }

    pub(super) fn at_strength(self, percent: i32) -> Self {
        let t = percent.clamp(0, 100) as f32 / 100.;
        Self {
            black: (t * f32::from(self.black)).round() as u8,
            gamma: (100. + t * (f32::from(self.gamma) - 100.)).round() as u16,
            white: (255. - t * f32::from(255 - self.white)).round() as u8,
        }
    }
}

impl<'de> Deserialize<'de> for Levels {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Input {
            black: u8,
            gamma: u16,
            white: u8,
        }
        let Input {
            black,
            gamma,
            white,
        } = Input::deserialize(deserializer)?;
        let levels = Self {
            black,
            gamma,
            white,
        };
        if !levels.valid() {
            return Err(de::Error::custom("Invalid black, gamma or white level"));
        }
        Ok(levels)
    }
}

const CAPACITY: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Curve {
    points: [[u8; 2]; CAPACITY],
    len: u8,
}

impl Default for Curve {
    fn default() -> Self {
        let mut points = [[0; 2]; CAPACITY];
        points[1] = [255, 255];
        Self { points, len: 2 }
    }
}

impl Curve {
    // Only skip serializing the default two handles. An extra handle on
    // the diagonal is neutral now, but the user can still move it later.
    pub(super) fn is_identity(&self) -> bool {
        self == &Self::default()
    }

    pub(super) fn points(&self) -> &[[u8; 2]] {
        &self.points[..usize::from(self.len)]
    }

    pub(super) fn valid(self) -> bool {
        let points = self.points();
        points.len() >= 2
            && points[0][0] == 0
            && points[points.len() - 1][0] == 255
            && points.windows(2).all(|pair| pair[0][0] < pair[1][0])
    }

    pub(super) fn insert(&mut self, x: u8, y: u8) -> Option<usize> {
        let len = self.points().len();
        if len == CAPACITY {
            return None;
        }
        let at = self.points().binary_search_by_key(&x, |p| p[0]).err()?;
        self.points.copy_within(at..len, at + 1);
        self.points[at] = [x, y];
        self.len += 1;
        Some(at)
    }

    pub(super) fn move_point(&mut self, index: usize, x: u8, y: u8) {
        let len = self.points().len();
        if index >= len {
            return;
        }
        let x = if index == 0 || index == len - 1 {
            self.points[index][0]
        } else {
            x.clamp(self.points[index - 1][0] + 1, self.points[index + 1][0] - 1)
        };
        self.points[index] = [x, y];
    }

    pub(super) fn remove(&mut self, index: usize) {
        let len = self.points().len();
        if index == 0 || index >= len - 1 {
            return;
        }
        self.points.copy_within(index + 1..len, index);
        self.points[len - 1] = [0; 2];
        self.len -= 1;
    }

    pub(super) fn at_strength(mut self, percent: i32) -> Self {
        if percent <= 0 {
            return Self::default();
        }
        let t = percent.min(100) as f32 / 100.;
        for [x, y] in &mut self.points[..usize::from(self.len)] {
            let neutral = f32::from(*x);
            *y = (neutral + (f32::from(*y) - neutral) * t).round() as u8;
        }
        self
    }

    // Monotone cubic Hermite tangents. Flatten extrema and use a weighted
    // harmonic mean on a slope so even closely spaced handles cannot overshoot.
    fn tangent(&self, index: usize) -> f32 {
        let points = self.points();
        let span = |i: usize| {
            let width = f32::from(points[i + 1][0] - points[i][0]);
            let rise = f32::from(points[i + 1][1]) - f32::from(points[i][1]);
            (width, rise / width)
        };
        if index == 0 {
            return span(0).1;
        }
        let (left, a) = span(index - 1);
        if index == points.len() - 1 {
            return a;
        }
        let (right, b) = span(index);
        if a * b <= 0. {
            return 0.;
        }
        let w1 = 2. * right + left;
        let w2 = right + 2. * left;
        (w1 + w2) / (w1 / a + w2 / b)
    }

    pub(super) fn map(&self, value: f32) -> f32 {
        let points = self.points();
        if points.iter().all(|[x, y]| x == y) {
            return value;
        }
        let x = value.clamp(0., 255.);
        let i = points.partition_point(|p| f32::from(p[0]) < x).max(1);
        let [x0, y0] = points[i - 1].map(f32::from);
        let [x1, y1] = points[i].map(f32::from);
        if x == x1 {
            return y1;
        }
        let width = x1 - x0;
        let t = (x - x0) / width;
        let start = width * self.tangent(i - 1);
        let end = width * self.tangent(i);
        let a = 3. * (y1 - y0) - 2. * start - end;
        let b = 2. * (y0 - y1) + start + end;
        (y0 + t * (start + t * (a + t * b))).clamp(y0.min(y1), y0.max(y1))
    }
}

impl Serialize for Curve {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.points().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Curve {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Points;
        impl<'de> de::Visitor<'de> for Points {
            type Value = Curve;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("two to eight ordered curve points spanning 0 to 255")
            }

            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Curve, A::Error> {
                let mut curve = Curve {
                    points: [[0; 2]; CAPACITY],
                    len: 0,
                };
                while let Some(point) = seq.next_element()? {
                    let i = usize::from(curve.len);
                    if i == CAPACITY {
                        return Err(de::Error::invalid_length(i + 1, &self));
                    }
                    curve.points[i] = point;
                    curve.len += 1;
                }
                if !curve.valid() {
                    return Err(de::Error::custom("Invalid curve points"));
                }
                Ok(curve)
            }
        }
        deserializer.deserialize_seq(Points)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Adjustments;
    use super::*;

    #[test]
    fn levels_stretch_first_and_apply_gamma_in_code_space() {
        let mut levels = Levels {
            black: 20,
            gamma: 200,
            white: 220,
        };
        assert_eq!(levels.map(17.), 0.);
        assert_eq!(levels.map(229.), 255.);
        assert_eq!(levels.map(70.), 127.5);
        levels.gamma = 50;
        assert_eq!(levels.map(120.), 63.75);
        for value in [-5., 0., 0.125, 127.5, 255., 800.] {
            assert_eq!(Levels::default().map(value), value);
            assert_eq!(Curve::default().map(value), value);
        }
        for gamma in [10, 500] {
            let levels = Levels {
                black: 253,
                white: 255,
                gamma,
            };
            assert!(levels.valid());
            assert!(levels.map(254.).is_finite());
        }
    }

    #[test]
    fn endpoints_stay_anchored_and_handles_never_cross_or_duplicate() {
        let mut curve = Curve::default();
        assert_eq!(curve.insert(0, 80), None);
        assert_eq!(curve.insert(255, 15), None);
        assert_eq!(curve.insert(150, 200), Some(1));
        assert_eq!(curve.insert(75, 30), Some(1));
        assert_eq!(curve.insert(75, 50), None);
        curve.move_point(0, 50, 12);
        curve.move_point(3, 115, 222);
        curve.move_point(1, 200, 55);
        curve.move_point(2, 55, 180);
        curve.remove(0);
        curve.remove(3);
        assert_eq!(
            curve.points(),
            &[[0, 12], [149, 55], [150, 180], [255, 222]]
        );
        for x in [12, 15, 20, 220] {
            assert!(curve.insert(x, 16).is_some());
        }
        assert_eq!(curve.insert(230, 99), None);
        assert!(curve.valid());
        for _ in 0..6 {
            curve.remove(1);
        }
        curve.move_point(0, 0, 0);
        curve.move_point(1, 255, 255);
        assert_eq!(curve, Curve::default());
    }

    #[test]
    fn curve_interpolates_exactly_and_preserves_shape_through_steep_turns_and_plateaus() {
        let curve: Curve = serde_json::from_str(
            "[[0,30],[1,240],[66,175],[92,175],[94,0],[190,223],[254,224],[255,21]]",
        )
        .unwrap();
        assert_eq!(curve.map(-40.), 30.);
        assert_eq!(curve.map(900.), 21.);
        for pair in curve.points().windows(2) {
            let [x0, y0] = pair[0].map(f32::from);
            let [x1, y1] = pair[1].map(f32::from);
            assert_eq!(curve.map(x0), y0);
            assert_eq!(curve.map(x1), y1);
            let mut previous = y0;
            for i in 1..=256 {
                let value = curve.map(x0 + (x1 - x0) * i as f32 / 256.);
                assert!((y0.min(y1)..=y0.max(y1)).contains(&value));
                assert!((value - previous) * (y1 - y0).signum() >= -0.0001);
                previous = value;
            }
        }
    }

    #[test]
    fn serialized_maps_preserve_diagonal_handles_and_reject_malformed_input() {
        let mut a: Adjustments = serde_json::from_str(r#"{"contrast":7}"#).unwrap();
        let json = serde_json::to_value(a).unwrap();
        assert!(json.get("levels").is_none() && json.get("curve").is_none());
        a.curve.insert(64, 64);
        assert_eq!(a.curve.map(290.), 290.);
        assert_eq!(
            serde_json::from_value::<Adjustments>(serde_json::to_value(a).unwrap()).unwrap(),
            a
        );
        for curve in [
            "[]",
            "[[0,0]]",
            "[[2,0],[255,30]]",
            "[[0,0],[254,255]]",
            "[[0,1],[1,12],[1,13],[255,10]]",
            "[[0,0],[55,31],[3,11],[255,23]]",
            "[[0,0],[255,256]]",
            "[[0,0],[1,0],[2,0],[3,0],[4,0],[5,0],[6,0],[7,0],[255,255]]",
        ] {
            assert!(
                serde_json::from_str::<Adjustments>(&format!(r#"{{"curve":{curve}}}"#)).is_err()
            );
        }
        for (black, gamma, white) in [(255, 100, 0), (0, 100, 1), (0, 9, 255), (0, 501, 255)] {
            let json = serde_json::json!({"levels":{"black":black,"gamma":gamma,"white":white}});
            assert!(serde_json::from_value::<Adjustments>(json).is_err());
        }
    }
}

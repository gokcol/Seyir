//! Resolve batch operations per photo, against exactly the bytes used for the
//! preview. Saving runs these rules again after checking the source revision.
use crate::metadata::fields::{Key, Sources, Values};
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum KeywordMode {
    #[default]
    Replace,
    Add,
    Remove,
}

#[derive(Default, Copy, Clone, Debug)]
pub(crate) struct Rules {
    pub missing_only: bool,
    pub keywords: KeywordMode,
}

fn tags(text: &str) -> impl Iterator<Item = &str> {
    text.split(',').map(str::trim).filter(|s| !s.is_empty())
}

pub(crate) fn keyword_key(tag: &str) -> String {
    tag.trim().nfc().flat_map(char::to_lowercase).collect()
}

impl Rules {
    pub(super) fn resolve(self, mut edits: Values, before: &Sources) -> Result<Values, String> {
        use Key::*;
        if self.missing_only {
            // A coordinate pair identifies a single place. Don't combine parts
            // from different photos when the source has incomplete GPS tags.
            let has_position = [Latitude, Longitude]
                .iter()
                .any(|&k| before.preferred(k).is_some());
            edits.retain(|&k, v| {
                !v.trim().is_empty()
                    && before.preferred(k).is_none()
                    && !(has_position && matches!(k, Latitude | Longitude))
            });
        }
        if self.keywords == KeywordMode::Replace {
            return Ok(edits);
        }
        let Some(input) = edits.remove(&Keywords) else {
            return Ok(edits);
        };
        let mut known = HashSet::new();
        // Records may disagree. Preserve keywords found only in a secondary
        // record, with the preferred spelling first.
        let mut all: Vec<_> = [&before.xmp, &before.exif, &before.iptc]
            .into_iter()
            .filter_map(|map| map.get(&Keywords))
            .flat_map(|s| tags(s))
            .filter(|tag| known.insert(keyword_key(tag)))
            .collect();
        let count = all.len();
        if self.keywords == KeywordMode::Add {
            all.extend(tags(&input).filter(|tag| known.insert(keyword_key(tag))));
        } else {
            let removed: HashSet<_> = tags(&input).map(keyword_key).collect();
            all.retain(|tag| !removed.contains(&keyword_key(tag)));
        }
        if count != all.len() {
            let merged = all.join(", ");
            Keywords.valid(&merged)?;
            edits.insert(Keywords, merged);
        }
        Ok(edits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Key::*;
    #[test]
    fn merge_preserves_distinct_tags_from_each_source_and_removes_complete_words() {
        let mut before = Sources::default();
        before.xmp.insert(Keywords, "Café, Flowers".into());
        before.exif.insert(Keywords, "Cafe\u{301}, Flower".into());
        before.iptc.insert(Keywords, "FLOWER, 緑".into());
        let apply = |keywords, input: &str| {
            let e = Values::from([(Keywords, input.into())]);
            Rules {
                keywords,
                ..Default::default()
            }
            .resolve(e, &before)
            .unwrap()
        };
        assert_eq!(
            apply(KeywordMode::Add, "flower,  Art, ART")[&Keywords],
            "Café, Flowers, Flower, 緑, Art"
        );
        assert_eq!(
            apply(KeywordMode::Remove, "flower, cafe\u{301}")[&Keywords],
            "Flowers, 緑"
        );
        assert!(apply(KeywordMode::Add, "FLOWERS").is_empty());
        assert!(apply(KeywordMode::Remove, "Roses").is_empty());
        assert_eq!(
            apply(KeywordMode::Remove, "Café, Flowers, Flower, 緑")[&Keywords],
            ""
        );
    }

    #[test]
    fn fill_keeps_existing_fields_in_any_namespace_and_never_mixes_gps_pairs() {
        let mut before = Sources::default();
        before.iptc.insert(City, "Seattle".into());
        before.xmp.insert(Title, "Original".into());
        before.exif.insert(Latitude, "1".into());
        before.density = Some(("JFIF", "72".into()));
        let edits = Values::from([
            (Latitude, "30".into()),
            (Longitude, "20".into()),
            (City, "Paris".into()),
            (Author, "Alex".into()),
            (Title, "New".into()),
            (Description, "".into()),
            (Resolution, "144".into()),
        ]);
        let rules = Rules {
            missing_only: true,
            ..Default::default()
        };
        assert_eq!(
            rules.resolve(edits, &before).unwrap(),
            Values::from([(Author, "Alex".into())])
        );
    }
}

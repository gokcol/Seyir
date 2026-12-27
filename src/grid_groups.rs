//! Build the filtered order once per scan. Hidden burst members cannot be
//! accidentally selected by Select All, a marquee or batch file commands.
use super::dates::Dates;
use super::*;
use chrono::Datelike;
use std::collections::{BTreeMap, HashMap, HashSet};
#[derive(Default)]
pub(in crate::viewer) struct Groups {
    pub period: u8,
    pub stacks: bool,
    pub expanded: HashSet<PathBuf>,
    pub best: HashSet<PathBuf>,
    pub bursts: HashMap<usize, Vec<usize>>,
    pub members: HashMap<usize, bool>,
    pub badges: HashMap<usize, (usize, bool)>,
    starts: BTreeMap<usize, String>,
    pub(super) dates: Dates,
    pub rows: Vec<gallery::Row>,
    cols: usize,
    reverse: HashMap<usize, usize>,
}
// Only camera-local capture dates belong on this timeline. A scan's
// modification date can be decades newer than the scene in the photo.
fn order(e: &Entry) -> (bool, std::cmp::Reverse<Option<chrono::NaiveDateTime>>) {
    let time = if e.online_only { None } else { e.taken };
    (e.online_only, std::cmp::Reverse(time))
}
fn burst(a: &Entry, b: &Entry) -> bool {
    !a.online_only
        && !b.online_only
        && a.path.parent() == b.path.parent()
        && a.taken
            .zip(b.taken)
            .is_some_and(|(x, y)| (x - y).num_seconds().abs() <= 2 && x.date() == y.date())
}
impl Groups {
    pub fn index(&self, items: &[usize], i: usize) -> Option<usize> {
        if self.reverse.is_empty() {
            items.binary_search(&i).ok()
        } else {
            self.reverse.get(&i).copied()
        }
    }
    pub fn filter(&mut self, entries: &[Entry], matches: &mut Option<Vec<usize>>) {
        self.cols = 0;
        self.badges.clear();
        self.bursts.clear();
        self.members.clear();
        self.rows.clear();
        self.starts.clear();
        self.dates = Dates::default();
        self.reverse.clear();
        if !self.stacks && self.period == 0 {
            return;
        }
        let mut indices = matches
            .take()
            .unwrap_or_else(|| (0..entries.len()).collect());
        // Scans in Date Taken order (and any search within them) are
        // usually ready. Don't allocate a second set of cached sort keys.
        let key = |&i: &usize| order(&entries[i]);
        if !indices.iter().is_sorted_by_key(key) {
            indices.sort_by_key(key);
        }
        let mut visible = Vec::with_capacity(indices.len());
        let mut i = 0;
        let mut previous = None;
        while i < indices.len() {
            let start = i;
            let first = &entries[indices[start]];
            i += 1;
            if self.stacks {
                while i < indices.len() && burst(&entries[indices[i - 1]], &entries[indices[i]]) {
                    i += 1;
                }
            }
            if self.period != 0 {
                self.dates.record(first, visible.len(), i - start);
                let (online, std::cmp::Reverse(taken)) = order(first);
                let key = (
                    online,
                    taken.map(|t| {
                        (
                            t.year(),
                            if self.period < 3 { t.month() } else { 0 },
                            if self.period == 1 { t.day() } else { 0 },
                        )
                    }),
                );
                if previous != Some(key) {
                    let title = match key {
                        (true, _) => "Online only".into(),
                        (false, Some((y, 0, _))) => format!("{y}"),
                        (false, Some((y, m, 0))) => format!("{y}-{m:02}"),
                        (false, Some((y, m, d))) => format!("{y}-{m:02}-{d:02}"),
                        (false, None) => "Missing capture date".into(),
                    };
                    self.starts.insert(visible.len(), title);
                    previous = Some(key);
                }
            }
            let expanded = i - start > 1
                && indices[start..i]
                    .iter()
                    .any(|&j| self.expanded.contains(&entries[j].path));
            if i - start > 1 {
                let span = &mut indices[start..i];
                if let Some(pos) = span
                    .iter()
                    .position(|&j| self.best.contains(&entries[j].path))
                {
                    span[..=pos].rotate_right(1);
                }
                let pos = visible.len();
                self.bursts.insert(pos, span.to_vec());
                for (offset, &item) in span
                    .iter()
                    .take(if expanded { span.len() } else { 1 })
                    .enumerate()
                {
                    self.members
                        .insert(pos + offset, self.best.contains(&entries[item].path));
                }
                self.badges.insert(pos, (i - start, expanded));
            }
            visible.extend_from_slice(&indices[start..if expanded { i } else { start + 1 }]);
        }
        self.reverse
            .extend(visible.iter().enumerate().map(|(j, &i)| (i, j)));
        *matches = Some(visible);
    }
    pub fn choose(&mut self, entries: &[Entry], index: usize) {
        let Some((&first, group)) = self.bursts.iter().find(|&(&pos, indices)| {
            pos <= index && index < pos + indices.len() && (pos == index || self.badges[&pos].1)
        }) else {
            return;
        };
        let chosen = &entries[group[index - first]].path;
        let unset = self.best.contains(chosen);
        for &entry in group {
            self.best.remove(&entries[entry].path);
        }
        if !unset {
            self.best.insert(chosen.clone());
        }
    }
    pub fn vertical(&self, index: usize, down: bool) -> usize {
        if self.rows.is_empty() {
            return if down {
                index + self.cols
            } else {
                index.saturating_sub(self.cols)
            };
        }
        let row = self.rows.partition_point(|r| r.end <= index);
        let col = index - self.rows[row].first;
        let target = if down { row + 1 } else { row.saturating_sub(1) };
        self.rows
            .get(target)
            .map_or(index, |r| (r.first + col).min(r.end - 1))
    }
    pub fn layout(&mut self, cols: usize, count: usize) {
        if self.cols == cols {
            return;
        }
        self.cols = cols;
        self.rows.clear();
        let mut groups = self.starts.iter().peekable();
        let mut section = 0;
        while let Some((&start, name)) = groups.next() {
            section += 1;
            let end = groups.peek().map_or(count, |(index, _)| **index);
            for first in (start..end).step_by(cols) {
                self.rows.push(gallery::Row {
                    row: self.rows.len(),
                    first,
                    end: (first + cols).min(end),
                    heading: (first == start).then(|| name.clone()),
                    section,
                });
            }
        }
    }
}

#[test]
fn stacked_rows_follow_dates_and_exclude_collapsed_shots() {
    let entries = [(1, 5), (2, 4), (2, 3), (2, 2), (2, 15)]
        .into_iter()
        .enumerate()
        .map(|(i, (day, sec))| {
            let mut e = Entry::selected(PathBuf::from(format!("test/{i}.jpg")));
            e.taken = Some(
                chrono::NaiveDate::from_ymd_opt(2026, 1, day)
                    .unwrap()
                    .and_hms_opt(10, 1, sec)
                    .unwrap(),
            );
            e
        })
        .collect::<Vec<_>>();
    let mut g = Groups {
        period: 1,
        stacks: true,
        ..Default::default()
    };
    let mut m = None;
    g.filter(&entries, &mut m);
    assert_eq!(m, Some(vec![4, 1, 0]));
    assert_eq!(g.badges[&1], (3, false));
    g.layout(3, 3);
    assert_eq!(g.rows.len(), 2);
    assert_eq!(g.vertical(1, true), 2);
    assert_eq!(g.vertical(2, false), 0);
    assert_eq!(g.index(m.as_ref().unwrap(), 2), None);
    g.expanded.insert(entries[1].path.clone());
    m = None;
    g.filter(&entries, &mut m);
    assert_eq!(m, Some(vec![4, 1, 2, 3, 0]));
    assert_eq!(g.badges[&1], (3, true));
    g.layout(3, 5);
    assert_eq!(g.rows.len(), 3);
    assert_eq!(g.vertical(2, true), 3);
    assert_eq!(g.vertical(3, true), 4);
}

#[test]
fn choosing_and_removing_a_stack_cover_keeps_the_collapsed_members_out_of_selection() {
    let entries = (0..4)
        .map(|n| {
            let mut e = Entry::selected(PathBuf::from(format!("camera/{n}.jpg")));
            e.taken = chrono::NaiveDate::from_ymd_opt(2026, 6, 1)
                .unwrap()
                .and_hms_opt(8, 0, if n == 3 { 0 } else { 20 - n });
            e
        })
        .collect::<Vec<_>>();
    let mut g = Groups {
        stacks: true,
        ..Default::default()
    };
    g.expanded.insert(entries[0].path.clone());
    let mut view = None;
    g.filter(&entries, &mut view);
    g.choose(&entries, 2);
    view = None;
    g.filter(&entries, &mut view);
    assert_eq!(view.unwrap(), [2, 0, 1, 3]);
    g.expanded.clear();
    view = None;
    g.filter(&entries, &mut view);
    assert_eq!(view.unwrap(), [2, 3]);
    assert_eq!(g.bursts[&0], [2, 0, 1]);
    assert!(g.members[&0]);
    assert_eq!(g.index(&[2, 3], 1), None);
    g.choose(&entries, 0);
    view = None;
    g.filter(&entries, &mut view);
    assert_eq!(view.unwrap(), [0, 3]);
}

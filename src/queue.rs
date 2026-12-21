use crate::config::Repeat;
use crate::library::Track;
use rand::seq::SliceRandom;
use std::collections::{HashMap, VecDeque};

#[derive(Default)]
pub struct Queue {
    pub current: Option<Track>,
    pub from_user: bool,
    pub context: Vec<Track>,
    pub original: Vec<Track>,
    pub pos: Option<usize>,
    pub user: VecDeque<Track>,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub groups: Vec<Vec<String>>,
    group_of: HashMap<String, usize>,
}

impl Queue {
    pub fn set_groups(&mut self, groups: Vec<Vec<String>>) {
        self.group_of.clear();
        for (i, g) in groups.iter().enumerate() {
            for p in g {
                self.group_of.insert(p.clone(), i);
            }
        }
        self.groups = groups;
    }

    pub fn group_id(&self, path: &str) -> Option<usize> {
        self.group_of.get(path).copied()
    }

    fn unitize(&self, tracks: Vec<Track>) -> Vec<Vec<Track>> {
        let mut units: Vec<Vec<Track>> = Vec::new();
        let mut placed: HashMap<usize, usize> = HashMap::new();
        let present: HashMap<String, Track> = tracks
            .iter()
            .filter(|t| self.group_of.contains_key(&t.path))
            .map(|t| (t.path.clone(), t.clone()))
            .collect();
        for t in tracks {
            match self.group_of.get(&t.path) {
                None => units.push(vec![t]),
                Some(&g) => {
                    if placed.contains_key(&g) {
                        continue;
                    }
                    let members: Vec<Track> = self.groups[g]
                        .iter()
                        .filter_map(|p| present.get(p).cloned())
                        .collect();
                    placed.insert(g, units.len());
                    units.push(members);
                }
            }
        }
        units
    }

    pub fn play_context(&mut self, tracks: Vec<Track>, start: usize) -> Option<Track> {
        if start >= tracks.len() {
            return None;
        }
        let start_path = tracks[start].path.clone();
        let mut units = self.unitize(tracks);
        self.original = units.iter().flatten().cloned().collect();
        if self.shuffle {
            let ui = units
                .iter()
                .position(|u| u.iter().any(|t| t.path == start_path))
                .unwrap_or(0);
            let first = units.remove(ui);
            units.shuffle(&mut rand::thread_rng());
            units.insert(0, first);
        }
        self.context = units.into_iter().flatten().collect();
        self.pos = self.context.iter().position(|t| t.path == start_path).or(Some(0));
        self.from_user = false;
        self.current = self.pos.and_then(|p| self.context.get(p).cloned());
        self.current.clone()
    }

    pub fn peek_next(&self) -> Option<Track> {
        if let Some(t) = self.user.front() {
            return Some(t.clone());
        }
        if self.repeat == Repeat::One {
            return self.current.clone();
        }
        let pos = self.pos?;
        if pos + 1 < self.context.len() {
            return self.context.get(pos + 1).cloned();
        }
        if self.repeat == Repeat::All {
            return self.context.first().cloned();
        }
        None
    }

    pub fn next(&mut self, manual: bool) -> Option<Track> {
        if let Some(t) = self.user.pop_front() {
            self.from_user = true;
            self.current = Some(t);
            return self.current.clone();
        }
        if self.repeat == Repeat::One && !manual && self.current.is_some() {
            return self.current.clone();
        }
        let pos = self.pos?;
        if pos + 1 < self.context.len() {
            self.pos = Some(pos + 1);
        } else if self.repeat == Repeat::All && !self.context.is_empty() {
            if self.shuffle {
                let ctx_tracks = std::mem::take(&mut self.context);
                let mut units = self.unitize(ctx_tracks);
                units.shuffle(&mut rand::thread_rng());
                self.context = units.into_iter().flatten().collect();
            }
            self.pos = Some(0);
        } else {
            return None;
        }
        self.from_user = false;
        self.current = self.pos.and_then(|p| self.context.get(p).cloned());
        self.current.clone()
    }

    pub fn prev(&mut self) -> Option<Track> {
        let pos = self.pos?;
        if !self.from_user && pos > 0 {
            self.pos = Some(pos - 1);
        }
        self.from_user = false;
        self.current = self.context.get(self.pos?).cloned();
        self.current.clone()
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        let Some(pos) = self.pos else { return };
        if on {
            if pos < self.context.len() {
                let mut rest = self.context.split_off(pos + 1);
                let cur_group = self.context.get(pos).and_then(|t| self.group_id(&t.path));
                // the rest of the current song's group keeps playing right after it
                let keep = match cur_group {
                    Some(g) => rest
                        .iter()
                        .take_while(|t| self.group_id(&t.path) == Some(g))
                        .count(),
                    None => 0,
                };
                let kept: Vec<Track> = rest.drain(..keep).collect();
                // Everything in the list that is not playing now comes back, including songs that
                // were already played: shuffling with a few songs left must not leave you with
                // only those few.
                let mut skip: std::collections::HashSet<&str> = kept.iter().map(|t| t.path.as_str()).collect();
                if let Some(cur) = self.context.get(pos) {
                    skip.insert(cur.path.as_str());
                }
                let mut tail: Vec<Track> = self.original.iter().filter(|t| !skip.contains(t.path.as_str())).cloned().collect();
                if tail.is_empty() {
                    tail = rest; // no full list known: shuffle what is left
                }
                let mut units = self.unitize(tail);
                units.shuffle(&mut rand::thread_rng());
                self.context.extend(kept);
                self.context.extend(units.into_iter().flatten());
            }
        } else {
            let cur = self.context.get(pos).map(|t| t.path.clone());
            self.context = self.original.clone();
            self.pos = cur
                .and_then(|p| self.context.iter().position(|t| t.path == p))
                .or(Some(0));
        }
    }

    pub fn upcoming(&self) -> &[Track] {
        match self.pos {
            Some(p) if p + 1 < self.context.len() => &self.context[p + 1..],
            _ => &[],
        }
    }

    pub fn jump_upcoming(&mut self, i: usize) -> Option<Track> {
        let pos = self.pos? + 1 + i;
        if pos >= self.context.len() {
            return None;
        }
        self.pos = Some(pos);
        self.from_user = false;
        self.current = self.context.get(pos).cloned();
        self.current.clone()
    }

    pub fn remove_upcoming(&mut self, i: usize) {
        if let Some(p) = self.pos {
            let idx = p + 1 + i;
            if idx < self.context.len() {
                let removed = self.context.remove(idx);
                if let Some(o) = self.original.iter().position(|t| t.path == removed.path) {
                    self.original.remove(o);
                }
            }
        }
    }

    pub fn play_next(&mut self, t: Track) {
        self.user.push_front(t);
    }

    pub fn enqueue(&mut self, t: Track) {
        self.user.push_back(t);
    }

    #[allow(dead_code)]
    pub fn move_item(&mut self, from: (bool, usize), to: (bool, usize)) {
        self.move_range(from, 1, to);
    }

    /// Moves `count` neighbouring songs starting at `from` so they end up before
    /// the song that is currently at `to` (`to.1 == len` means the end).
    /// Dropping inside the moved range does nothing.
    pub fn move_range(&mut self, from: (bool, usize), count: usize, to: (bool, usize)) {
        let count = count.max(1);
        if from.0 == to.0 && to.1 >= from.1 && to.1 <= from.1 + count {
            return;
        }
        let items: Vec<Track> = if from.0 {
            if from.1 + count > self.user.len() {
                return;
            }
            self.user.drain(from.1..from.1 + count).collect()
        } else {
            let Some(p) = self.pos else { return };
            let start = p + 1 + from.1;
            if start + count > self.context.len() {
                return;
            }
            self.context.drain(start..start + count).collect()
        };
        let mut to_idx = to.1;
        if from.0 == to.0 && to_idx > from.1 {
            to_idx -= count;
        }
        if to.0 {
            let i = to_idx.min(self.user.len());
            for (k, item) in items.into_iter().enumerate() {
                self.user.insert(i + k, item);
            }
        } else {
            match self.pos {
                Some(p) => {
                    let i = (p + 1 + to_idx).min(self.context.len());
                    for (k, item) in items.into_iter().enumerate() {
                        self.context.insert(i + k, item);
                    }
                }
                None => self.user.extend(items),
            }
        }
        if !self.shuffle {
            self.original = self.context.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks(n: usize) -> Vec<Track> {
        (0..n)
            .map(|i| Track {
                path: format!("/{i}"),
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn plays_in_order_and_stops() {
        let mut q = Queue::default();
        assert_eq!(q.play_context(tracks(3), 1).unwrap().path, "/1");
        assert_eq!(q.next(false).unwrap().path, "/2");
        assert!(q.next(false).is_none());
    }

    #[test]
    fn user_queue_goes_first() {
        let mut q = Queue::default();
        q.play_context(tracks(3), 0);
        q.enqueue(Track { path: "/x".into(), ..Default::default() });
        assert_eq!(q.peek_next().unwrap().path, "/x");
        assert_eq!(q.next(false).unwrap().path, "/x");
        assert_eq!(q.next(false).unwrap().path, "/1");
    }

    #[test]
    fn shuffle_keeps_current_and_restores() {
        let mut q = Queue::default();
        q.play_context(tracks(20), 5);
        q.set_shuffle(true);
        assert_eq!(q.current.as_ref().unwrap().path, "/5");
        // every other song of the list is queued again, also the 5 that were already played
        assert_eq!(q.upcoming().len(), 19);
        q.set_shuffle(false);
        assert_eq!(q.next(false).unwrap().path, "/6");
    }

    #[test]
    fn repeat_all_wraps() {
        let mut q = Queue::default();
        q.repeat = Repeat::All;
        q.play_context(tracks(2), 1);
        assert_eq!(q.peek_next().unwrap().path, "/0");
        assert_eq!(q.next(false).unwrap().path, "/0");
    }

    #[test]
    fn prev_walks_back() {
        let mut q = Queue::default();
        q.play_context(tracks(3), 2);
        assert_eq!(q.prev().unwrap().path, "/1");
        assert_eq!(q.next(false).unwrap().path, "/2");
    }

    #[test]
    fn groups_stay_together_when_shuffled() {
        for _ in 0..30 {
            let mut q = Queue::default();
            q.shuffle = true;
            q.set_groups(vec![vec!["/3".into(), "/4".into(), "/5".into()]]);
            q.play_context(tracks(12), 0);
            let order: Vec<String> = q.context.iter().map(|t| t.path.clone()).collect();
            let i = order.iter().position(|p| p == "/3").unwrap();
            assert_eq!(&order[i..i + 3], &["/3", "/4", "/5"]);
        }
    }

    #[test]
    fn group_remainder_follows_when_shuffle_toggled_midway() {
        let mut q = Queue::default();
        q.set_groups(vec![vec!["/2".into(), "/3".into()]]);
        q.play_context(tracks(10), 2);
        q.set_shuffle(true);
        assert_eq!(q.upcoming()[0].path, "/3");
    }

    #[test]
    fn moves_between_lists() {
        let mut q = Queue::default();
        q.play_context(tracks(5), 0);
        q.move_item((false, 2), (true, 0));
        assert_eq!(q.user[0].path, "/3");
        q.move_item((false, 0), (false, 3));
        let up: Vec<_> = q.upcoming().iter().map(|t| t.path.clone()).collect();
        assert_eq!(up, vec!["/2", "/4", "/1"]);
    }

    #[test]
    fn moves_a_run_of_songs_together() {
        let mut q = Queue::default();
        q.play_context(tracks(7), 0); // upcoming: 1 2 3 4 5 6
        q.move_range((false, 0), 2, (false, 5)); // 1,2 go before 6 => 3 4 5 1 2 6
        let order: Vec<_> = q.upcoming().iter().map(|t| t.path.clone()).collect();
        assert_eq!(order, vec!["/3", "/4", "/5", "/1", "/2", "/6"]);
        q.move_range((false, 3), 2, (false, 0)); // back to the front
        let order: Vec<_> = q.upcoming().iter().map(|t| t.path.clone()).collect();
        assert_eq!(order, vec!["/1", "/2", "/3", "/4", "/5", "/6"]);
        // dropping inside the run changes nothing
        q.move_range((false, 1), 3, (false, 2));
        let order: Vec<_> = q.upcoming().iter().map(|t| t.path.clone()).collect();
        assert_eq!(order, vec!["/1", "/2", "/3", "/4", "/5", "/6"]);
    }

    #[test]
    fn moves_a_run_between_lists() {
        let mut q = Queue::default();
        q.play_context(tracks(5), 0); // upcoming: 1 2 3 4
        q.move_range((false, 1), 2, (true, 0)); // 2,3 into the user queue
        assert_eq!(q.user.iter().map(|t| t.path.as_str()).collect::<Vec<_>>(), vec!["/2", "/3"]);
        let order: Vec<_> = q.upcoming().iter().map(|t| t.path.clone()).collect();
        assert_eq!(order, vec!["/1", "/4"]);
    }

    #[test]
    fn shuffle_brings_back_songs_that_were_already_played() {
        let mut q = Queue::default();
        q.play_context(tracks(8), 0);
        for _ in 0..6 {
            q.next(false); // now on song 6, one song (7) left
        }
        assert_eq!(q.upcoming().len(), 1);
        q.set_shuffle(true);
        let mut got: Vec<String> = q.upcoming().iter().map(|t| t.path.clone()).collect();
        got.sort();
        let mut want: Vec<String> = (0..8).filter(|&i| i != 6).map(|i| format!("/{i}")).collect();
        want.sort();
        assert_eq!(got, want, "all other songs of the list are queued again");
        // turning it off restores the original order around the current song
        q.set_shuffle(false);
        assert_eq!(q.current.as_ref().map(|t| t.path.as_str()), Some("/6"));
    }
}

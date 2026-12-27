//! The play queue: order, shuffle and repeat.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn cycle(self) -> Self {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

#[derive(Default)]
pub struct Queue {
    items: Vec<PathBuf>,
    /// Play order, as indexes into `items`.
    order: Vec<usize>,
    pos: usize,
    shuffle: bool,
    pub repeat: Repeat,
    seed: u64,
}

impl Queue {
    pub fn new(shuffle: bool, repeat: Repeat, seed: u64) -> Self {
        Queue {
            shuffle,
            repeat,
            seed: seed | 1,
            ..Default::default()
        }
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    /// The song at a place in the play order.
    pub fn at(&self, index: usize) -> Option<&PathBuf> {
        self.order.get(index).map(|&i| &self.items[i])
    }

    pub fn current(&self) -> Option<&PathBuf> {
        self.at(self.pos)
    }

    fn shuffle_from(&mut self, start: usize) {
        for i in (start + 1..self.order.len()).rev() {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            let j = start + (self.seed % (i - start + 1) as u64) as usize;
            self.order.swap(i, j);
        }
    }

    /// Replaces the queue and starts at `start`.
    pub fn set(&mut self, items: Vec<PathBuf>, start: usize) {
        self.order = (0..items.len()).collect();
        self.items = items;
        self.pos = start.min(self.items.len().saturating_sub(1));
        if self.shuffle && !self.order.is_empty() {
            self.order.swap(0, self.pos);
            self.pos = 0;
            self.shuffle_from(1);
        }
    }

    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        if self.order.is_empty() {
            return;
        }
        let current = self.order[self.pos];
        if on {
            self.order.swap(0, self.pos);
            self.pos = 0;
            self.shuffle_from(1);
        } else {
            self.order.sort_unstable();
            self.pos = self.order.iter().position(|&i| i == current).unwrap_or(0);
        }
    }

    pub fn jump(&mut self, index: usize) {
        if index < self.order.len() {
            self.pos = index;
        }
    }

    /// Moves to the next song. `skipped` is true when the user asked for it,
    /// in which case repeat-one does not hold the current song.
    pub fn next(&mut self, skipped: bool) -> Option<&PathBuf> {
        if self.order.is_empty() {
            return None;
        }
        if self.repeat == Repeat::One && !skipped {
            return self.current();
        }
        if self.pos + 1 < self.order.len() {
            self.pos += 1;
        } else if self.repeat == Repeat::Off {
            return None;
        } else {
            self.pos = 0;
            if self.shuffle {
                self.shuffle_from(0);
            }
        }
        self.current()
    }

    /// What `next(false)` would play, or nothing if that isn't decided yet
    /// (a shuffled queue is mixed again each time it repeats).
    pub fn peek(&self) -> Option<&PathBuf> {
        if self.repeat == Repeat::One {
            return self.current();
        }
        match self.at(self.pos + 1) {
            None if self.repeat == Repeat::All && !self.shuffle => self.at(0),
            song => song,
        }
    }

    pub fn previous(&mut self) -> Option<&PathBuf> {
        if self.pos > 0 {
            self.pos -= 1;
        } else if self.repeat != Repeat::Off {
            self.pos = self.order.len().saturating_sub(1);
        }
        self.current()
    }

    pub fn play_next(&mut self, path: PathBuf) {
        self.items.push(path);
        let at = (self.pos + 1).min(self.order.len());
        self.order.insert(at, self.items.len() - 1);
    }

    pub fn add(&mut self, path: PathBuf) {
        self.items.push(path);
        self.order.push(self.items.len() - 1);
    }

    /// Takes out everything after the current song.
    pub fn clear_next(&mut self) {
        self.order.truncate(self.pos + 1);
    }

    /// Moves a waiting song to another place after the current one.
    pub fn shift(&mut self, from: usize, to: usize) {
        if from <= self.pos || from >= self.order.len() {
            return;
        }
        let song = self.order.remove(from);
        let to = to.clamp(self.pos + 1, self.order.len());
        self.order.insert(to, song);
    }

    /// Removes a song that is not playing.
    pub fn remove(&mut self, index: usize) {
        if index >= self.order.len() || index == self.pos {
            return;
        }
        self.order.remove(index);
        if index < self.pos {
            self.pos -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(n: usize) -> Vec<PathBuf> {
        (0..n).map(|i| PathBuf::from(i.to_string())).collect()
    }

    fn order(q: &Queue) -> Vec<PathBuf> {
        (0..q.len()).map(|i| q.at(i).unwrap().clone()).collect()
    }

    #[test]
    fn plays_in_order_then_stops() {
        let mut q = Queue::new(false, Repeat::Off, 5);
        q.set(paths(3), 1);
        assert_eq!(q.next(false), Some(&PathBuf::from("2")));
        assert_eq!(q.next(false), None);
        assert_eq!(q.current(), Some(&PathBuf::from("2")));
    }

    #[test]
    fn waiting_songs_can_be_moved_and_cleared() {
        let mut q = Queue::new(false, Repeat::Off, 5);
        q.set(paths(5), 1);
        q.shift(4, 2);
        q.shift(1, 3);
        q.shift(3, 0);
        q.shift(9, 2);
        assert_eq!(order(&q), ["0", "1", "2", "4", "3"].map(PathBuf::from));
        q.clear_next();
        assert_eq!(order(&q), ["0", "1"].map(PathBuf::from));
        assert_eq!(q.current(), Some(&PathBuf::from("1")));
        Queue::default().clear_next();
    }

    #[test]
    fn repeat_modes() {
        let mut q = Queue::new(false, Repeat::All, 5);
        q.set(paths(2), 1);
        assert_eq!(q.next(false), Some(&PathBuf::from("0")));
        assert_eq!(q.previous(), Some(&PathBuf::from("1")));
        q.repeat = Repeat::One;
        assert_eq!(q.next(false), Some(&PathBuf::from("1")));
        assert_eq!(q.next(true), Some(&PathBuf::from("0")));
    }

    #[test]
    fn shuffle_keeps_current_and_every_song() {
        let mut q = Queue::new(false, Repeat::Off, 99);
        q.set(paths(50), 20);
        q.set_shuffle(true);
        assert_eq!(q.current(), Some(&PathBuf::from("20")));
        assert_ne!(order(&q), paths(50));
        let mut sorted = order(&q);
        sorted.sort();
        let mut all = paths(50);
        all.sort();
        assert_eq!(sorted, all);
        q.set_shuffle(false);
        assert_eq!(order(&q), paths(50));
        assert_eq!(q.position(), 20);
    }

    #[test]
    fn editing_the_queue() {
        let mut q = Queue::new(false, Repeat::Off, 5);
        q.play_next("a".into());
        assert_eq!(q.current(), Some(&PathBuf::from("a")));
        q.add("c".into());
        q.play_next("b".into());
        assert_eq!(order(&q), ["a", "b", "c"].map(PathBuf::from));
        q.jump(2);
        q.remove(0);
        assert_eq!(q.current(), Some(&PathBuf::from("c")));
        q.remove(1);
        assert_eq!(q.len(), 2, "the playing song can't be removed");
    }

    #[test]
    fn peek_agrees_with_next() {
        for repeat in [Repeat::Off, Repeat::All, Repeat::One] {
            let mut q = Queue::new(false, repeat, 5);
            q.set(paths(3), 0);
            for _ in 0..5 {
                let peeked = q.peek().cloned();
                assert_eq!(peeked.as_ref(), q.next(false));
            }
        }
    }

    #[test]
    fn empty_queue_is_safe() {
        let mut q = Queue::new(true, Repeat::All, 5);
        q.set(vec![], 0);
        q.set_shuffle(false);
        assert_eq!(q.next(true), None);
        assert_eq!(q.previous(), None);
    }
}

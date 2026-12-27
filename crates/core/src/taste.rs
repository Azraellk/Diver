//! Learns which artists someone likes from what they finish, skip and like.
//! Everything stays on this computer.

use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;

/// A listen counts half as much after this many days, so tastes can change.
const HALF_LIFE: f32 = 21.0;
const LIKE: f32 = 2.5;
/// About two early skips without anything good to balance them.
const AVOID: f32 = -0.7;

/// One time a song was played.
#[derive(Clone, Debug, PartialEq)]
pub struct Listen {
    pub path: PathBuf,
    pub artist: String,
    /// How much of the song was heard, from 0 to 1.
    pub part: f32,
    pub days_ago: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Favourite {
    pub name: String,
    pub score: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Taste {
    /// Artists worth playing, best first.
    pub artists: Vec<Favourite>,
    /// Artists that keep being skipped.
    pub avoid: Vec<String>,
    /// Songs that were skipped more than enjoyed.
    pub tired: Vec<PathBuf>,
}

/// Skipping early counts against a song; hearing most of it counts for it.
fn worth(part: f32) -> f32 {
    if part < 0.2 {
        -0.6
    } else {
        ((part - 0.2) / 0.6).min(1.0)
    }
}

/// `liked` holds the artist of each liked song, with its path.
pub fn learn(listens: &[Listen], liked: &[(PathBuf, String)]) -> Taste {
    let mut artists: HashMap<&str, f32> = HashMap::new();
    let mut songs: HashMap<&PathBuf, f32> = HashMap::new();
    for l in listens {
        let points = worth(l.part) * 0.5_f32.powf(l.days_ago.max(0.0) / HALF_LIFE);
        *songs.entry(&l.path).or_default() += points;
        if !l.artist.is_empty() {
            *artists.entry(&l.artist).or_default() += points;
        }
    }
    for (path, artist) in liked {
        songs.insert(path, LIKE);
        if !artist.is_empty() {
            *artists.entry(artist).or_default() += LIKE;
        }
    }
    let mut taste = Taste::default();
    for (name, sum) in artists {
        if sum > 0.05 {
            // Playing one artist all week shouldn't drown out the others.
            let score = sum.ln_1p();
            taste.artists.push(Favourite { name: name.to_string(), score });
        } else if sum < AVOID {
            taste.avoid.push(name.to_string());
        }
    }
    taste
        .artists
        .sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.name.cmp(&b.name)));
    taste.avoid.sort();
    taste.tired = songs
        .into_iter()
        .filter(|&(_, points)| points < -0.3)
        .map(|(path, _)| path.clone())
        .collect();
    taste.tired.sort();
    taste
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(artist: &str, part: f32, days_ago: f32) -> Listen {
        Listen {
            path: PathBuf::from(format!("{artist} song")),
            artist: artist.into(),
            part,
            days_ago,
        }
    }

    fn names(t: &Taste) -> Vec<&str> {
        t.artists.iter().map(|a| a.name.as_str()).collect()
    }

    #[test]
    fn finishing_beats_sampling_and_skipping_avoids() {
        let t = learn(
            &[
                heard("Half", 0.5, 0.0),
                heard("Whole", 1.0, 0.0),
                heard("Skipped", 0.05, 0.0),
                heard("Skipped", 0.1, 0.0),
            ],
            &[],
        );
        assert_eq!(names(&t), ["Whole", "Half"]);
        assert_eq!(t.avoid, ["Skipped"]);
        assert_eq!(t.tired, [PathBuf::from("Skipped song")]);
    }

    #[test]
    fn one_skip_is_forgiven() {
        let t = learn(&[heard("A", 0.05, 0.0)], &[]);
        assert!(t.avoid.is_empty() && t.artists.is_empty());
    }

    #[test]
    fn recent_listening_counts_most() {
        let mut all = vec![heard("New", 1.0, 0.0), heard("New", 1.0, 1.0)];
        all.extend((0..4).map(|_| heard("Old", 1.0, 90.0)));
        assert_eq!(names(&learn(&all, &[])), ["New", "Old"]);
    }

    #[test]
    fn likes_outweigh_skips() {
        let liked = [(PathBuf::from("A song"), "A".to_string())];
        let t = learn(&[heard("A", 0.0, 0.0), heard("A", 0.0, 0.0)], &liked);
        assert_eq!(names(&t), ["A"]);
        assert!(t.tired.is_empty());
    }
}

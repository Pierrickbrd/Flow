//! When a video counts as seen: the rules, apart from what is asked and kept.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::names::Recognized;

/// Past this share of its duration a video without a marker is seen.
const SEEN_PAST: f64 = 0.9;
const DAY: i64 = 24 * 3600;
/// A marker, or the lack of one, is asked again after this long.
pub const MARKER_AGE: i64 = 30 * DAY;

/// The position past which a video of this duration is seen: where its end credits start,
/// unless that is before its half or after its end, the markers then being of another cut.
/// The client holds the same: desktop/src/seen.h.
pub fn seen_past(duration: f64, credits: Option<f64>) -> f64 {
    credits
        .filter(|at| (duration / 2.0..=duration).contains(at))
        .unwrap_or(duration * SEEN_PAST)
}

/// In seconds.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Progress {
    pub position: f64,
    pub duration: f64,
    /// How long ago the position was read, when it could not be told at once. Not given back.
    #[serde(default, skip_serializing)]
    pub age: u64,
}

impl Progress {
    /// A position within a duration that is one.
    pub fn is_possible(self) -> bool {
        self.duration.is_finite()
            && self.duration > 0.0
            && (0.0..=self.duration).contains(&self.position)
    }

    /// `credits` is where the end credits start, when known.
    pub fn is_seen(self, credits: Option<f64>) -> bool {
        self.position > seen_past(self.duration, credits)
    }
}

/// Whether what was fetched then is to be asked again. A date ahead of the clock by more than
/// a day says nothing of its age.
pub fn is_due(fetched_at: i64, now: i64) -> bool {
    !(-DAY..MARKER_AGE).contains(&now.saturating_sub(fetched_at))
}

/// What the markers of a file are kept under: a film is season 0, episode 0.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key {
    pub work: String,
    pub season: u32,
    pub episode: u32,
}

/// `what` is what the file was recognised as. None for a file of several episodes, whose credits are
/// those of its last one only.
pub fn key_of(what: &Recognized, work: &str) -> Option<Key> {
    let (season, episode) = match what {
        Recognized::Film { .. } => (0, 0),
        Recognized::Episode {
            season,
            first,
            last,
            ..
        } if first == last => (*season, *first),
        _ => return None,
    };
    Some(Key {
        work: work.to_owned(),
        season,
        episode,
    })
}

/// In seconds, from the answer of TheIntroDB.
pub fn theintrodb(answer: &Value) -> Option<f64> {
    seconds(&answer["credits"][0]["start_ms"])
}

/// In seconds, from the answer of IntroDB.
pub fn introdb(answer: &Value) -> Option<f64> {
    seconds(&answer["outro"]["start_ms"])
}

fn seconds(milliseconds: &Value) -> Option<f64> {
    let told = milliseconds.as_f64().filter(|&told| told > 0.0);
    told.map(|told| told / 1000.0)
}

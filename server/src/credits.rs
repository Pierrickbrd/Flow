//! Where the end credits start, asked of TheIntroDB then of IntroDB. Neither takes a key, and
//! neither is ever given that of TMDB. Blocking, as `tmdb`.

use std::{
    sync::{Mutex, PoisonError},
    thread,
    time::Duration,
};

use serde_json::Value;
use ureq::Agent;

use crate::{
    markers,
    matching::Kind,
    tmdb::{Error, TIMEOUT, agent, read},
};

/// A service that refuses everyone, or cannot be reached, is not asked before this long.
const PAUSE: Duration = Duration::from_secs(300);
/// As many failures in a row, each of one video, are the service's own.
const FAILURES: u32 = 3;

/// Where the services are. Anything but the default is for the tests: no setting changes it.
pub struct Base {
    pub theintrodb: String,
    pub introdb: String,
    /// Waited before each request.
    pub gap: Duration,
    /// Of each request.
    pub timeout: Duration,
}

impl Default for Base {
    fn default() -> Self {
        Self {
            theintrodb: "https://api.theintrodb.org".into(),
            introdb: "https://api.introdb.app".into(),
            // 25 in 10 s, under the 30 TheIntroDB allows.
            gap: Duration::from_millis(400),
            timeout: TIMEOUT,
        }
    }
}

/// A film, or one episode of a series.
pub struct Media<'a> {
    pub kind: Kind,
    pub tmdb: u64,
    /// Of the film or of the series; IntroDB knows nothing else.
    pub imdb: Option<&'a str>,
    pub season: u32,
    pub episode: u32,
}

#[derive(Debug, PartialEq)]
pub enum Found {
    /// In seconds.
    Marker(f64),
    /// Those asked answered, and none knows.
    Nothing,
    /// No marker, but not everyone could say: asked again sooner.
    Partly,
    /// None could answer.
    Unasked,
}

/// What a service said of one request.
enum Said {
    /// Null when it does not know the video.
    Answer(Value),
    /// Not of this one, for a reason that is its alone: the next ones are still asked.
    Failed,
    /// It is not asked, or answers nobody.
    Nothing,
}

struct Service {
    name: &'static str,
    base: String,
    agent: Agent,
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// In seconds since 1970.
    not_before: i64,
    /// Since the last answer.
    failures: u32,
}

impl Service {
    fn new(name: &'static str, base: String, timeout: Duration) -> Self {
        Self {
            name,
            agent: agent(&base, timeout),
            base,
            held: Mutex::default(),
        }
    }

    fn ask(
        &self,
        path: &str,
        query: &[(&str, &str)],
        gap: Duration,
        now: i64,
        log: fn(&str),
    ) -> Said {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if now < held.not_before {
            return Said::Nothing;
        }
        thread::sleep(gap);
        let answer = self
            .agent
            .get(format!("{}{path}", self.base))
            .query_pairs(query.iter().copied())
            .call()
            .map_err(Error::from)
            .and_then(read)
            .and_then(|body| serde_json::from_slice(&body).map_err(|_| Error::Unreadable));
        let error = match answer {
            // A 404 is how a video is not known.
            Ok(answer) => {
                held.failures = 0;
                return Said::Answer(answer);
            }
            Err(Error::Status(404)) => {
                held.failures = 0;
                return Said::Answer(Value::Null);
            }
            Err(error) => error,
        };
        log(&error.told_of(self.name));
        let (said, told) = match error {
            Error::Busy(told) => (Said::Nothing, told),
            Error::Status(401 | 403) | Error::Unreachable(_) => (Said::Nothing, None),
            _ => {
                held.failures += 1;
                if held.failures < FAILURES {
                    return Said::Failed;
                }
                (Said::Failed, None)
            }
        };
        let wait = told.map_or(PAUSE, |told| told.max(PAUSE));
        held.not_before = now.saturating_add_unsigned(wait.as_secs());
        said
    }
}

pub struct Credits {
    first: Service,
    second: Service,
    gap: Duration,
}

impl Credits {
    pub fn new(base: Base) -> Self {
        Self {
            first: Service::new("TheIntroDB", base.theintrodb, base.timeout),
            second: Service::new("IntroDB", base.introdb, base.timeout),
            gap: base.gap,
        }
    }

    pub fn find(&self, media: &Media, now: i64, log: fn(&str)) -> Found {
        let tmdb = media.tmdb.to_string();
        let season = media.season.to_string();
        let episode = media.episode.to_string();
        let numbers = [("season", &*season), ("episode", &*episode)];
        let numbers: &[_] = match media.kind {
            Kind::Movie => &[],
            Kind::Show => &numbers,
        };

        let query = [&[("tmdb_id", &*tmdb)], numbers].concat();
        let first = self.first.ask("/v3/media", &query, self.gap, now, log);
        if let Said::Answer(answer) = &first
            && let Some(at) = markers::theintrodb(answer)
        {
            return Found::Marker(at);
        }
        let second = media.imdb.map(|imdb| {
            let mut query = [&[("imdb_id", imdb)], numbers].concat();
            if media.kind == Kind::Movie {
                query.push(("is_movie", "true"));
            }
            self.second.ask("/segments", &query, self.gap, now, log)
        });
        if let Some(Said::Answer(answer)) = &second
            && let Some(at) = markers::introdb(answer)
        {
            return Found::Marker(at);
        }
        let asked = [Some(first), second];
        let asked = || asked.iter().flatten();
        if asked().all(|said| matches!(said, Said::Nothing)) {
            Found::Unasked
        } else if asked().all(|said| matches!(said, Said::Answer(_))) {
            Found::Nothing
        } else {
            Found::Partly
        }
    }
}

//! What TMDB is asked. Blocking: asked from a thread of its own, never from a route.

use std::{
    collections::VecDeque,
    fmt,
    fs::File,
    io::{self, Read},
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use serde_json::Value;
use ureq::{
    Agent,
    http::header,
    tls::{TlsConfig, TlsProvider},
};

use crate::{
    matching::Kind,
    token_rule::{TOKEN_BYTES, is_token},
};

/// `MASKED` and `MASK`, written by build.rs: both empty when the build was given no token.
/// Masking keeps the token from being read in the program; it is no protection against whoever
/// runs it under a debugger, which nothing in a program can be.
mod built {
    include!(concat!(env!("OUT_DIR"), "/tmdb_token.rs"));
}

/// More than any answer or image, and little enough to hold in memory.
const LIMIT: u64 = 8 * 1024 * 1024;
/// A small poster weighs some twenty kilobytes.
const POSTER_LIMIT: u64 = 1024 * 1024;
/// The posters of the last ten searches, twenty results each.
const OFFERED: usize = 200;
pub(crate) const TIMEOUT: Duration = Duration::from_secs(30);
/// No wait TMDB asks for is longer, and a caller can add it to the time without overflowing.
const LONGEST_WAIT: u64 = 3600;
/// shortcut: French for everyone, until a profile has a language.
pub(crate) const FRENCH: &str = "fr-FR";
const LANGUAGE: (&str, &str) = ("language", FRENCH);

/// Never printed: neither `Debug` nor `Display`.
pub struct Token(String);

impl Token {
    fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        is_token(text).then(|| Self(text.to_owned()))
    }
}

/// The token of the file `tmdb-token` of the data folder first, else the one of the build.
/// A file that is refused is passed over: `written_token` says why.
pub fn token(data: &Path) -> Option<Token> {
    written_token(data).ok().flatten().or_else(built_token)
}

/// The token of the file, `None` when there is no file. The error never quotes the file.
pub fn written_token(data: &Path) -> io::Result<Option<Token>> {
    let file = match File::open(data.join("tmdb-token")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        opened => opened?,
    };
    let mut written = String::new();
    file.take(TOKEN_BYTES as u64).read_to_string(&mut written)?;
    // Filling the buffer, it may have been cut: once trimmed, a part could pass for a token.
    let whole = Some(&written).filter(|written| written.len() < TOKEN_BYTES);
    let refused = || io::Error::new(io::ErrorKind::InvalidData, "tmdb-token holds no token");
    whole
        .and_then(|written| Token::read(written))
        .map(Some)
        .ok_or_else(refused)
}

fn built_token() -> Option<Token> {
    // Unseen by the compiler, which would otherwise write the token out unmasked.
    let mask = std::hint::black_box(built::MASK);
    let bytes = built::MASKED.iter().zip(mask).map(|(byte, by)| byte ^ by);
    Token::read(&String::from_utf8_lossy(&bytes.collect::<Vec<_>>()))
}

/// Where TMDB is. Anything but the default is for the tests: no setting changes it.
pub struct Base {
    pub api: String,
    /// Another host, which is not given the token.
    pub images: String,
}

impl Default for Base {
    fn default() -> Self {
        Self {
            api: "https://api.themoviedb.org".into(),
            images: "https://image.tmdb.org/t/p".into(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// HTTP 429, and how long TMDB says to wait, when it says it in seconds.
    Busy(Option<Duration>),
    Status(u16),
    Unreachable(String),
    /// Asked, and no whole answer in time.
    TimedOut,
    TooLarge,
    Unreadable,
    /// Not asked: it would have changed the address.
    BadName,
}

impl Error {
    /// What happened with this service: the markers are asked of others in the same way.
    pub(crate) fn told_of(&self, service: &str) -> String {
        match self {
            Self::Busy(_) => format!("{service} asks to wait"),
            Self::Status(status) => format!("{service} answered {status}"),
            Self::Unreachable(why) => format!("{service} cannot be reached: {why}"),
            Self::TimedOut => format!("{service} did not answer in time"),
            Self::TooLarge => format!("the answer of {service} is too large"),
            Self::Unreadable => format!("the answer of {service} is not JSON"),
            Self::BadName => format!("not the name of an image of {service}"),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.told_of("TMDB"))
    }
}

impl std::error::Error for Error {}

impl From<ureq::Error> for Error {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::BodyExceedsLimit(_) => Self::TooLarge,
            ureq::Error::Timeout(_) => Self::TimedOut,
            other => Self::Unreachable(other.to_string()),
        }
    }
}

/// A client for `base`, which follows no redirection and leaves the statuses to `read`.
pub(crate) fn agent(base: &str, timeout: Duration) -> Agent {
    // Deprecated for its lack of post-quantum exchange, which nothing sent here calls for.
    #[expect(deprecated)]
    let ring = rustls::crypto::ring::default_provider();
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        // ring, which builds with musl-gcc alone; the default of ureq needs more.
        .unversioned_rustls_crypto_provider(Arc::new(ring))
        .build();
    let mut config = Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(timeout))
        // Read here, for `Retry-After`.
        .http_status_as_error(false)
        // The token goes where it was told to, and nowhere a redirection says.
        .max_redirects(0)
        .max_redirects_will_error(false);
    // A plain address is a stand-in of the tests, which the proxy of the machine must not
    // get between; the services, over HTTPS, are reached through it.
    if base.starts_with("http://") {
        config = config.proxy(None);
    }
    config.build().into()
}

pub struct Tmdb {
    agent: Agent,
    token: Token,
    base: Base,
    /// The posters the last searches gave, the oldest first.
    offered: Mutex<VecDeque<String>>,
}

impl Tmdb {
    pub fn new(token: Token, base: Base) -> Self {
        let agent = agent(&base.api, TIMEOUT);
        Self {
            agent,
            token,
            base,
            offered: Mutex::default(),
        }
    }

    /// `year` is the one of the release, or of the first episode: TMDB holds to it.
    pub fn search(
        &self,
        kind: Kind,
        title: &str,
        year: Option<u32>,
        language: &str,
        page: u32,
    ) -> Result<Value, Error> {
        let year = year.map(|year| year.to_string());
        let page = (page > 1).then(|| page.to_string());
        let year_name = match kind {
            Kind::Movie => "primary_release_year",
            Kind::Show => "first_air_date_year",
        };
        let mut query = vec![("language", language), ("query", title)];
        query.extend(year.as_deref().map(|year| (year_name, year)));
        query.extend(page.as_deref().map(|page| ("page", page)));
        self.ask(&format!("search/{}", kind.as_str()), &query)
    }

    pub fn movie(&self, id: u64) -> Result<Value, Error> {
        self.details(&format!("movie/{id}"), "release_dates")
    }

    pub fn show(&self, id: u64) -> Result<Value, Error> {
        self.details(&format!("tv/{id}"), "content_ratings")
    }

    pub fn season(&self, show: u64, number: u32) -> Result<Value, Error> {
        self.ask(&format!("tv/{show}/season/{number}"), &[LANGUAGE])
    }

    /// `name` as a document gives it, with or without its leading slash.
    pub fn image(&self, size: &str, name: &str) -> Result<Vec<u8>, Error> {
        self.image_within(LIMIT, size, name)
    }

    /// As small as a list of results shows it.
    pub fn poster(&self, name: &str) -> Result<Vec<u8>, Error> {
        self.image_within(POSTER_LIMIT, "w185", name)
    }

    /// Remembers the posters a search gave, in place of the oldest.
    pub fn offer<'a>(&self, posters: impl IntoIterator<Item = &'a str>) {
        let mut offered = self.offered.lock().unwrap_or_else(PoisonError::into_inner);
        for poster in posters {
            offered.retain(|name| name != poster);
            offered.push_back(poster.to_owned());
            if offered.len() > OFFERED {
                offered.pop_front();
            }
        }
    }

    /// Whether a recent search gave it.
    pub fn offered(&self, poster: &str) -> bool {
        let offered = self.offered.lock().unwrap_or_else(PoisonError::into_inner);
        offered.iter().any(|name| name == poster)
    }

    fn image_within(&self, limit: u64, size: &str, name: &str) -> Result<Vec<u8>, Error> {
        let name = name.strip_prefix('/').unwrap_or(name);
        if !is_size(size) || !is_image_name(name) {
            return Err(Error::BadName);
        }
        let url = format!("{}/{size}/{name}", self.base.images);
        read_within(limit, self.agent.get(url).call()?)
    }

    /// `ratings` names the certifications, which a film and a series do not call alike.
    fn details(&self, path: &str, ratings: &str) -> Result<Value, Error> {
        let appended = format!("credits,external_ids,images,{ratings}");
        let query = [
            LANGUAGE,
            ("append_to_response", appended.as_str()),
            // Without it `language` leaves only the French images, and most logos are not.
            ("include_image_language", "fr,en,null"),
        ];
        self.ask(path, &query)
    }

    fn ask(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, Error> {
        let answer = self
            .agent
            .get(format!("{}/3/{path}", self.base.api))
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token.0))
            .query_pairs(query.iter().copied())
            .call()?;
        serde_json::from_slice(&read(answer)?).map_err(|_| Error::Unreadable)
    }
}

/// `w500`: a width.
fn is_size(size: &str) -> bool {
    size.strip_prefix('w')
        .is_some_and(|width| !width.is_empty() && width.bytes().all(|b| b.is_ascii_digit()))
}

/// The name of an image of TMDB, and of the file it is kept in: `^[A-Za-z0-9]{1,64}\.(jpg|png)$`.
pub fn is_image_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        (1..=64).contains(&stem.len())
            && stem.bytes().all(|byte| byte.is_ascii_alphanumeric())
            && matches!(extension, "jpg" | "png")
    })
}

/// The body of an answer that is one, and no larger than `LIMIT`.
pub(crate) fn read(answer: ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, Error> {
    read_within(LIMIT, answer)
}

fn read_within(limit: u64, mut answer: ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, Error> {
    match answer.status().as_u16() {
        200 => Ok(answer.body_mut().with_config().limit(limit).read_to_vec()?),
        429 => {
            let told = answer.headers().get(header::RETRY_AFTER);
            // shortcut: a date is not read, the caller then waits its own delay.
            let seconds = told.and_then(|value| value.to_str().ok()?.parse::<u64>().ok());
            let wait = seconds.map(|told| Duration::from_secs(told.min(LONGEST_WAIT)));
            Err(Error::Busy(wait))
        }
        status => Err(Error::Status(status)),
    }
}

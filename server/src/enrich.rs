//! Completes what the list has seen with what TMDB says of it, images included, then with where
//! the end credits start, one request after the other, on a thread of its own: no answer waits
//! for it.

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    ops::Bound::{Excluded, Unbounded},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{
    credits::{Credits, Found, Media},
    document::{Category, Document, candidates, has_seasons, pages, season_list},
    images::Images,
    markers::{self, Key, MARKER_AGE, key_of},
    matching::{
        Choice, Held, Kind, Match, Name, Step, choose, held_by_name, is_stale, name_of, next_step,
        oldest_kept, parse_work, settled_names, work_id,
    },
    names::recognize,
    store::{Store, StoreError},
    tmdb::{self, Tmdb},
};

/// After a failure, nothing is asked before this long.
const PAUSE: Duration = Duration::from_secs(300);
/// A video some service could not answer for is asked again after this long.
const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);
/// A pass is made even when no list is asked for: what expires must be dropped.
const DAY: Duration = Duration::from_secs(24 * 3600);
/// French first, which the titles are kept in; then English, which many files are named in.
const LANGUAGES: [&str; 2] = [tmdb::FRENCH, "en-US"];
/// More series of one title than this are not told apart by their seasons.
const NAMESAKES: usize = 5;
/// shortcut: a homonym past these pages of results, sorted by popularity, is not seen. To lift
/// if one is taken for another.
const PAGES: u32 = 5;

pub struct Enricher {
    pub store: Arc<Store>,
    pub images: Images,
    /// None without a token: what was kept still expires.
    pub tmdb: Option<Tmdb>,
    /// None asks for no marker: only `main` gives the real services.
    pub credits: Option<Credits>,
    pub log: fn(&str),
    /// The name the last pass stopped at: the next one starts after it, so that a work TMDB
    /// always fails on does not keep the others waiting for ever.
    stalled: Mutex<Option<Name>>,
    /// The names a pass stopped at: they go ahead of the others no more, or two that always
    /// fail would keep a whole library from being asked again.
    failed: Mutex<BTreeSet<Name>>,
    /// The images TMDB did not give: not asked again at each list.
    // shortcut: until the server restarts; a work fetched again may name others anyway.
    refused: Mutex<BTreeSet<String>>,
    /// As `stalled`, for the images.
    stalled_image: Mutex<Option<String>>,
}

impl Enricher {
    pub fn new(store: Arc<Store>, images: Images, tmdb: Option<Tmdb>, log: fn(&str)) -> Self {
        Self {
            store,
            images,
            tmdb,
            credits: None,
            log,
            stalled: Mutex::new(None),
            failed: Mutex::default(),
            refused: Mutex::default(),
            stalled_image: Mutex::new(None),
        }
    }

    /// Runs on a thread of its own from now on. A message, which never waits, asks for a pass.
    pub fn spawn(self) -> SyncSender<()> {
        // One pass asked for is enough, whatever the number of lists.
        let (wake, wakes) = sync_channel(1);
        thread::spawn(move || self.run(wakes, thread::sleep));
        wake
    }

    /// A pass at once, then at each wake, until nobody can wake it. A wake that comes during
    /// one has it start over, from between two images or two markers: what it was woken for,
    /// a correction or a new film, does not wait for the others. So does a failure, once the
    /// pause has passed.
    pub fn run(&self, wakes: Receiver<()>, pause: impl Fn(Duration)) {
        loop {
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            let now = now.map_or(0, |now| now.as_secs().cast_signed());
            let woken = Cell::new(false);
            let waiting = || {
                woken.set(woken.get() || wakes.try_recv().is_ok());
                woken.get()
            };
            // A panic, said by its hook, must not end every later pass.
            let passed = catch_unwind(AssertUnwindSafe(|| self.pass_unless(now, &waiting)));
            let over = if let Err(wait) = passed.unwrap_or(Err(PAUSE)) {
                pause(wait);
                wakes.try_recv() == Err(TryRecvError::Disconnected)
            } else {
                !woken.get() && wakes.recv_timeout(DAY) == Err(RecvTimeoutError::Disconnected)
            };
            if over {
                return;
            }
        }
    }

    /// Every name the list has seen, once. An error stops it, and says how long not to start
    /// over; what was done stays done.
    pub fn pass(&self, now: i64) -> Result<(), Duration> {
        self.pass_unless(now, &|| false)
    }

    /// `pass`, left once `woken` says so.
    fn pass_unless(&self, now: i64, woken: &dyn Fn() -> bool) -> Result<(), Duration> {
        self.complete(now, woken).map_err(|error| {
            (self.log)(&format!("the works could not be completed: {error}"));
            wait_after(&error)
        })
    }

    fn complete(&self, now: i64, woken: &dyn Fn() -> bool) -> Result<(), StoreError> {
        // `now` is that of the start: what comes late in a long pass counts the time since.
        let started = Instant::now();
        self.store.drop_works_before(oldest_kept(now))?;
        // What is kept of TMDB expires whole: its images go with it.
        let wanted = self.wanted_images()?;
        let wanted = wanted.keys().map(String::as_str).collect();
        // A file that cannot be removed must not stop what is asked of TMDB.
        if let Err(error) = self.images.keep_only(&wanted, oldest_kept(now)) {
            (self.log)(&format!("the images could not be removed: {error}"));
        }
        // Markers after TMDB, whose works they are of; whether or not it could be asked.
        let completed = self
            .tmdb
            .as_ref()
            .map_or(Ok(()), |tmdb| self.complete_works(tmdb, now, woken));
        // A pass that failed is not started over for a wake: the markers go on to their end,
        // or a failure that lasts would leave only a few of them at each pause.
        let stop = || completed.is_ok() && woken();
        let marked = self.complete_markers(now, started, &stop);
        completed.and(marked)
    }

    fn complete_works(
        &self,
        tmdb: &Tmdb,
        now: i64,
        woken: &dyn Fn() -> bool,
    ) -> Result<(), StoreError> {
        let named = self.complete_names(tmdb, now);
        // Even after a name that failed, or one that always does would leave them waiting;
        // not when TMDB asks to wait.
        let told_to_wait = named
            .as_ref()
            .is_err_and(|error| matches!(error.downcast_ref(), Some(tmdb::Error::Busy(_))));
        if !told_to_wait && let Err(images) = self.fetch_images(tmdb, now, woken) {
            let Err(names) = named else {
                return Err(images);
            };
            // The longer wait is the one to hold to.
            if wait_after(&images) > wait_after(&names) {
                (self.log)(&format!("the names could not be completed: {names}"));
                return Err(images);
            }
            (self.log)(&format!("the images could not be fetched: {images}"));
            return Err(names);
        }
        named
    }

    /// Asks where the credits start of each film and episode there is whose work is kept.
    fn complete_markers(
        &self,
        now: i64,
        started: Instant,
        woken: &dyn Fn() -> bool,
    ) -> Result<(), StoreError> {
        let Some(credits) = &self.credits else {
            return Ok(());
        };
        for (key, kind, tmdb) in self.marked()? {
            let dated = self.store.marker_fetched_at(&key)?;
            if dated.is_some_and(|at| !markers::is_due(at, now)) {
                continue;
            }
            let imdb = self.store.work(&key.work)?;
            let imdb = imdb.and_then(|kept| kept.document.imdb_id.clone());
            let media = Media {
                kind,
                tmdb,
                imdb: imdb.as_deref(),
                season: key.season,
                episode: key.episode,
            };
            // A wait a service asks for starts when it asks.
            let now = now.saturating_add_unsigned(started.elapsed().as_secs());
            match credits.find(&media, now, self.log) {
                Found::Marker(at) => self.store.save_marker(&key, Some(at), now)?,
                Found::Nothing => self.store.save_marker(&key, None, now)?,
                Found::Partly => {
                    let week = WEEK.as_secs().cast_signed();
                    self.store.date_marker(&key, now - MARKER_AGE + week)?;
                }
                // Nothing was asked: to stop here would start over at this same one.
                Found::Unasked => continue,
            }
            // After one, so that a pass always gets somewhere.
            if woken() {
                break;
            }
        }
        Ok(())
    }

    /// The films and episodes there are whose work is kept, with what TMDB names them by.
    fn marked(&self) -> Result<BTreeSet<(Key, Kind, u64)>, StoreError> {
        let paths = self.store.present_paths()?;
        let works = self
            .store
            .works_of(paths.iter().map(|path| name_of(path)))?;
        let keys = paths.iter().zip(works).filter_map(|(path, work)| {
            let (work, _) = work?;
            let (kind, tmdb) = parse_work(&work)?;
            Some((key_of(&recognize(path), &work)?, kind, tmdb))
        });
        Ok(keys.collect())
    }

    /// The images of the works that are kept and that a name leads to, with their widths.
    fn wanted_images(&self) -> Result<BTreeMap<String, &'static str>, StoreError> {
        let classified = self.store.classified()?;
        let works: BTreeSet<String> = classified.into_values().map(|(work, _)| work).collect();
        let mut wanted = BTreeMap::new();
        for work in works {
            if let Some(kept) = self.store.work(&work)? {
                let images = kept.document.images();
                wanted.extend(images.map(|(size, name)| (name.to_owned(), size)));
            }
        }
        Ok(wanted)
    }

    /// Those that are not on the disk, or have been for too long.
    fn fetch_images(
        &self,
        tmdb: &Tmdb,
        now: i64,
        woken: &dyn Fn() -> bool,
    ) -> Result<(), StoreError> {
        let mut refused = self.refused.lock().unwrap_or_else(PoisonError::into_inner);
        let mut stalled = self
            .stalled_image
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let wanted = self.wanted_images()?;
        let after = stalled.take();
        let from = after.as_ref().map_or(Unbounded, Excluded);
        let wrapped = after
            .iter()
            .flat_map(|after| wanted.range(..=after.clone()));
        for (name, size) in wanted.range::<String, _>((from, Unbounded)).chain(wrapped) {
            let fetched = self.images.fetched_at(name);
            if fetched.is_some_and(|at| !is_stale(at, now)) || refused.contains(name) {
                continue;
            }
            match tmdb.image(size, name) {
                Ok(bytes) if bytes.is_empty() => {
                    (self.log)(&format!("{name}: TMDB sent nothing"));
                    refused.insert(name.clone());
                }
                Ok(bytes) => self.images.save(name, &bytes, now)?,
                // The images are on another host, given no token: any refusal is of this one.
                Err(error @ (tmdb::Error::Status(..=428 | 430..=499) | tmdb::Error::TooLarge)) => {
                    (self.log)(&format!("{name}: {error}"));
                    refused.insert(name.clone());
                }
                Err(error) => {
                    *stalled = Some(name.clone());
                    return Err(error.into());
                }
            }
            if woken() {
                break;
            }
        }
        Ok(())
    }

    fn complete_names(&self, tmdb: &Tmdb, now: i64) -> Result<(), StoreError> {
        let paths = self.store.present_paths()?;
        let found = settled_names(
            paths.iter().map(|path| name_of(path)),
            &self.store.corrected()?,
        );
        let names = held_by_name(&paths, found);
        // A second identifier under a title: what the first gave it no longer holds.
        for name in names.keys() {
            if name.tmdb.is_some() && !name.is_alone(names.keys()) {
                self.store.forget_copy(name)?;
                self.store.mark_shared(name)?;
            }
        }
        let mut stalled = self.stalled.lock().unwrap_or_else(PoisonError::into_inner);
        let after = stalled.take();
        let from = after.as_ref().map_or(Unbounded, Excluded);
        let wrapped = after.iter().flat_map(|after| names.range(..=after));
        let mut order: Vec<&Name> = (names.range((from, Unbounded)).chain(wrapped))
            .map(|(name, _)| name)
            .collect();
        // Those without a work first: a new film does not wait for a library asked again.
        let classified = self.store.classified()?;
        let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
        order.sort_by_key(|name| classified.contains_key(name) || failed.contains(name));
        let mut tried = BTreeSet::new();
        let mut last = after.clone();
        for name in order {
            // A correction made meanwhile goes first: it does not wait for the other names.
            for (corrected, work) in self.store.awaiting()? {
                if !names.contains_key(&corrected) || !tried.insert((corrected.clone(), work)) {
                    continue;
                }
                if let Err(error) = self.attempt(tmdb, &corrected, &names, now) {
                    // Nothing more is asked when TMDB says to wait, or refuses the token.
                    if matches!(
                        error.downcast_ref(),
                        Some(tmdb::Error::Busy(_) | tmdb::Error::Status(401 | 403))
                    ) {
                        *stalled = last;
                        return Err(error);
                    }
                    // It may be this work alone: the others waiting are left for later, and the
                    // next name has its turn.
                    (self.log)(&format!("{:?}: {error}", corrected.title));
                    break;
                }
            }
            if let Err(error) = self.attempt(tmdb, name, &names, now) {
                *stalled = Some(name.clone());
                failed.insert(name.clone());
                return Err(error);
            }
            last = Some(name.clone());
        }
        Ok(())
    }

    /// `complete_one`, whose failure is kept on the name when it is of this one alone.
    fn attempt(
        &self,
        tmdb: &Tmdb,
        name: &Name,
        names: &BTreeMap<Name, Held>,
        now: i64,
    ) -> Result<(), StoreError> {
        let found = self.store.matched(name)?;
        match self.complete_one(tmdb, name, found.as_ref(), names, now) {
            Err(error) if is_of_this_one(&error) => {
                // Quoted: a title comes from a file's name, and may hold a newline.
                (self.log)(&format!("{:?}: {error}", name.title));
                let tried = found.and_then(|found| found.work);
                self.store.note_failure(name, tried.as_deref(), now)?;
                Ok(())
            }
            done => done,
        }
    }

    fn complete_one(
        &self,
        tmdb: &Tmdb,
        name: &Name,
        existing: Option<&Match>,
        names: &BTreeMap<Name, Held>,
        now: i64,
    ) -> Result<(), StoreError> {
        let (work, searched) = match next_step(existing, now) {
            Step::Leave => return Ok(()),
            Step::Have(work) => (Some(work.to_owned()), false),
            Step::Search => {
                let id = match name.tmdb {
                    Some(id) => Some(id),
                    None => match search(tmdb, name)? {
                        Choice::One(id) => Some(id),
                        Choice::Doubt(ids) => names
                            .get(name)
                            .map_or(Ok(None), |held| tell_apart(tmdb, &ids, held))?,
                        Choice::Nothing => None,
                    },
                };
                (id.map(|id| work_id(name.kind, id)), true)
            }
        };
        if let Some(work) = &work
            && !self.have(tmdb, work, now)?
        {
            self.store.save_match(name, None, now)?;
            self.store.note_failure(name, Some(work), now)?;
            return Ok(());
        }
        // After the work is kept: a match never leads to one that was not fetched.
        if searched {
            self.store.save_match(name, work.as_deref(), now)?;
        }
        // The title of a series keeps the work its identifier gave: the one file that names
        // it may leave.
        if let Some(work) = &work
            && !existing.is_some_and(|found| found.manual)
            && name.kind == Kind::Show
            && name.tmdb.is_some()
            && name.is_alone(names.keys())
        {
            self.store.save_copy(name, work, now)?;
        }
        Ok(())
    }

    /// Fetches a work unless it is kept, current and fresh. False when TMDB has no such work.
    fn have(&self, tmdb: &Tmdb, work: &str, now: i64) -> Result<bool, StoreError> {
        // One that cannot be read back is as good as not there.
        let kept = self.store.work(work)?;
        if kept.is_some_and(|kept| kept.is_current() && !is_stale(kept.fetched_at, now)) {
            return Ok(true);
        }
        let Some((kind, id)) = parse_work(work) else {
            return Ok(false);
        };
        let details = match kind {
            Kind::Movie => tmdb.movie(id),
            Kind::Show => tmdb.show(id),
        };
        let Some(details) = found(details)? else {
            return Ok(false);
        };
        let mut document = Document::of(&details).ok_or(tmdb::Error::Unreadable)?;
        if kind == Kind::Show {
            for (number, title) in season_list(&details) {
                let answer = found(tmdb.season(id, number))?.unwrap_or_default();
                document.add_season(number, title, &answer);
            }
        }
        let category = Category::of(kind, &details);
        self.store.save_work(work, category, &document, now)?;
        Ok(true)
    }
}

/// How long not to start over after this error: what TMDB asks, when it is longer.
fn wait_after(error: &StoreError) -> Duration {
    match error.downcast_ref() {
        Some(tmdb::Error::Busy(Some(told))) => PAUSE.max(*told),
        _ => PAUSE,
    }
}

/// In each language, with the year first, which TMDB then holds to; without it if that finds
/// nothing, for a year one off. A doubt ends the search.
fn search(tmdb: &Tmdb, name: &Name) -> Result<Choice, tmdb::Error> {
    let years = [name.year, None];
    let years = &years[..1 + usize::from(name.year.is_some())];
    for language in LANGUAGES {
        for &year in years {
            let mut found = Vec::new();
            for page in 1..=PAGES {
                let answer = tmdb.search(name.kind, &name.title, year, language, page)?;
                found.extend(candidates(&answer));
                // With a year TMDB holds to, the homonyms are on the first page.
                if year.is_some() || u64::from(page) >= pages(&answer) {
                    break;
                }
            }
            let choice = choose(&name.title, name.year, &found);
            if choice != Choice::Nothing {
                return Ok(choice);
            }
        }
    }
    Ok(Choice::Nothing)
}

/// Of several series of one title, the only one that has every season and episode held.
fn tell_apart(tmdb: &Tmdb, ids: &[u64], held: &Held) -> Result<Option<u64>, tmdb::Error> {
    // A film holds no season.
    if held.is_empty() || ids.len() > NAMESAKES {
        return Ok(None);
    }
    let mut left = Vec::new();
    for &id in ids {
        if found(tmdb.show(id))?.is_some_and(|details| has_seasons(&details, held)) {
            left.push(id);
        }
    }
    Ok(match left[..] {
        [id] => Some(id),
        _ => None,
    })
}

/// `None` for what TMDB does not have.
fn found<T>(answer: Result<T, tmdb::Error>) -> Result<Option<T>, tmdb::Error> {
    match answer {
        Err(tmdb::Error::Status(404)) => Ok(None),
        answer => answer.map(Some),
    }
}

/// Whether the next name may well succeed where this one failed: not when TMDB is away, asks
/// to wait or refuses the token, nor when the database fails.
fn is_of_this_one(error: &StoreError) -> bool {
    match error.downcast_ref() {
        Some(tmdb::Error::Status(status)) => !matches!(status, 401 | 403 | 429 | 500..),
        Some(tmdb::Error::TooLarge | tmdb::Error::Unreadable | tmdb::Error::BadName) => true,
        Some(tmdb::Error::Busy(_) | tmdb::Error::Unreachable(_) | tmdb::Error::TimedOut) | None => {
            false
        }
    }
}

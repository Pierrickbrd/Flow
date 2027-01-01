//! What a video is, from its path alone: nothing is opened, nothing is asked of anyone.

use std::{ops::RangeInclusive, path::Path};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recognized {
    Film {
        title: String,
        year: u32,
    },
    Episode {
        series: String,
        year: Option<u32>,
        /// 0 for the specials.
        season: u32,
        first: u32,
        /// Equal to `first` unless the file holds several.
        last: u32,
        title: Option<String>,
    },
    Unknown,
}

const YEARS: RangeInclusive<u32> = 1900..=2099;

/// Where a title stops in a bare name. "web" alone is not here: it may be part of a title.
const RELEASE_WORDS: [&str; 33] = [
    "480p", "576p", "720p", "1080i", "1080p", "2160p", "4k", "uhd", "hdr", "hdr10", "8bit",
    "10bit", "x264", "x265", "h264", "h265", "hevc", "av1", "bluray", "bdrip", "brrip", "dvdrip",
    "hdtv", "remux", "web-dl", "webdl", "webrip", "repack", "multi", "vostfr", "6ch", "5.1", "7.1",
];

/// Skipped only right after "S01E02", and only so written: "The French Cup" is a title.
const RELEASE_TAGS: [&str; 13] = [
    "FRENCH",
    "TRUEFRENCH",
    "SUBFRENCH",
    "VFF",
    "VFI",
    "VFQ",
    "VF",
    "VO",
    "MULTi",
    "MULTI",
    "PROPER",
    "WEB",
    "2.0",
];

/// The furthest "S01E02-09" goes without an "E": beyond, the number is something else.
const LONGEST_BARE_RANGE: u32 = 10;

type Series = (String, Option<u32>);

/// The episodes a name gives, and what stands on either side of them.
struct Numbered<'a> {
    before: &'a str,
    season: u32,
    first: u32,
    last: u32,
    after: &'a str,
}

/// The name of a file without its extension, for display only: what is not UTF-8 is replaced.
pub fn bare(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// The folder of a file, empty at the root of the media folder, which `relative` is below. For
/// display only, as `bare`.
pub fn folder(relative: &Path) -> String {
    let folder = relative.parent().unwrap_or(Path::new(""));
    folder.to_string_lossy().into_owned()
}

/// `relative` is the path below the media folder, with the extension.
pub fn recognize(relative: &Path) -> Recognized {
    let name = readable(relative.file_stem().map(Path::new));
    let parent = relative.parent();
    let folder = readable(parent);
    let season = season_of(&folder);
    // Only above a season is a folder known to be a series: elsewhere it may be "tv". It then
    // decides alone, year included: its files may be named in several ways, and would
    // otherwise make several series.
    let above = season
        .and(parent)
        .and_then(Path::parent)
        .and_then(|above| series_of_folder(&readable(Some(above))));
    let numbered = marked(&name).or_else(|| dashed(&name, season?, above.as_ref()));
    if let Some(numbered) = numbered {
        return above
            .or_else(|| series_of_file(numbered.before))
            .or_else(|| dated(parenthesised_year(&folder)))
            .map_or(Recognized::Unknown, |series| episode(series, &numbered));
    }
    parenthesised_year(&folder)
        .or_else(|| parenthesised_year(&name))
        .or_else(|| bare_year(&name))
        .map_or(Recognized::Unknown, |(title, year)| Recognized::Film {
            title,
            year,
        })
}

/// The identifier of TMDB written in a name, "[tmdbid-123]", or else in a folder above it,
/// the closest first. One the database cannot hold is none.
pub fn tmdb_id(relative: &Path) -> Option<u64> {
    relative.components().rev().find_map(|part| {
        let part = part.as_os_str().to_string_lossy().to_ascii_lowercase();
        let (_, after) = part.split_once("[tmdbid-")?;
        let id: i64 = after.split_once(']')?.0.parse().ok()?;
        u64::try_from(id).ok()
    })
}

fn episode((series, year): Series, numbered: &Numbered) -> Recognized {
    Recognized::Episode {
        series,
        year,
        season: numbered.season,
        first: numbered.first,
        last: numbered.last,
        title: episode_title(numbered.after),
    }
}

fn series_of_folder(folder: &str) -> Option<Series> {
    dated(parenthesised_year(folder)).or_else(|| undated(before_brackets(folder)))
}

fn series_of_file(before: &str) -> Option<Series> {
    dated(parenthesised_year(before).or_else(|| bare_year(before)))
        .or_else(|| undated(title(before)))
}

fn dated(found: Option<(String, u32)>) -> Option<Series> {
    found.map(|(title, year)| (title, Some(year)))
}

fn undated(title: String) -> Option<Series> {
    (!title.is_empty()).then_some((title, None))
}

/// The last part of the path, without the "[Group]" it may open with, and with spaces where
/// dots or underscores stand for them.
fn readable(path: Option<&Path>) -> String {
    let name = path
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy();
    let mut name = name.trim();
    while let Some((_, rest)) = name.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
        name = rest.trim_start();
    }
    spaced(name)
}

/// The dot of "5.1" stays: it would otherwise read as two numbers.
fn spaced(text: &str) -> String {
    if text.contains(' ') {
        return text.to_owned();
    }
    let mut spaced = String::new();
    for (index, piece) in text.split(['.', '_']).enumerate() {
        if index > 0 {
            spaced.push(if is_channels(&spaced, piece) {
                '.'
            } else {
                ' '
            });
        }
        spaced.push_str(piece);
    }
    spaced
}

fn is_channels(before: &str, after: &str) -> bool {
    ["0", "1"].contains(&before_group(after))
        && before
            .strip_suffix(['2', '5', '7'])
            .is_some_and(|rest| !rest.ends_with(char::is_alphanumeric))
}

/// `text` up to the first bracket, `[tmdbid-123]` included.
fn before_brackets(text: &str) -> String {
    let text = text.split(['[', '{']).next().unwrap_or_default();
    joined(text.split_whitespace())
}

/// The same, up to the first release word.
fn title(text: &str) -> String {
    let text = before_brackets(text);
    joined(text.split(' ').take_while(|word| !is_release_word(word)))
}

fn joined<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let words: Vec<&str> = words.collect();
    words.join(" ").trim_matches([' ', '-']).to_owned()
}

/// What follows "S01E02", once rid of what the release says of itself.
fn episode_title(after: &str) -> Option<String> {
    let text = after.split(['[', '{']).next().unwrap_or_default();
    let text = spaced(text.trim());
    // "S01E02-GROUP"
    if text.starts_with('-') && !text.contains(' ') {
        return None;
    }
    let announced = text.starts_with("- ");
    let words = text
        .split_whitespace()
        .skip_while(|word| !announced && RELEASE_TAGS.contains(&before_group(word)));
    let title = title(&joined(words));
    (!title.is_empty()).then_some(title)
}

fn is_release_word(word: &str) -> bool {
    let word = word.trim_matches(['(', ')', '-']).to_lowercase();
    RELEASE_WORDS.contains(&word.as_str()) || RELEASE_WORDS.contains(&before_group(&word))
}

/// "x265" of "x265-GROUP".
fn before_group(word: &str) -> &str {
    word.split('-').next().unwrap_or_default()
}

/// "Title (2002)", the last one when there are several.
fn parenthesised_year(text: &str) -> Option<(String, u32)> {
    text.rmatch_indices('(').find_map(|(at, _)| {
        let (inside, _) = text[at + 1..].split_once(')')?;
        titled(before_brackets(&text[..at]), inside)
    })
}

/// "Title 2002 and the rest": the last one again, since a title may hold a year.
fn bare_year(text: &str) -> Option<(String, u32)> {
    let text = title(text);
    text.rmatch_indices(' ').find_map(|(at, _)| {
        let word = text[at + 1..].split(' ').next()?;
        titled(title(&text[..at]), word)
    })
}

/// A year with nothing before it is a title, not a year.
fn titled(title: String, year: &str) -> Option<(String, u32)> {
    let year = year.parse().ok().filter(|year| YEARS.contains(year))?;
    (!title.is_empty()).then_some((title, year))
}

fn season_of(folder: &str) -> Option<u32> {
    let folder = folder.to_lowercase();
    if folder == "specials" {
        return Some(0);
    }
    let mut words = folder.split_whitespace();
    words
        .next()
        .filter(|word| ["season", "saison"].contains(word))?;
    words.next()?.parse().ok()
}

/// "S01E02", anywhere but in the middle of a word.
fn marked(name: &str) -> Option<Numbered<'_>> {
    name.char_indices().find_map(|(at, _)| {
        let before = &name[..at];
        if before.ends_with(char::is_alphanumeric) {
            return None;
        }
        let (season, first, rest) = marker(&name[at..])?;
        Some(numbered(before, season, first, rest))
    })
}

fn marker(text: &str) -> Option<(u32, u32, &str)> {
    let (season, rest) = number(letter(text, 's')?)?;
    let (episode, rest) = number(letter(rest, 'e')?)?;
    Some((season, episode, rest))
}

/// "Title - 02" or "02 - Name", which mean an episode only in the folder of a season.
fn dashed<'a>(name: &'a str, season: u32, series: Option<&Series>) -> Option<Numbered<'a>> {
    // "52 - 03" in the folder of the series "52" opens with its title, not with a number.
    let leading = series
        .filter(|(title, _)| !name.starts_with(&format!("{title} - ")))
        .and_then(|_| unmarked("", name, season))
        .filter(|found| found.after.starts_with(" - "));
    let others = || {
        name.match_indices(" - ")
            .filter_map(|(at, dash)| unmarked(&name[..at], &name[at + dash.len()..], season))
    };
    // "Title - 2 Cups - 03", or a title longer in the folder than in "52 - 03": the number that
    // stands alone first.
    others()
        .find(|found| stands_alone(found.after))
        .or(leading)
        .or_else(|| others().next())
}

fn stands_alone(after: &str) -> bool {
    let after = after.trim_start();
    after.is_empty() || after.starts_with(['-', '[', '('])
}

fn unmarked<'a>(before: &'a str, text: &'a str, season: u32) -> Option<Numbered<'a>> {
    let (first, rest) = number(text)?;
    let found = numbered(before, season, first, rest);
    // "1080p", "5.1"
    let glued = found
        .after
        .starts_with(|c: char| c.is_alphanumeric() || c == '.');
    (!glued && !YEARS.contains(&first)).then_some(found)
}

/// Reads what may follow the first episode: the others of the file, then a version, "v2".
fn numbered<'a>(before: &'a str, season: u32, first: u32, mut rest: &'a str) -> Numbered<'a> {
    let mut last = first;
    while let Some((next, after)) = following(rest, season, last).filter(|(next, _)| *next > last) {
        (last, rest) = (next, after);
    }
    let version = letter(rest.trim_start(), 'v').and_then(number);
    Numbered {
        before,
        season,
        first,
        last,
        after: version.map_or(rest, |(_, after)| after),
    }
}

/// The episode after `last`: "-S01E03", " S01E03", "-E03", "E03" or "-03".
fn following(rest: &str, season: u32, last: u32) -> Option<(u32, &str)> {
    if let Some((same, next, after)) = marker(rest.trim_start_matches([' ', '.', '-'])) {
        return (same == season).then_some((next, after));
    }
    let rest = rest.strip_prefix('-').unwrap_or(rest);
    if let Some(marked) = letter(rest, 'e') {
        return number(marked);
    }
    // "-1080p", "-5.1", "-264"
    let (next, after) = number(rest)?;
    let decimal = after
        .strip_prefix('.')
        .is_some_and(|after| after.starts_with(|c: char| c.is_ascii_digit()));
    let unit = after.starts_with(|c: char| c.is_alphanumeric() && !"vV".contains(c));
    (!decimal && !unit && next <= last.saturating_add(LONGEST_BARE_RANGE)).then_some((next, after))
}

fn letter(text: &str, lowercase: char) -> Option<&str> {
    text.strip_prefix([lowercase, lowercase.to_ascii_uppercase()])
}

fn number(text: &str) -> Option<(u32, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    Some((text[..end].parse().ok()?, &text[end..]))
}

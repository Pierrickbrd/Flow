use std::{
    fs::{self, File},
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Output},
    sync::mpsc::{Receiver, channel},
    thread,
    time::Duration,
};

use flow_server::{
    matching::Kind,
    tmdb::{Base, Error, Tmdb, token, written_token},
};
use serde_json::{Value, json};

mod common;
use common::Folder;

/// A local stand-in for TMDB: one canned answer per request, and the head of each it was sent.
fn fake(answers: Vec<(&'static str, Vec<u8>)>) -> (Base, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (heard, requests) = channel();
    thread::spawn(move || {
        for (status, body) in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            while reader.read_line(&mut head).unwrap() > 2 {}
            heard.send(head).unwrap();
            // The client may hang up on an answer too large for it.
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .and_then(|()| stream.write_all(&body));
        }
    });
    let base = Base {
        api: address.clone(),
        images: format!("{address}/t/p"),
    };
    (base, requests)
}

fn ok(body: &Value) -> (&'static str, Vec<u8>) {
    ("200 OK", body.to_string().into_bytes())
}

/// A client whose token is the one a file in the data folder gives.
fn client(written: &str, base: Base) -> Tmdb {
    let data = Folder::new();
    fs::write(data.0.join("tmdb-token"), written).unwrap();
    Tmdb::new(token(&data.0).unwrap(), base)
}

fn first_line(head: &str) -> &str {
    head.lines().next().unwrap()
}

#[test]
fn the_token_of_the_file_is_sent_as_a_bearer() {
    let answer = json!({"results": [], "a field nobody knows": 1});
    let (base, requests) = fake(vec![ok(&answer)]);

    let found =
        client("  invented.token-1\n", base).search(Kind::Movie, "A film", None, "fr-FR", 1);

    assert_eq!(found, Ok(answer));
    let head = requests.recv().unwrap().to_lowercase();
    assert!(
        head.contains("\r\nauthorization: bearer invented.token-1\r\n"),
        "{head}"
    );
}

#[test]
fn each_question_is_asked_where_tmdb_answers_it() {
    let (base, requests) = fake((0..7).map(|_| ok(&json!({}))).collect());
    let tmdb = client("invented", base);

    tmdb.search(Kind::Movie, "A film & more", Some(2001), "fr-FR", 1)
        .unwrap();
    tmdb.search(Kind::Movie, "A film", None, "en-US", 1)
        .unwrap();
    tmdb.search(Kind::Show, "A show", Some(2002), "fr-FR", 1)
        .unwrap();
    tmdb.search(Kind::Show, "A show", None, "fr-FR", 3).unwrap();
    tmdb.movie(11).unwrap();
    tmdb.show(12).unwrap();
    tmdb.season(12, 3).unwrap();

    let details = |ratings: &str| {
        format!(
            "language=fr-FR&append_to_response=credits%2Cexternal_ids%2Cimages%2C{ratings}\
             &include_image_language=fr%2Cen%2Cnull"
        )
    };
    for expected in [
        "/3/search/movie?language=fr-FR&query=A%20film%20%26%20more&primary_release_year=2001"
            .to_owned(),
        "/3/search/movie?language=en-US&query=A%20film".to_owned(),
        "/3/search/tv?language=fr-FR&query=A%20show&first_air_date_year=2002".to_owned(),
        "/3/search/tv?language=fr-FR&query=A%20show&page=3".to_owned(),
        format!("/3/movie/11?{}", details("release_dates")),
        format!("/3/tv/12?{}", details("content_ratings")),
        "/3/tv/12/season/3?language=fr-FR".to_owned(),
    ] {
        let head = requests.recv().unwrap();
        assert_eq!(first_line(&head), format!("GET {expected} HTTP/1.1"));
    }
}

#[test]
fn an_image_is_fetched_without_the_token() {
    let (base, requests) = fake(vec![("200 OK", b"picture".to_vec())]);

    let image = client("invented", base).image("w500", "/abc.jpg");

    assert_eq!(image, Ok(b"picture".to_vec()));
    let head = requests.recv().unwrap();
    assert_eq!(first_line(&head), "GET /t/p/w500/abc.jpg HTTP/1.1");
    assert!(!head.to_lowercase().contains("authorization"), "{head}");
}

#[test]
fn asked_to_wait_it_says_for_how_long() {
    let (base, _requests) = fake(vec![
        ("429 Too Many Requests\r\nRetry-After: 7", Vec::new()),
        ("429 Too Many Requests\r\nRetry-After: soon", Vec::new()),
    ]);
    let tmdb = client("invented", base);

    assert_eq!(
        tmdb.movie(1),
        Err(Error::Busy(Some(Duration::from_secs(7))))
    );
    assert_eq!(tmdb.image("w500", "a.png"), Err(Error::Busy(None)));
}

#[test]
fn a_wait_no_clock_could_hold_is_cut_to_an_hour() {
    let (base, _requests) = fake(vec![(
        "429 Too Many Requests\r\nRetry-After: 18446744073709551615",
        Vec::new(),
    )]);

    let told = client("invented", base).movie(1);

    assert_eq!(told, Err(Error::Busy(Some(Duration::from_secs(3600)))));
}

#[test]
fn a_name_that_is_not_one_of_an_image_is_never_asked_for() {
    // Nobody listens there: a name let through would be `Unreachable`.
    let base = Base {
        api: "http://127.0.0.1:9".into(),
        images: "http://127.0.0.1:9".into(),
    };
    let tmdb = client("invented", base);

    let long = format!("{}.jpg", "a".repeat(65));
    for name in [
        "", ".jpg", "a", "a.gif", "../a.jpg", "a/b.jpg", "a.jpg?x", "a#b.png", "//a.jpg", &long,
    ] {
        assert_eq!(tmdb.image("w500", name), Err(Error::BadName), "{name}");
    }
    for size in ["", "w", "..", "w500/..", "500"] {
        assert_eq!(tmdb.image(size, "a.jpg"), Err(Error::BadName), "{size}");
    }
}

#[test]
fn over_https_the_handshake_is_attempted() {
    // A server that speaks no TLS: without a cryptography provider this would panic instead.
    let (plain, _requests) = fake(vec![("200 OK", Vec::new())]);
    let base = Base {
        api: plain.api.replace("http://", "https://"),
        images: String::new(),
    };

    let error = client("invented", base).movie(1).unwrap_err();

    assert!(matches!(error, Error::Unreachable(_)), "{error}");
}

#[test]
fn a_proxy_of_the_environment_is_not_used_to_reach_a_plain_address() {
    let run = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_token_of_the_file_is_sent_as_a_bearer"])
        .env("HTTP_PROXY", "http://127.0.0.1:1")
        .env("ALL_PROXY", "http://127.0.0.1:1")
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .output()
        .unwrap();

    assert!(run.status.success(), "{run:?}");
    // A name that matches nothing would succeed as well, having run nothing.
    let said = String::from_utf8_lossy(&run.stdout);
    assert!(said.contains("1 passed"), "{said}");
}

#[test]
fn another_status_is_told_and_a_redirection_is_not_followed() {
    let (base, _requests) = fake(vec![
        ("401 Unauthorized", Vec::new()),
        ("302 Found\r\nLocation: http://127.0.0.1:9/", Vec::new()),
    ]);
    let tmdb = client("invented", base);

    assert_eq!(tmdb.show(1), Err(Error::Status(401)));
    assert_eq!(tmdb.show(1), Err(Error::Status(302)));
}

#[test]
fn an_answer_too_large_is_refused() {
    let huge = vec![b' '; 8 * 1024 * 1024 + 1];
    let (base, _requests) = fake(vec![("200 OK", huge.clone()), ("200 OK", huge)]);
    let tmdb = client("invented", base);

    assert_eq!(tmdb.movie(1), Err(Error::TooLarge));
    assert_eq!(tmdb.image("w500", "a.jpg"), Err(Error::TooLarge));
}

#[test]
fn an_answer_that_is_not_json_is_unreadable() {
    let (base, _requests) = fake(vec![("200 OK", b"<html>".to_vec())]);

    assert_eq!(client("invented", base).movie(1), Err(Error::Unreadable));
}

#[test]
fn nobody_there_is_unreachable() {
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let base = Base {
        api: format!("http://{closed}"),
        images: String::new(),
    };

    let error = client("invented", base).movie(1).unwrap_err();

    assert!(matches!(error, Error::Unreachable(_)), "{error}");
    assert!(!format!("{error} {error:?}").contains("invented"));
}

#[test]
fn every_error_says_what_happened() {
    for (error, said) in [
        (Error::Busy(None), "TMDB asks to wait"),
        (Error::Status(404), "TMDB answered 404"),
        (Error::BadName, "not the name of an image of TMDB"),
        (Error::TooLarge, "the answer of TMDB is too large"),
        (Error::Unreadable, "the answer of TMDB is not JSON"),
        (
            Error::Unreachable("why".into()),
            "TMDB cannot be reached: why",
        ),
    ] {
        assert_eq!(error.to_string(), said);
    }
}

#[test]
fn the_real_addresses_are_those_of_tmdb_over_https() {
    let base = Base::default();

    assert_eq!(base.api, "https://api.themoviedb.org");
    assert_eq!(base.images, "https://image.tmdb.org/t/p");
}

#[test]
fn a_file_that_holds_no_token_is_told_apart_from_no_file() {
    let data = Folder::new();
    let file = data.0.join("tmdb-token");

    assert!(written_token(&data.0).is_ok_and(|read| read.is_none()));
    for unusable in [
        "",
        " \n",
        "two words",
        "\"quoted\"",
        "\u{feff}marked",
        "caf\u{e9}",
        &"a".repeat(5000),
        // Cut where the reading stops, what is left of it would pass for a token.
        &format!("{}invented-cut-short", " ".repeat(4090)),
    ] {
        fs::write(&file, unusable).unwrap();

        let refused = written_token(&data.0).err().unwrap();
        assert_eq!(refused.kind(), ErrorKind::InvalidData, "{unusable:.20}");
        assert!(!refused.to_string().contains("quoted"), "{refused}");
    }
    // Not text, and not a file.
    fs::write(&file, b"\xff").unwrap();
    assert!(written_token(&data.0).is_err());
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(written_token(&data.0).is_err());
}

#[test]
fn without_a_file_only_the_build_can_give_a_token() {
    let built = std::env::var("FLOW_BUILD_TMDB_TOKEN").is_ok_and(|told| !told.trim().is_empty());

    assert_eq!(token(&Folder::new().0).is_some(), built);
}

/// Not a test of its own: the program the next one builds with a token, and runs.
#[test]
#[ignore = "run by a_token_given_to_the_build_is_not_readable_in_the_program"]
fn probe() {
    let api = std::env::var("FLOW_PROBE_API").unwrap();
    let data = std::env::var_os("FLOW_PROBE_DATA").unwrap();
    let base = Base {
        api,
        images: String::new(),
    };
    let found = token(Path::new(&data)).unwrap();

    Tmdb::new(found, base).movie(1).unwrap();
}

/// The tests of this file, optimised as they ship, built by a build given this token.
fn build_with(secret: &str) -> Output {
    let mut cargo = Command::new(env!("CARGO"));
    cargo
        .args([
            "test",
            "--release",
            "--locked",
            "--test",
            "tmdb",
            "--no-run",
        ])
        .args(["--jobs", "4", "--message-format", "json"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env(
            "CARGO_TARGET_DIR",
            concat!(env!("CARGO_MANIFEST_DIR"), "/target/token-probe"),
        )
        .env("FLOW_BUILD_TMDB_TOKEN", secret);
    // What cargo-llvm-cov adds would write the probe's coverage among the tests'.
    for added in ["RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER"] {
        cargo.env_remove(added);
    }
    cargo.output().unwrap()
}

#[test]
fn a_build_given_something_that_is_no_token_fails_without_showing_it() {
    for unusable in ["\"invented-quoted\"", "invented spaced", "invented-\u{e9}"] {
        let built = build_with(unusable);

        let said = String::from_utf8_lossy(&built.stderr);
        assert!(!built.status.success(), "{unusable}");
        assert!(
            said.contains("FLOW_BUILD_TMDB_TOKEN is not a token"),
            "{said}"
        );
        assert!(!said.contains(unusable), "{said}");
    }
}

#[test]
fn a_token_given_to_the_build_is_not_readable_in_the_program() {
    // Drawn at each run, so that no source, and no program but through build.rs, holds it.
    let mut drawn = [0; 24];
    File::open("/dev/urandom")
        .unwrap()
        .read_exact(&mut drawn)
        .unwrap();
    let secret: String = drawn.iter().map(|byte| format!("{byte:02x}")).collect();

    // Optimised: that is where the compiler could work the token out again.
    let built = build_with(&secret);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let program = String::from_utf8_lossy(&built.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|message| message["target"]["name"] == "tmdb")
        .and_then(|message| message["executable"].as_str().map(str::to_owned))
        .unwrap();

    let data = Folder::new();
    let (base, requests) = fake(vec![ok(&json!({})), ok(&json!({}))]);
    let sent = || {
        let ran = Command::new(&program)
            .args(["--ignored", "--exact", "probe"])
            .env("FLOW_PROBE_API", &base.api)
            .env("FLOW_PROBE_DATA", &data.0)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{ran:?}");
        requests.recv().unwrap().to_lowercase()
    };
    // Without a file it carries the token of the build, whole; a file comes before it.
    let head = sent();
    assert!(head.contains(&format!("bearer {secret}\r\n")), "{head}");
    fs::write(data.0.join("tmdb-token"), "invented-of-the-file").unwrap();
    let head = sent();
    assert!(head.contains("bearer invented-of-the-file\r\n"), "{head}");

    // Nor in pieces: no eight characters of it in a row.
    let bytes = fs::read(&program).unwrap();
    for piece in secret.as_bytes().windows(8) {
        assert!(
            !bytes.windows(8).any(|found| found == piece),
            "the program shows the token"
        );
    }
}

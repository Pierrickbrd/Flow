use std::{
    ffi::OsStr,
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::ffi::OsStrExt,
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use flow_server::library::Library;

mod common;
use common::Folder;

fn server() -> Command {
    Command::new(env!("CARGO_BIN_EXE_flow-server"))
}

/// A port the system has just given out, so that two runs never share one.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
fn it_reports_its_version() {
    let output = server().arg("--version").output().unwrap();

    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("flow-server {}\n", flow_server::VERSION)
    );
}

#[test]
fn a_command_it_cannot_read_is_refused() {
    for argument in [OsStr::new("sreve"), OsStr::from_bytes(b"\xff")] {
        let output = server().arg(argument).output().unwrap();

        assert_eq!(output.status.code(), Some(2), "{argument:?}");
    }
}

/// `serve` over this media folder, once it says it listens. Its data folder is gone with the
/// test, the server keeping what it has open.
fn serving(media: Option<&OsStr>) -> (Child, u16) {
    serving_over(&Folder::new(), media)
}

fn serving_over(data: &Folder, media: Option<&OsStr>) -> (Child, u16) {
    let port = free_port();
    let mut command = server();
    command
        .arg("serve")
        .env_remove("FLOW_HOST")
        .env_remove("FLOW_MEDIA")
        .env("FLOW_PORT", port.to_string())
        .env("FLOW_DATA", &data.0)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(media) = media {
        command.env("FLOW_MEDIA", media);
    }
    let mut child = command.spawn().unwrap();
    let mut first = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut first)
        .unwrap();
    (child, port)
}

fn get(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

/// Asks the server to stop, and gives what it wrote on the error output.
fn stop(mut child: Child) -> String {
    let asked = Command::new("kill")
        .arg(child.id().to_string())
        .status()
        .unwrap();
    assert!(asked.success());
    let since = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if since.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            panic!("the server did not stop");
        }
        thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn serve_refuses_to_start_without_a_database_it_can_keep() {
    let folder = Folder::new();
    // A file where the database should be, that is not one.
    folder.file("flow.db");
    // Where no folder can be made: it may another day.
    let blocked = folder.file("blocked");
    let blocked = blocked.to_str().unwrap();
    let kept = folder.0.to_str().unwrap();

    // A database refused for good has its own code, which the service does not start over from.
    for (data, said, code) in [
        (None, "FLOW_DATA", 1),
        (Some("data"), "FLOW_DATA", 1),
        (Some(kept), kept, 78),
        (Some(blocked), blocked, 1),
    ] {
        let mut command = server();
        command
            .arg("serve")
            .env_remove("FLOW_HOST")
            .env_remove("FLOW_MEDIA")
            .env_remove("FLOW_DATA")
            .env("FLOW_PORT", free_port().to_string());
        if let Some(data) = data {
            command.env("FLOW_DATA", data);
        }

        let output = command.output().unwrap();

        let written = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(code), "{written}");
        assert!(written.contains(said), "{written}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn serve_answers_health_and_stops_when_asked() {
    let (child, port) = serving(None);

    let answer = get(port, "/health");

    stop(child);
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
}

#[test]
fn a_media_folder_whose_name_is_not_utf8_is_served() {
    let folder = Folder::new();
    let film = folder.file(Path::new(OsStr::from_bytes(b"caf\xe9")).join("a.mkv"));
    let (child, port) = serving(Some(film.parent().unwrap().as_os_str()));

    let answer = get(port, "/videos");

    stop(child);
    assert!(answer.contains(r#""name":"a""#), "{answer}");
}

#[test]
fn why_the_folder_cannot_be_read_is_written_by_the_server() {
    let folder = Folder::new();
    let (child, port) = serving(Some(folder.0.as_os_str()));

    let answer = get(port, "/videos");

    let written = stop(child);
    assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
    assert_eq!(written, "flow-server: empty folder, or disk not mounted\n");
}

#[test]
fn a_caller_is_answered_even_when_nothing_can_be_written() {
    let folder = Folder::new();
    let (mut child, port) = serving(Some(folder.0.as_os_str()));
    drop(child.stderr.take());

    let answer = get(port, "/videos");

    stop(child);
    assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
}

#[test]
fn it_stops_while_a_file_is_still_being_sent() {
    let folder = Folder::new();
    // Far more than the sockets hold, and no room taken on the disk.
    let film = folder.file("a.mkv");
    File::create(film).unwrap().set_len(1 << 30).unwrap();
    let id = Library::new(Some(folder.0.clone()))
        .videos()
        .unwrap()
        .videos
        .remove(0)
        .id;
    let data = Folder::new();
    let (child, port) = serving_over(&data, Some(folder.0.as_os_str()));
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET /videos/{id}/file HTTP/1.1\r\nHost: localhost\r\n\r\n"
    )
    .unwrap();
    let mut start = [0; 12];
    stream.read_exact(&mut start).unwrap();

    let asked = Instant::now();
    stop(child);

    let taken = asked.elapsed();
    assert!(taken < Duration::from_secs(10), "{taken:?}");
    assert_eq!(&start, b"HTTP/1.1 200");
    // Forced out, it still leaves everything in the database file.
    let log = std::fs::metadata(data.0.join("flow.db-wal"));
    assert_eq!(log.map_or(0, |log| log.len()), 0);
}

#[test]
fn a_refused_token_file_is_said_once_at_the_start() {
    let data = Folder::new();
    std::fs::write(data.0.join("tmdb-token"), "two words").unwrap();
    let (child, port) = serving_over(&data, None);

    get(port, "/videos");
    get(port, "/videos");

    assert_eq!(stop(child), "flow-server: tmdb-token holds no token\n");
}

#[test]
fn stopped_it_leaves_everything_in_the_database_file() {
    let (data, media) = (Folder::new(), Folder::new());
    media.file("a.mkv");
    let (child, port) = serving_over(&data, Some(media.0.as_os_str()));

    get(port, "/videos");

    stop(child);
    let log = std::fs::metadata(data.0.join("flow.db-wal"));
    assert_eq!(log.map_or(0, |log| log.len()), 0);
}

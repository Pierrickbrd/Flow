use std::{
    ffi::OsStr,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::ffi::OsStrExt,
    path::Path,
    process::{Child, Command, Stdio},
};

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
    let output = server().arg("sreve").output().unwrap();

    assert_eq!(output.status.code(), Some(2));
}

/// `serve` over this media folder, once it says it listens.
fn serving(media: Option<&OsStr>) -> (Child, u16) {
    let port = free_port();
    let mut command = server();
    command
        .arg("serve")
        .env_remove("FLOW_HOST")
        .env_remove("FLOW_MEDIA")
        .env("FLOW_PORT", port.to_string())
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
        "GET {path} HTTP/1.1\r\nHost: flow\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

/// Asks the server to stop, and gives what it wrote on the error output.
fn stop(child: Child) -> String {
    let asked = Command::new("kill")
        .arg(child.id().to_string())
        .status()
        .unwrap();
    assert!(asked.success());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stderr).unwrap()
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

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Command, Stdio},
};

fn server() -> Command {
    Command::new(env!("CARGO_BIN_EXE_flow-server"))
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

#[test]
fn serve_answers_health_and_stops_when_asked() {
    // A port the system has just given out, so that two runs never share one.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut child = server()
        .arg("serve")
        .env_remove("FLOW_HOST")
        .env("FLOW_PORT", port.to_string())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut first)
        .unwrap();

    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: flow\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

    let stop = Command::new("kill")
        .arg(child.id().to_string())
        .status()
        .unwrap();
    assert!(stop.success());
    assert!(child.wait().unwrap().success());
}

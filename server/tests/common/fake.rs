//! A local stand-in for TMDB that answers by what is asked, and notes it.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use flow_server::tmdb::Base;
use serde_json::{Value, json};

/// The status and the body.
type Answer = (String, Vec<u8>);

#[derive(Clone, Default)]
pub struct Fake {
    answers: Arc<Mutex<HashMap<String, Answer>>>,
    asked: Arc<Mutex<Vec<String>>>,
    heads: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    pub fn start() -> (Self, Base) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let fake = Self::default();
        let serving = fake.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut head = first.clone();
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 2 {
                    head.push_str(&line);
                    line.clear();
                }
                serving.heads.lock().unwrap().push(head);
                let asked = short(first.split(' ').nth(1).unwrap());
                serving.asked.lock().unwrap().push(asked.clone());
                let (mut status, body) = serving.answer(&asked);
                // An answer that takes its time, for what counts it.
                if let Some(late) = status.strip_prefix("late ") {
                    thread::sleep(Duration::from_millis(1100));
                    status = late.to_owned();
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        let base = Base {
            api: address.clone(),
            images: address,
        };
        (fake, base)
    }

    pub fn answer(&self, asked: &str) -> Answer {
        let known = self.answers.lock().unwrap().get(asked).cloned();
        known.unwrap_or_else(|| {
            if asked.starts_with("search/") {
                ("200 OK".into(), json!({"results": []}).to_string().into())
            } else {
                ("404 Not Found".into(), Vec::new())
            }
        })
    }

    pub fn says(&self, asked: &str, body: Value) {
        self.raw(asked, "200 OK", body.to_string());
    }

    pub fn raw(&self, asked: &str, status: &str, body: impl AsRef<[u8]>) {
        let answer = (status.to_owned(), body.as_ref().to_vec());
        self.answers.lock().unwrap().insert(asked.into(), answer);
    }

    pub fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }

    /// The requests as received, headers included.
    #[allow(dead_code)] // Each test binary compiles this whole, and uses part of it.
    pub fn heads(&self) -> Vec<String> {
        std::mem::take(&mut self.heads.lock().unwrap())
    }

    /// A film TMDB knows by its title and year.
    pub fn film(&self, id: u64, title: &str, year: u32) {
        let query = title.replace(' ', "%20");
        self.says(
            &format!("search/movie?query={query}&primary_release_year={year}"),
            json!({"results": [{"id": id, "title": title, "release_date": format!("{year}-01-01")}]}),
        );
        self.says(&format!("movie/{id}"), json!({"title": title}));
    }
}

/// "search/movie?query=A" of "/3/search/movie?language=fr-FR&query=A".
fn short(target: &str) -> String {
    let target = target
        .trim_start_matches("/3/")
        .replace("language=fr-FR&", "")
        .replace("?language=fr-FR", "");
    match target.split_once("append_to_response") {
        Some((path, _)) => path.trim_end_matches(['?', '&']).to_owned(),
        None => target,
    }
}

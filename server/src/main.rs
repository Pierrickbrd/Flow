use std::{
    ffi::OsString,
    io::{self, Write},
    process::ExitCode,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use flow_server::{
    VERSION, api, config,
    credits::{self, Credits},
    enrich::Enricher,
    images::Images,
    library::Library,
    serve::{self, Limits},
    store::{self, Store},
    tmdb::{self, Base, Tmdb},
};
use tokio::signal::unix::{SignalKind, signal};

/// How long the answers under way are given once the server is asked to stop.
const GRACE: Duration = Duration::from_secs(3);

const LIMITS: Limits = Limits {
    header_timeout: Duration::from_secs(10),
    connections: 256,
    accept_pause: Duration::from_secs(1),
};

/// A database refused for good will be refused again: the service is told not to start over.
/// `RestartPreventExitStatus` of install.sh's unit.
const REFUSED_DATABASE: u8 = 78;

const USAGE: &str = "usage: flow-server serve | --version";

#[tokio::main]
async fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    match arguments.iter().map(|a| a.to_str()).collect::<Vec<_>>()[..] {
        [Some("--version")] => {
            println!("flow-server {VERSION}");
            ExitCode::SUCCESS
        }
        [Some("serve")] => match serve().await {
            Ok(code) => code,
            Err(error) => {
                eprintln!("flow-server: {error}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// Not `eprintln`, which panics when nobody reads the error output any more.
fn log(line: &str) {
    let _ = writeln!(io::stderr(), "flow-server: {line}");
}

async fn serve() -> Result<ExitCode, Box<dyn std::error::Error>> {
    // Lossy rather than `var`, which would take a value that is not UTF-8 for no value at all:
    // here it is refused. A folder's name, though, is taken as bytes.
    let told =
        |name: &str| std::env::var_os(name).map(|value| value.to_string_lossy().into_owned());
    let address = config::address(told)?;
    let media = config::media(|name| std::env::var_os(name))?;
    let data = config::data(|name| std::env::var_os(name))?;
    // Before listening: a database that is refused stops the server, and says why.
    let store = match Store::open(&data) {
        Ok(store) => store,
        Err(error) => {
            log(&format!("{}: {error}", data.display()));
            return Ok(if store::is_permanent(&error) {
                ExitCode::from(REFUSED_DATABASE)
            } else {
                ExitCode::FAILURE
            });
        }
    };
    let store = Arc::new(store);
    // The token of the build is used in place of a refused file: the refusal is said.
    if let Err(error) = tmdb::written_token(&data) {
        log(&error.to_string());
    }
    // One for the background pass, one for the searches of the routes.
    let tmdb = || tmdb::token(&data).map(|token| Tmdb::new(token, Base::default()));
    let mut enricher = Enricher::new(store.clone(), Images::new(&data), tmdb(), log);
    enricher.credits = Some(Credits::new(credits::Base::default()));
    // Listened for before the socket is open, so that a stop can never arrive unheard.
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let listener = tokio::net::TcpListener::bind(address).await?;
    println!("flow-server {VERSION} listens on http://{address}");
    let app = api::App {
        library: Arc::new(Library::new(media)),
        store: store.clone(),
        wake: Some(enricher.spawn()),
        images: Images::new(&data),
        tmdb: tmdb().map(Arc::new),
        log,
    };
    let last = store.clone();
    let stop = async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
        // A player keeps its connection for the whole film. A thread of its own rather
        // than a timeout on the server: it also outlasts a read stuck on a dead disk.
        thread::spawn(move || {
            thread::sleep(GRACE);
            // Bounded: a database on a dead disk must not hold the exit. Failing costs
            // nothing: the log is read at the next start.
            let (done, merged) = mpsc::channel();
            thread::spawn(move || done.send(last.checkpoint().is_ok()));
            let _ = merged.recv_timeout(Duration::from_secs(1));
            std::process::exit(0);
        });
    };
    serve::serve(listener, api::router(app), LIMITS, log, stop).await;
    store.checkpoint()?;
    Ok(ExitCode::SUCCESS)
}

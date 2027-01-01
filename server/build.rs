use std::{env, fs, io::Read, path::Path};

#[path = "src/token_rule.rs"]
mod token_rule;

fn main() {
    println!("cargo:rerun-if-changed=../VERSION");

    let version = fs::read_to_string("../VERSION")
        .expect("reading the repository VERSION file")
        .trim()
        .to_owned();
    let package = env::var("CARGO_PKG_VERSION").expect("Cargo package version");
    assert_eq!(
        version, package,
        "VERSION and server/Cargo.toml disagree; release both components together"
    );
    println!("cargo:rustc-env=FLOW_VERSION={version}");

    mask_token();
}

/// The TMDB token a release is built with, `FLOW_BUILD_TMDB_TOKEN`, written masked for
/// `src/tmdb.rs` so that the program does not show it. Never printed.
fn mask_token() {
    println!("cargo:rerun-if-env-changed=FLOW_BUILD_TMDB_TOKEN");
    let told = env::var_os("FLOW_BUILD_TMDB_TOKEN").unwrap_or_default();
    // A release built with a mistake here would have no TMDB, and not say it.
    let token = told
        .to_str()
        .map(str::trim)
        .filter(|token| token.is_empty() || token_rule::is_token(token))
        .expect("FLOW_BUILD_TMDB_TOKEN is not a token");
    let mut mask = vec![0; token.len()];
    fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut mask))
        .expect("reading /dev/urandom");
    let masked: Vec<u8> = token.bytes().zip(&mask).map(|(a, b)| a ^ b).collect();
    let out = env::var_os("OUT_DIR").expect("Cargo's OUT_DIR");
    fs::write(
        Path::new(&out).join("tmdb_token.rs"),
        format!("pub const MASKED: &[u8] = &{masked:?};\npub const MASK: &[u8] = &{mask:?};\n"),
    )
    .expect("writing the masked token");
}

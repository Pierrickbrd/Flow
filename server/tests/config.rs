use std::{ffi::OsString, os::unix::ffi::OsStringExt};

use flow_server::config::{DEFAULT_PORT, address, data, media};

fn told<'a>(pairs: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| {
        pairs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_owned())
    }
}

#[test]
fn told_nothing_it_stays_on_the_loopback() {
    let bound = address(told(&[])).unwrap();

    assert!(bound.ip().is_loopback());
    assert_eq!(bound.port(), DEFAULT_PORT);
}

#[test]
fn host_and_port_are_read() {
    let bound = address(told(&[("FLOW_HOST", "::"), ("FLOW_PORT", "9000")])).unwrap();

    assert_eq!(bound.to_string(), "[::]:9000");
}

#[test]
fn a_value_it_cannot_read_is_refused_by_name() {
    for (name, value) in [
        ("FLOW_HOST", "salon"),
        ("FLOW_PORT", "0"),
        ("FLOW_PORT", "eighty"),
    ] {
        let refused = address(told(&[(name, value)])).unwrap_err();

        assert!(refused.contains(name), "{refused}");
    }
}

#[test]
fn a_media_folder_that_is_not_absolute_is_refused() {
    for value in ["films", ""] {
        let refused = media(|_| Some(value.into())).unwrap_err();

        assert!(refused.contains("FLOW_MEDIA"), "{refused}");
    }
    assert_eq!(media(|_| None), Ok(None));
}

#[test]
fn a_media_folder_is_taken_byte_for_byte() {
    let folder = OsString::from_vec(b"/films/caf\xe9".to_vec());

    let read = media(|name| (name == "FLOW_MEDIA").then(|| folder.clone()));

    assert_eq!(read, Ok(Some(folder.into())));
}

#[test]
fn a_data_folder_is_required_and_absolute() {
    for told in [None, Some("data"), Some("")] {
        let refused = data(|_| told.map(Into::into)).unwrap_err();

        assert!(refused.contains("FLOW_DATA"), "{refused}");
    }
    let read = data(|name| (name == "FLOW_DATA").then(|| "/var/lib/flow".into()));
    assert_eq!(read, Ok("/var/lib/flow".into()));
}

use flow_server::config::{DEFAULT_PORT, address};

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

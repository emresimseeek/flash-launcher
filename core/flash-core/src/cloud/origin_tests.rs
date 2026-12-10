//! Origin validation and the choice between development and build-time production origins.

use super::origin::{
    BUILD_ORIGINS, BuildOrigins, CloudOrigins, Origin, parse_development_origin, resolve_origins,
};

const NO_BUILD: BuildOrigins = BuildOrigins {
    site: None,
    api: None,
    store: None,
};

fn https(raw: &str) -> Origin {
    parse_development_origin(raw).unwrap()
}

#[test]
fn without_build_origins_only_developer_mode_reaches_a_server() {
    assert_eq!(
        resolve_origins(false, "http://localhost:8080", &NO_BUILD),
        None
    );
    assert_eq!(resolve_origins(true, "", &NO_BUILD), None);
    assert_eq!(resolve_origins(true, "not an origin", &NO_BUILD), None);
    let dev = resolve_origins(true, "http://localhost:8080", &NO_BUILD).unwrap();
    assert!(dev.is_development);
    assert_eq!(dev.api.canonical(), "http://localhost:8080");
}

#[test]
fn build_site_origin_serves_api_and_store_too() {
    let build = BuildOrigins {
        site: Some("https://flash.example"),
        ..NO_BUILD
    };
    assert_eq!(
        resolve_origins(false, "", &build),
        Some(CloudOrigins {
            api: https("https://flash.example"),
            site: https("https://flash.example"),
            store: https("https://flash.example"),
            is_development: false,
        })
    );
}

#[test]
fn build_api_and_store_origins_override_the_site() {
    let build = BuildOrigins {
        site: Some("https://flash.example"),
        api: Some("https://api.flash.example"),
        store: Some("https://cdn.flash.example:8443"),
    };
    let origins = resolve_origins(false, "", &build).unwrap();
    assert_eq!(origins.site.canonical(), "https://flash.example");
    assert_eq!(origins.api.canonical(), "https://api.flash.example");
    assert_eq!(origins.store.canonical(), "https://cdn.flash.example:8443");
}

#[test]
fn build_origin_may_end_in_one_slash() {
    let build = BuildOrigins {
        site: Some("https://flash.example/"),
        ..NO_BUILD
    };
    let origins = resolve_origins(false, "", &build).unwrap();
    assert_eq!(origins.site.canonical(), "https://flash.example");
}

/// A release built with a mistyped `FLASH_CLOUD_ORIGIN` would ship with the cloud features off and
/// no error; its `just release-check` fails here instead. Builds without the variable pass.
#[test]
fn this_build_origins_resolve_when_given() {
    if BUILD_ORIGINS
        .site
        .is_some_and(|site| !site.trim().is_empty())
    {
        assert!(
            BUILD_ORIGINS.resolve().is_some(),
            "FLASH_CLOUD_ORIGIN, FLASH_CLOUD_API_ORIGIN or FLASH_CLOUD_STORE_ORIGIN is not a plain https origin"
        );
    }
}

#[test]
fn development_origin_wins_over_build_origins_in_developer_mode() {
    let build = BuildOrigins {
        site: Some("https://flash.example"),
        ..NO_BUILD
    };
    let dev = resolve_origins(true, "https://dev.example.test", &build).unwrap();
    assert!(dev.is_development);
    assert_eq!(dev.api.canonical(), "https://dev.example.test");
    let prod = resolve_origins(false, "https://dev.example.test", &build).unwrap();
    assert!(!prod.is_development);
    assert_eq!(prod.api.canonical(), "https://flash.example");
}

#[test]
fn malformed_or_plain_http_build_origins_leave_the_build_offline() {
    for build in [
        BuildOrigins {
            site: Some("   "),
            api: Some("https://api.flash.example"),
            store: None,
        },
        BuildOrigins {
            site: Some("http://localhost:8080"),
            ..NO_BUILD
        },
        BuildOrigins {
            site: Some("https://flash.example/path"),
            ..NO_BUILD
        },
        BuildOrigins {
            site: Some("https://flash.example"),
            api: Some("http://api.flash.example"),
            store: None,
        },
        BuildOrigins {
            site: Some("https://flash.example"),
            api: None,
            store: Some("ftp://cdn.flash.example"),
        },
    ] {
        assert_eq!(resolve_origins(false, "", &build), None, "{build:?}");
    }
}

#[test]
fn development_origin_rules() {
    for good in [
        "https://api.example.com",
        "https://api.example.com:8443",
        "http://localhost:8080",
        "http://127.0.0.1:8080",
        "http://[::1]:8080",
    ] {
        assert!(
            parse_development_origin(good).is_ok(),
            "expected ok: {good}"
        );
    }
    for bad in [
        "http://example.com",
        "http://10.0.0.1:8080",
        "https://user:pass@api.example.com",
        "https://api.example.com/path",
        "https://api.example.com?q=1",
        "https://api.example.com#frag",
        "ftp://api.example.com",
        "https://api.example.com:0",
    ] {
        assert!(
            parse_development_origin(bad).is_err(),
            "expected err: {bad}"
        );
    }
}

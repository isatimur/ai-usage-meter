use aium_core::{
    UpdateError, aium_free, aium_update_for, fetch_latest_version_with, parse_latest_version,
    update_for,
};
use serde_json::Value;
use std::ffi::{CStr, CString};
use std::io::{Read, Write};
use std::net::TcpListener;

const LATEST: &str = r#"{"tag_name":"v0.1.12","html_url":"https://example.com/not-ours"}"#;

#[test]
fn latest_version_drops_the_v() {
    assert_eq!(parse_latest_version(LATEST).unwrap(), "0.1.12");
}

#[test]
fn a_tag_that_is_not_three_numbers_is_an_error() {
    for tag in [
        "",
        "v",
        "v1.2",
        "v1.2.3.4",
        "v1.2.x",
        "v1.2.3-beta",
        "v1.+2.3",
        "v1.2.3/../../evil",
        "nightly",
    ] {
        let body = format!(r#"{{"tag_name":"{tag}"}}"#);
        assert!(
            matches!(parse_latest_version(&body), Err(UpdateError::Shape)),
            "{tag}"
        );
    }
    assert!(matches!(
        parse_latest_version("{}"),
        Err(UpdateError::Shape)
    ));
    assert!(matches!(
        parse_latest_version("not json"),
        Err(UpdateError::Shape)
    ));
}

#[test]
fn a_higher_version_is_an_update_and_links_to_our_release_page() {
    let update = update_for("0.1.11", "0.1.12").unwrap();
    assert_eq!(update.version, "0.1.12");
    assert_eq!(
        update.url,
        "https://github.com/isatimur/ai-usage-meter/releases/tag/v0.1.12"
    );
}

#[test]
fn versions_compare_as_numbers_not_as_text() {
    assert!(update_for("0.1.9", "0.1.10").is_some());
    assert!(update_for("0.1.10", "0.1.9").is_none());
    assert!(update_for("0.9.9", "1.0.0").is_some());
    assert!(update_for("0.2.0", "0.1.99").is_none());
}

#[test]
fn the_same_or_an_unreadable_version_is_no_update() {
    assert!(update_for("0.1.12", "0.1.12").is_none());
    assert!(update_for("0.1.12", "v0.1.12").is_none());
    assert!(update_for("dev", "0.1.12").is_none());
    assert!(update_for("0.1.11", "soon").is_none());
}

fn serve_once(
    status_line: &'static str,
    body: &'static str,
) -> (String, std::thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 2048];
        let n = stream.read(&mut buf).unwrap();
        let request = String::from_utf8_lossy(&buf[..n]).to_string();
        let response = format!(
            "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
        request
    });
    (base, handle)
}

#[test]
fn fetch_asks_for_the_latest_release_and_sends_nothing_about_the_user() {
    let (base, handle) = serve_once("200 OK", LATEST);
    assert_eq!(fetch_latest_version_with(&base).unwrap(), "0.1.12");
    let request = handle.join().unwrap().to_lowercase();
    assert!(request.starts_with("get /repos/isatimur/ai-usage-meter/releases/latest http"));
    assert!(request.contains("user-agent: ai-usage-meter\r\n"));
    assert!(!request.contains("authorization") && !request.contains("cookie"));
    assert!(!request.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn http_error_is_reported() {
    let (base, _handle) = serve_once("403 Forbidden", "");
    let error = fetch_latest_version_with(&base).unwrap_err();
    assert!(matches!(error, UpdateError::Http(403)));
    assert_eq!(error.to_string(), "GitHub returned HTTP 403");
}

#[test]
fn a_page_that_is_not_the_api_is_reported() {
    let (base, _handle) = serve_once("200 OK", "<html>Sign in to the Wi-Fi</html>");
    let error = fetch_latest_version_with(&base).unwrap_err();
    assert!(matches!(error, UpdateError::Shape));
    assert_eq!(error.to_string(), "GitHub returned an unexpected answer");
}

#[test]
fn no_connection_is_reported() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let error = fetch_latest_version_with(&base).unwrap_err();
    assert!(matches!(error, UpdateError::Transport(_)));
    assert!(error.to_string().starts_with("GitHub unreachable: "));
}

fn update_through_the_c_abi(current: &str, latest: &str) -> Value {
    let current = CString::new(current).unwrap();
    let latest = CString::new(latest).unwrap();
    unsafe {
        let p = aium_update_for(current.as_ptr(), latest.as_ptr());
        let value = serde_json::from_str(CStr::from_ptr(p).to_str().unwrap()).unwrap();
        aium_free(p);
        value
    }
}

#[test]
fn the_c_abi_gives_an_update_or_null() {
    assert_eq!(
        update_through_the_c_abi("0.1.11", "0.1.12")["update"]["version"],
        "0.1.12"
    );
    let none = update_through_the_c_abi("0.1.12", "0.1.12");
    assert!(none.get("update").is_some_and(Value::is_null));
}

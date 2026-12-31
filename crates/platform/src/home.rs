//! Calls Home Assistant's REST API:
//! <https://developers.home-assistant.io/docs/api/rest/>.

use std::time::Duration;

use deckflux_core::HomeAssistantServer;
use serde_json::json;

use crate::ExecuteError;

/// `light.toggle` as the two parts of the address. Only the characters names are
/// made of, so a shared profile cannot reach other addresses.
fn parts(service: &str) -> Option<(&str, &str)> {
    let plain = |s: &str| {
        !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    service.split_once('.').filter(|(domain, name)| plain(domain) && plain(name))
}

pub fn home_assistant(
    server: &HomeAssistantServer,
    service: &str,
    entity: &str,
) -> Result<(), ExecuteError> {
    let (domain, name) = parts(service).ok_or("error.homeService")?;
    if server.url.is_empty() {
        return Err("error.homeSetup".into());
    }
    let url = format!("{}/api/services/{domain}/{name}", server.url.trim_end_matches('/'));
    let body = if entity.is_empty() { json!({}) } else { json!({ "entity_id": entity }) };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        // The token must not follow a redirect somewhere else.
        .max_redirects(0)
        .build()
        .into();
    agent
        .post(&url)
        .header("authorization", &format!("Bearer {}", server.token))
        .header("content-type", "application/json")
        .send(body.to_string())
        .map_err(|e| format!("error.homeFailed|{e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    use super::*;

    #[test]
    fn calls_the_service_with_the_token() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            let mut request = String::new();
            let mut buffer = [0; 1024];
            while !request.ends_with('}') {
                let read = stream.read(&mut buffer).unwrap();
                assert!(read > 0, "{request}");
                request += &String::from_utf8_lossy(&buffer[..read]);
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n[]").unwrap();
            request
        });
        let settings = HomeAssistantServer { url, token: "secret".into() };
        home_assistant(&settings, "light.toggle", "light.desk").unwrap();
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /api/services/light/toggle "), "{request}");
        assert!(request.to_lowercase().contains("authorization: bearer secret"), "{request}");
        assert!(request.ends_with(r#"{"entity_id":"light.desk"}"#), "{request}");
        assert!(home_assistant(&settings, "../config", "").is_err());
    }
}

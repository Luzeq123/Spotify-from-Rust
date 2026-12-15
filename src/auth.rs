use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use reqwest::blocking::Client;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};
use url::Url;

pub type R<T> = Result<T, String>;
pub const REDIRECT: &str = "http://127.0.0.1:8897/callback";
const SCOPES: &str = "streaming user-read-email user-read-private user-library-read user-library-modify playlist-read-private playlist-read-collaborative playlist-modify-private user-read-playback-state user-modify-playback-state user-read-recently-played user-top-read";
fn challenge(v: &str) -> String {
    B64.encode(Sha256::digest(v.as_bytes()))
}
fn callback_at(target: &str, state: &str, path: &str) -> Option<String> {
    let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if url.path() != path || !url.query_pairs().any(|(k, v)| k == "state" && v == state) {
        return None;
    }
    url.query_pairs()
        .find(|(k, _)| k == "code")
        .map(|(_, v)| v.into_owned())
}
fn authorize(id: &str, redirect: &str, scopes: &str) -> R<(String, String)> {
    let listener = TcpListener::bind("127.0.0.1:8897").map_err(|_| "Порт 8897 занят")?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "Не удалось открыть порт")?;
    let verifier = B64.encode(rand::random::<[u8; 48]>());
    let state = B64.encode(rand::random::<[u8; 32]>());
    let mut u = Url::parse("https://accounts.spotify.com/authorize").unwrap();
    u.query_pairs_mut().extend_pairs([
        ("client_id", id),
        ("response_type", "code"),
        ("redirect_uri", redirect),
        ("scope", scopes),
        ("state", &state),
        ("code_challenge_method", "S256"),
        ("code_challenge", &challenge(&verifier)),
    ]);
    open::that(u.as_str()).map_err(|_| "Не удалось открыть браузер")?;
    let start = Instant::now();
    while start.elapsed().as_secs() < 150 {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            let _ = BufReader::new((&stream).take(8192)).read_line(&mut line);
            let code = line
                .strip_prefix("GET ")
                .and_then(|v| v.split_whitespace().next())
                .and_then(|v| {
                    callback_at(
                        v,
                        &state,
                        if redirect == REDIRECT {
                            "/callback"
                        } else {
                            "/login"
                        },
                    )
                });
            let message = if code.is_some() {
                "200 OK\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<!doctype html><meta charset=utf-8><title>Spotify from Rust</title><style>body{background:#121212;color:white;text-align:center;padding:20vh 5vw;font:18px Segoe UI}strong{color:#1ed760}</style><strong>Spotify from Rust</strong><h1>Вернись в приложение</h1>Ответ Spotify получен. Эту вкладку можно закрыть.<script>history.replaceState(null,'','/')</script>"
            } else {
                "400 Bad Request\r\nConnection: close\r\n\r\nInvalid callback."
            };
            let _ = write!(stream, "HTTP/1.1 {message}");
            if let Some(code) = code {
                return Ok((code, verifier));
            }
            if line.contains("error=access_denied") {
                return Err("Вход отменён".into());
            }
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    Err("Время входа истекло".into())
}
pub struct Auth {
    pub client: Client,
    pub id: String,
    audio: bool,
    token: String,
    until: Instant,
}
impl Auth {
    pub fn new() -> Self {
        Self {
            client: Client::builder()
                .timeout(Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap(),
            id: String::new(),
            audio: false,
            token: String::new(),
            until: Instant::now(),
        }
    }
    pub fn player() -> Self {
        let mut a = Self::new();
        a.id = librespot::core::config::SessionConfig::default().client_id;
        a.audio = true;
        a
    }
    fn vault(&self) -> R<keyring::Entry> {
        keyring::Entry::new(
            if self.audio {
                "SpotifyFromRust.Audio"
            } else {
                "PulseDeck"
            },
            &self.id,
        )
        .map_err(|_| "Хранилище Windows недоступно".into())
    }
    pub fn logout(&mut self) -> R<()> {
        self.token.clear();
        match self.vault()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            _ => Err("Не удалось удалить токен из Windows".into()),
        }
    }
    pub fn access(&mut self, login: bool) -> R<String> {
        if !login && !self.token.is_empty() && Instant::now() < self.until {
            return Ok(self.token.clone());
        }
        let vault = self.vault()?;
        let mut params = vec![("client_id", self.id.clone())];
        if login {
            let (redirect, scopes) = if self.audio {
                ("http://127.0.0.1:8897/login", "streaming user-read-private")
            } else {
                (REDIRECT, SCOPES)
            };
            let (code, v) = authorize(&self.id, redirect, scopes)?;
            params.extend([
                ("grant_type", "authorization_code".into()),
                ("redirect_uri", redirect.into()),
                ("code", code),
                ("code_verifier", v),
            ]);
        } else {
            params.extend([
                ("grant_type", "refresh_token".into()),
                (
                    "refresh_token",
                    vault.get_password().map_err(|_| "Войдите через Spotify")?,
                ),
            ]);
        }
        let data: Value = self
            .client
            .post("https://accounts.spotify.com/api/token")
            .form(&params)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.json())
            .map_err(|_| "Вход не удался. Проверьте Client ID и разрешения Spotify")?;
        if let Some(t) = data["refresh_token"].as_str() {
            vault
                .set_password(t)
                .map_err(|_| "Windows не сохранила токен")?
        }
        self.token = data["access_token"]
            .as_str()
            .ok_or("Spotify не вернул токен")?
            .into();
        self.until = Instant::now()
            + Duration::from_secs(
                data["expires_in"]
                    .as_u64()
                    .unwrap_or(3600)
                    .saturating_sub(90),
            );
        Ok(self.token.clone())
    }
}
#[cfg(test)]
mod tests {
    fn callback(target: &str, state: &str) -> Option<String> {
        super::callback_at(target, state, "/callback")
    }
    use super::*;
    #[test]
    fn pkce() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        )
    }
    #[test]
    fn check_callback() {
        assert_eq!(
            callback("/callback?state=g&code=a%2Bb", "g").as_deref(),
            Some("a+b")
        );
        assert!(callback("/callback?state=x&code=a", "g").is_none());
        assert!(callback("/other?state=g&code=a", "g").is_none())
    }
}

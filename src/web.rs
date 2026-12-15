use crate::auth::R;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
#[derive(Default)]
struct State {
    token: String,
    id: String,
    error: String,
    last: Option<Instant>,
}
pub struct Web(Arc<Mutex<State>>);
impl Drop for Web {
    fn drop(&mut self) {
        self.0.lock().unwrap().token.clear();
    }
}
impl Web {
    pub fn refresh(&self, token: String) {
        self.0.lock().unwrap().token = token;
    }
    pub fn device(&self) -> R<String> {
        let s = self.0.lock().unwrap();
        if !s.error.is_empty() {
            return Err(s.error.clone());
        }
        if s.last.is_some_and(|t| t.elapsed().as_secs() > 16) {
            return Err("Плеер Edge закрыт".into());
        }
        Ok(s.id.clone())
    }
    pub fn launch(token: String, muted: bool) -> R<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| "Нет локального порта")?;
        listener.set_nonblocking(true).map_err(|_| "Ошибка порта")?;
        let addr = listener.local_addr().unwrap();
        let key = format!(
            "{:032x}{:032x}",
            rand::random::<u128>(),
            rand::random::<u128>()
        );
        let url = format!("http://{addr}/#{key}");
        let web = Self(Arc::new(Mutex::new(State {
            token,
            ..Default::default()
        })));
        let state = web.0.clone();
        thread::spawn(move || {
            while !state.lock().unwrap().token.is_empty() {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(150));
                    continue;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let mut lines = BufReader::new((&stream).take(8192))
                    .lines()
                    .map_while(Result::ok);
                let Some(first) = lines.next() else { continue };
                let mut host = false;
                let mut valid = false;
                for line in lines.take_while(|l| !l.is_empty()) {
                    if let Some((name, v)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("host") {
                            host = v.trim() == addr.to_string()
                        }
                        if name.eq_ignore_ascii_case("authorization") {
                            valid = v.trim() == format!("Bearer {key}")
                        }
                    }
                }
                if !host {
                    continue;
                }
                let mut body = String::new();
                let mut mime = "text/plain";
                if first == "GET / HTTP/1.1" {
                    mime = "text/html";
                    body = include_str!("player.html")
                        .replace("VOLUME", if muted { "0" } else { "0.35" });
                } else if first.starts_with("POST /") && valid {
                    let path = first.split_whitespace().nth(1).unwrap_or("");
                    let mut s = state.lock().unwrap();
                    s.last = Some(Instant::now());
                    match path {
                        "/token" => body = s.token.clone(),
                        "/alive" => body = "ok".into(),
                        "/resume" => s.error.clear(),
                        "/gesture" => {
                            s.error = "Разреши звук в окне Edge".into();
                        }
                        "/closed" => s.error = "Плеер Edge закрыт".into(),
                        "/auth" => s.error = "SDK не принял авторизацию Spotify".into(),
                        "/error" => s.error = "Ошибка воспроизведения Spotify SDK".into(),
                        _ => {
                            if let Some(id) = path.strip_prefix("/ready/").filter(|id| {
                                id.len() >= 16
                                    && id.len() <= 128
                                    && id.bytes().all(|b| b.is_ascii_alphanumeric())
                            }) {
                                s.id = id.into();
                                s.error.clear();
                                body = "ok".into()
                            }
                        }
                    }
                } else {
                    continue;
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: {mime}; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: frame-ancestors 'none'; script-src 'unsafe-inline' https://sdk.scdn.co; object-src 'none'; base-uri 'none'\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        let edge =
            std::path::PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap_or_default())
                .join("Microsoft/Edge/Application/msedge.exe");
        std::process::Command::new(edge)
            .arg(format!("--app={url}"))
            .args(["--window-size=420,270", "--start-minimized"])
            .spawn()
            .map_err(|_| "Не удалось открыть Microsoft Edge")?;
        let start = Instant::now();
        while start.elapsed().as_secs() < 25 {
            if !web.device()?.is_empty() {
                return Ok(web);
            }
            thread::sleep(Duration::from_millis(120))
        }
        Err("Spotify SDK не подключился за 25 секунд".into())
    }
}

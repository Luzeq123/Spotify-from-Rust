use crate::auth::{Auth, R};
use librespot::{
    connect::{ConnectConfig, Spirc},
    core::{
        Session,
        authentication::Credentials,
        config::{DeviceType, SessionConfig},
    },
    playback::{
        audio_backend,
        config::{AudioFormat, Bitrate, PlayerConfig},
        mixer,
        player::Player,
    },
};
use reqwest::Method;
use serde_json::{Value as V, json};
use std::{
    sync::mpsc::{Receiver, Sender},
    time::{Duration, Instant},
};
use tokio::runtime::Runtime;

pub enum Job {
    Login(String, bool, u16, bool),
    Logout,
    Audio(u16, bool),
    Page(String, String),
    Devices,
    Poll,
    Action(Method, String, V),
    Play(V, String),
    Select(String),
}
pub enum Msg {
    Ready(bool),
    Audio(String),
    Page(String, String, V),
    Devices(V),
    Now(V),
    Note(String),
    Target(String),
}
pub fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
fn rate(k: u16) -> Bitrate {
    match k {
        96 => Bitrate::Bitrate96,
        160 => Bitrate::Bitrate160,
        _ => Bitrate::Bitrate320,
    }
}
struct Local {
    sp: Spirc,
    session: Session,
}
impl Drop for Local {
    fn drop(&mut self) {
        let _ = self.sp.shutdown();
        self.session.shutdown()
    }
}
async fn start(tx: Sender<Msg>, token: String, q: u16, norm: bool) -> R<Local> {
    let session = Session::new(SessionConfig::default(), None);
    let backend = audio_backend::find(None).ok_or("Нет аудиовыхода")?;
    let mix = mixer::find(None).ok_or("Нет микшера")?(Default::default())
        .map_err(|_| "Ошибка микшера")?;
    let cfg = PlayerConfig {
        bitrate: rate(q),
        normalisation: norm,
        gapless: true,
        ..Default::default()
    };
    let player = Player::new(cfg, session.clone(), mix.get_soft_volume(), move || {
        Box::new(crate::meter::Meter(backend(None, AudioFormat::default())))
    });
    let mut events = player.get_player_event_channel();
    tokio::spawn(async move {
        while let Some(ev) = events.recv().await {
            use librespot::playback::player::PlayerEvent;
            match ev {
                PlayerEvent::Unavailable { .. } => {
                    let _=tx.send(Msg::Note("Spotify не выдал аудио для этого трека. Проверь доступность через Spotify Connect.".into()));
                }
                PlayerEvent::Playing { .. } => {
                    let _ = tx.send(Msg::Audio(format!("Этот ПК · {q} кбит/с")));
                }
                _ => {}
            }
        }
    });
    let cfg = ConnectConfig {
        name: crate::NAME.into(),
        device_type: DeviceType::Computer,
        ..Default::default()
    };
    let (sp, task) = tokio::time::timeout(
        Duration::from_secs(22),
        Spirc::new(
            cfg,
            session.clone(),
            Credentials::with_access_token(token),
            player,
            mix,
        ),
    )
    .await
    .map_err(|_| "Spotify Connect не ответил")?
    .map_err(|_| "Spotify не подключил локальный плеер. Выберите другое устройство")?;
    tokio::spawn(task);
    Ok(Local { sp, session })
}
struct Worker {
    auth: Auth,
    rt: Runtime,
    local: Option<Local>,
    quality: u16,
    norm: bool,
    native: Auth,
    tx: Sender<Msg>,
    target: String,
    blocked: Instant,
}
impl Worker {
    fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
    }
    fn api(&mut self, method: Method, path: &str, body: V) -> R<V> {
        if Instant::now() < self.blocked {
            return Err("Лимит Spotify. Повторите позже".into());
        }
        let token = self.auth.access(false)?;
        let read = method == Method::GET;
        let mut req = self
            .auth
            .client
            .request(method, format!("https://api.spotify.com/v1/{path}"))
            .bearer_auth(token);
        if !body.is_null() {
            req = req.json(&body)
        } else {
            req = req.header("Content-Length", 0)
        }
        let r = req.send().map_err(|_| "Нет соединения с Spotify")?;
        match r.status().as_u16() {
            204 => Ok(V::Null),
            200..=299 => {
                let b = r.bytes().map_err(|_| "Ответ прерван")?;
                if !read || b.iter().all(u8::is_ascii_whitespace) {
                    Ok(V::Null)
                } else {
                    serde_json::from_slice(&b).map_err(|_| "Ошибка ответа Spotify".into())
                }
            }
            401 => Err("Сессия истекла. Войдите заново".into()),
            403 => Err("Spotify запретил действие. Проверьте права приложения и Premium".into()),
            404 => Err("Объект не найден или нет активного устройства".into()),
            429 => {
                let s = r
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                    .unwrap_or(30)
                    .min(86400);
                self.blocked = Instant::now() + Duration::from_secs(s);
                Err(format!("Пауза по запросу Spotify: {s} с"))
            }
            s => Err(format!("Spotify вернул HTTP {s}")),
        }
    }
    fn pc(&mut self) {
        self.local = None;
        self.target = "@pc".into();
        self.send(Msg::Target(self.target.clone()));
        self.send(Msg::Audio(format!("Этот ПК · {} кбит/с", self.quality)));
    }
    fn audio(&mut self, q: u16, n: bool, interactive: bool) -> R<()> {
        self.quality = q;
        self.norm = n;
        self.local = None;
        self.target.clear();
        self.send(Msg::Target(String::new()));
        self.send(Msg::Audio("Подключаем ПК…".into()));
        let token = self.native.access(false).or_else(|_| {
            if interactive {
                self.native.access(true)
            } else {
                Err("Открой настройки и подключи встроенный плеер".into())
            }
        })?;
        match self.rt.block_on(start(self.tx.clone(), token, q, n)) {
            Ok(local) => {
                self.target = local.session.device_id().into();
                self.local = Some(local);
                self.send(Msg::Target(self.target.clone()));
                self.send(Msg::Audio(format!("ПК · {q} кбит/с")))
            }
            Err(e) => {
                self.pc();
                return Err(e);
            }
        }
        Ok(())
    }
    fn run(&mut self, j: Job) -> R<()> {
        use Job::*;
        match j {
            Login(id, interactive, q, n) => {
                self.quality = q;
                self.norm = n;
                self.auth.id = id;
                if let Err(e) = self.auth.access(interactive) {
                    self.send(Msg::Ready(false));
                    return Err(e);
                }
                self.send(Msg::Ready(true));
                self.pc();
            }
            Logout => {
                self.local = None;
                self.target.clear();

                let _ = self.native.logout();
                self.auth.logout()?;
                self.send(Msg::Ready(false))
            }
            Audio(q, n) => {
                if let Err(e) = self.audio(q, n, true) {
                    self.pc();
                    return Err(e);
                }
            }
            Page(title, path) => {
                let v = match self.api(Method::GET, &path, V::Null) {
                    Ok(v) => v,
                    Err(e) => {
                        if title == "@likes" {
                            self.send(Msg::Page(title, path, V::Null))
                        }
                        return Err(e);
                    }
                };
                self.send(Msg::Page(title, path, v))
            }
            Devices => {
                let v = self.api(Method::GET, "me/player/devices", V::Null)?;
                self.send(Msg::Devices(v))
            }
            Poll => {
                let v = self.api(
                    Method::GET,
                    "me/player?additional_types=track,episode",
                    V::Null,
                )?;
                if self.target.is_empty() || v["device"]["id"] == self.target {
                    self.send(Msg::Now(v))
                } else {
                    self.send(Msg::Now(V::Null))
                }
            }
            Action(m, p, v) => {
                self.api(m, &p, v)?;
                self.send(Msg::Note("Готово".into()))
            }
            Play(mut body, suffix) => {
                if self.target == "@pc" {
                    if suffix != "play" {
                        return Err("Выбери трек".into());
                    }
                    if let Err(e) = self.audio(self.quality, self.norm, false) {
                        self.pc();
                        return Err(e);
                    }
                    if body.is_null() && suffix == "play" {
                        let v = self.api(Method::GET, "me/tracks?limit=1", V::Null)?;
                        let first = crate::items(&v).into_iter().next().ok_or("Выбери трек")?;
                        body = json!({"uris":[first["uri"]]});
                    }
                }
                if let Some(local) = &self.local
                    && local.session.device_id() == self.target
                {
                    use librespot::connect::{LoadRequest, LoadRequestOptions};
                    let sp = &local.sp;
                    let result = match suffix.as_str() {
                        "play" if body["uris"].is_array() => {
                            let tracks: Vec<String> = serde_json::from_value(body["uris"].clone())
                                .map_err(|_| "Ошибка списка треков")?;
                            if tracks.is_empty() {
                                return Err("Нет треков для воспроизведения".into());
                            }
                            Some(sp.activate().and_then(|_| {
                                sp.load(LoadRequest::from_tracks(
                                    tracks,
                                    LoadRequestOptions {
                                        start_playing: true,
                                        ..Default::default()
                                    },
                                ))
                            }))
                        }
                        "play" if body.is_null() => Some(sp.play()),
                        "pause" => Some(sp.pause()),
                        "next" => Some(sp.next()),
                        "previous" => Some(sp.prev()),
                        _ => None,
                    };
                    if let Some(result) = result {
                        return result.map_err(|_| "Встроенный плеер отключён".into());
                    }
                }
                let mut p = format!("me/player/{suffix}");
                if !self.target.is_empty() {
                    p.push_str(&format!(
                        "{}device_id={}",
                        if p.contains('?') { '&' } else { '?' },
                        enc(&self.target)
                    ))
                }
                let method =
                    if suffix == "next" || suffix == "previous" || suffix.starts_with("queue?") {
                        Method::POST
                    } else {
                        Method::PUT
                    };
                self.api(method, &p, body)?;
            }
            Select(id) => {
                if id == "@pc" {
                    self.pc();
                    return Ok(());
                }
                if !id.is_empty() {
                    self.api(
                        Method::PUT,
                        "me/player",
                        json!({"device_ids":[id],"play":false}),
                    )?;
                }
                self.target = id;
                self.send(Msg::Target(self.target.clone()))
            }
        }
        Ok(())
    }
}
pub fn worker(rx: Receiver<Job>, tx: Sender<Msg>) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let mut w = Worker {
        auth: Auth::new(),
        rt,
        local: None,
        quality: 320,
        norm: true,
        native: Auth::player(),
        tx,
        target: String::new(),
        blocked: Instant::now(),
    };
    for j in rx {
        if let Err(e) = w.run(j) {
            w.send(Msg::Note(e))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quality() {
        assert_eq!(rate(96), Bitrate::Bitrate96);
        assert_eq!(rate(160), Bitrate::Bitrate160);
        assert_eq!(rate(320), Bitrate::Bitrate320)
    }
    #[test]
    fn query() {
        assert_eq!(enc("A & B"), "A+%26+B")
    }
}

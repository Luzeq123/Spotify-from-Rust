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
    Library(String, bool),
    ReloadLikes,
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
async fn start(token: String, q: u16, norm: bool) -> R<Local> {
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
    web: Option<crate::web::Web>,
    web_mode: bool,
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
            403 if path=="me" || path.starts_with("me/tracks?") || path.starts_with("search?")=>Err("Spotify 403. Проверь доступ аккаунта в User Management или введи свой Client ID в настройках подключения.".into()),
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
        self.web_mode = true;
        self.target = "@pc".into();
        self.send(Msg::Target(self.target.clone()));
        self.send(Msg::Audio("Этот ПК · Spotify SDK".into()))
    }
    fn connect_web(&mut self) -> R<()> {
        if let Some(w) = &self.web
            && let Ok(id) = w.device()
            && !id.is_empty()
        {
            self.target = id;
            self.send(Msg::Target(self.target.clone()));
            return Ok(());
        }
        self.web = None;
        self.send(Msg::Audio("Подключаем звук…".into()));
        let token = self.auth.access(false)?;
        let w = crate::web::Web::launch(token, cfg!(test))?;
        self.target = w.device()?;
        self.web = Some(w);
        self.send(Msg::Target(self.target.clone()));
        self.send(Msg::Audio("Этот ПК · Spotify SDK".into()));
        Ok(())
    }
    fn audio(&mut self, q: u16, n: bool) -> R<()> {
        self.web = None;
        self.web_mode = false;
        self.local = None;
        self.target.clear();
        self.send(Msg::Target(String::new()));
        self.send(Msg::Audio("Подключаем ПК…".into()));
        let token = self
            .native
            .access(false)
            .or_else(|_| self.native.access(true))?;
        match self.rt.block_on(start(token, q, n)) {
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
            Login(id, interactive, _q, _n) => {
                self.auth.id = id;
                if let Err(e) = self.auth.access(interactive) {
                    self.send(Msg::Ready(false));
                    return Err(e);
                }
                if let Err(e) = self.api(Method::GET, "me", V::Null) {
                    self.send(Msg::Ready(false));
                    return Err(e);
                }
                self.send(Msg::Ready(true));
                self.pc();
            }
            Logout => {
                self.local = None;
                self.target.clear();
                self.web = None;
                let _ = self.native.logout();
                self.auth.logout()?;
                self.send(Msg::Ready(false))
            }
            Audio(q, n) => {
                if let Err(e) = self.audio(q, n) {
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
                let uris: Vec<String> = if path.starts_with("search?") {
                    crate::items(&v)
                        .iter()
                        .filter_map(|v| v["uri"].as_str())
                        .filter(|u| u.starts_with("spotify:track:"))
                        .map(str::to_owned)
                        .collect()
                } else {
                    vec![]
                };
                self.send(Msg::Page(title, path, v));
                if !uris.is_empty()
                    && let Ok(flags) = self.api(
                        Method::GET,
                        &format!("me/library/contains?uris={}", enc(&uris.join(","))),
                        V::Null,
                    )
                    && let Some(flags) = flags.as_array()
                {
                    for (uri, flag) in uris.into_iter().zip(flags) {
                        self.send(Msg::Library(uri, *flag == true))
                    }
                }
            }
            Devices => {
                let v = self.api(Method::GET, "me/player/devices", V::Null)?;
                self.send(Msg::Devices(v))
            }
            Poll => {
                if let Some(web) = &mut self.web {
                    web.refresh(self.auth.access(false)?);
                    if let Err(e) = web.device() {
                        if self.web_mode {
                            self.send(Msg::Note(e.clone()));
                        }
                        {
                            self.web = None;
                            if self.web_mode {
                                self.pc()
                            }
                        }
                    }
                }
                let v = self.api(
                    Method::GET,
                    "me/player?additional_types=track,episode",
                    V::Null,
                )?;
                if !self.web_mode || v["device"]["id"] == self.target {
                    self.send(Msg::Now(v))
                } else {
                    self.send(Msg::Now(V::Null))
                }
            }
            Action(m, p, v) => {
                let save = m == Method::PUT;
                self.api(m, &p, v)?;
                if let Some(query) = p.strip_prefix("me/library?")
                    && let Some((_, uri)) = url::form_urlencoded::parse(query.as_bytes()).next()
                    && uri.starts_with("spotify:track:")
                {
                    self.send(Msg::Library(uri.into_owned(), save));
                    self.send(Msg::Note(
                        if save {
                            "Добавлено в «Любимые треки»"
                        } else {
                            "Убрано из «Любимых треков»"
                        }
                        .into(),
                    ));
                    self.send(Msg::ReloadLikes);
                    return Ok(());
                }
                self.send(Msg::Note("Готово".into()))
            }
            Play(mut body, suffix) => {
                if self.web_mode {
                    if suffix != "play" && self.web.is_none() {
                        return Err("Сначала выбери трек".into());
                    }
                    let fresh = self.web.is_none();
                    if let Err(e) = self.connect_web() {
                        self.pc();
                        return Err(e);
                    }
                    if fresh && body.is_null() && suffix == "play" {
                        let v = self.api(Method::GET, "me/tracks?limit=1", V::Null)?;
                        let first = crate::items(&v).into_iter().next().ok_or("Выбери трек")?;
                        body = json!({"uris":[first["uri"]]});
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
                if suffix == "play" || suffix == "pause" {
                    self.run(Job::Poll)?
                }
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
                self.web_mode = self
                    .web
                    .as_ref()
                    .is_some_and(|w| w.device().ok().as_ref() == Some(&id));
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
        web: None,
        web_mode: true,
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

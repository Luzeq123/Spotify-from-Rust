#![windows_subsystem = "windows"]
mod art;
mod auth;
mod desktop;
mod web;

const HOME: &str = "me/player/recently-played?limit=40";
const LISTS: &str = "me/playlists?limit=40";
mod look;
mod meter;
mod shell;
use look::*;
mod engine;
use eframe::egui::{self as e, Color32 as C, RichText as T, Ui, ViewportCommand as VC, vec2};
fn paint_cell(u: &mut Ui, b: e::UiBuilder, f: impl FnOnce(&mut Ui)) {
    let mut child = u.new_child(b);
    f(&mut child)
}
use engine::{Job, Msg, enc};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value as V, json};
use std::{
    fs,
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};
const MINT: C = C::from_rgb(30, 215, 96);
const BG: C = C::from_rgb(0, 0, 0);
const LIKES: &str = "me/tracks?limit=50";
fn text(v: &V) -> &str {
    v.as_str().unwrap_or("")
}
fn clock(ms: u64) -> String {
    format!("{}:{:02}", ms / 60000, ms / 1000 % 60)
}
fn by(v: &V) -> String {
    let names = v["artists"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| text(&a["name"]))
        .collect::<Vec<_>>()
        .join(", ");
    if !names.is_empty() {
        return names;
    }
    for f in [
        &v["show"]["name"],
        &v["publisher"],
        &v["owner"]["display_name"],
        &v["album"]["name"],
    ] {
        if !text(f).is_empty() {
            return text(f).into();
        }
    }
    text(&v["type"]).into()
}
fn items(v: &V) -> Vec<V> {
    let mut out = vec![];
    for key in [
        "items",
        "queue",
        "tracks",
        "albums",
        "artists",
        "playlists",
        "shows",
        "episodes",
    ] {
        let a = &v[key];
        if let Some(rows) = a.as_array().or_else(|| a["items"].as_array()) {
            for row in rows {
                let item = ["item", "track", "album", "show", "episode"]
                    .iter()
                    .find_map(|k| {
                        if row["uri"].is_null() && row[*k].is_object() {
                            Some(&row[*k])
                        } else {
                            None
                        }
                    })
                    .unwrap_or(row);
                if text(&item["uri"]).starts_with("spotify:") {
                    out.push(item.clone())
                }
            }
        }
    }
    out
}
fn next_path(v: &V) -> Option<String> {
    let u = url::Url::parse(v.as_str()?).ok()?;
    if u.host_str() != Some("api.spotify.com") {
        return None;
    }
    Some(
        u.as_str()
            .strip_prefix("https://api.spotify.com/v1/")?
            .into(),
    )
}
#[derive(Serialize, Deserialize)]
struct Pref {
    #[serde(default)]
    theme: Theme,
    id: String,
    q: u16,
    norm: bool,
}
impl Pref {
    fn path() -> std::path::PathBuf {
        directories::BaseDirs::new()
            .unwrap()
            .config_dir()
            .join("Spotify from Rust")
            .join("native.json")
    }
    fn save(&self) {
        let path = Self::path();
        let _ = fs::create_dir_all(path.parent().unwrap());
        let _ = fs::write(path, serde_json::to_vec(self).unwrap());
    }
}
struct Deck {
    desktop: desktop::Desktop,
    logo: e::TextureHandle,
    sort: bool,
    filter: String,
    detail: bool,
    saved_volume: u64,
    tx: Sender<Job>,
    rx: Receiver<Msg>,
    pref: Pref,
    ready: bool,
    busy: bool,
    mini: bool,
    query: String,
    kind: usize,
    title: String,
    path: String,
    art: art::Art,
    lists: Vec<V>,
    rows: Vec<V>,
    now: V,
    devices: Vec<V>,
    target: String,
    note: String,
    audio: String,
    settings: bool,
    last: Instant,
    seen: Instant,
    progress: u64,
    vol: u64,
    next: Option<String>,
    back: Vec<(String, String)>,
    new_list: String,
    add_uri: String,
    timer: Option<Instant>,
    polling: bool,
}
impl Deck {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        fonts(&cc.egui_ctx);
        let logo = cc.egui_ctx.load_texture(
            "spotify",
            e::ColorImage::from_rgba_unmultiplied([256, 256], &icon().rgba),
            e::TextureOptions::LINEAR,
        );
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals = e::Visuals::dark();
        style.visuals.panel_fill = BG;
        style.visuals.widgets.inactive.bg_fill = C::from_rgb(38, 46, 59);
        style.visuals.selection.bg_fill = C::from_rgb(26, 86, 75);
        style.visuals.hyperlink_color = MINT;
        style.visuals.override_text_color = Some(C::from_rgb(232, 237, 245));
        style.spacing.item_spacing = vec2(9., 9.);
        style.spacing.button_padding = vec2(11., 7.);
        style
            .text_styles
            .insert(e::TextStyle::Body, e::FontId::proportional(16.));
        style
            .text_styles
            .insert(e::TextStyle::Button, e::FontId::proportional(15.));
        cc.egui_ctx.set_style(style);
        let (tx, j) = channel();
        let (t, rx) = channel();
        std::thread::spawn(move || engine::worker(j, t));
        let mut pref: Pref = fs::read(Pref::path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Pref {
                id: String::new(),
                q: 320,
                norm: true,
                theme: Theme::default(),
            });
        if pref.id.is_empty() {
            pref.id = option_env!("SPOTIFY_CLIENT_ID").unwrap_or_default().into();
        }
        let busy = pref.id.len() == 32 && pref.id.bytes().all(|c| c.is_ascii_hexdigit());
        if busy {
            let _ = tx.send(Job::Login(pref.id.clone(), false, pref.q, pref.norm));
        }
        Self {
            desktop: Default::default(),
            logo,
            sort: false,
            filter: String::new(),
            detail: true,
            saved_volume: 50,
            tx,
            rx,
            pref,
            ready: false,
            busy,
            mini: false,
            query: String::new(),
            kind: 0,
            title: "Любимые треки".into(),
            path: LIKES.into(),
            art: art::Art::new(),
            lists: vec![],
            rows: vec![],
            now: V::Null,
            devices: vec![],
            target: String::new(),
            note: String::new(),
            audio: String::new(),
            settings: false,
            last: Instant::now(),
            seen: Instant::now(),
            progress: 0,
            vol: 50,
            next: None,
            back: vec![],
            new_list: String::new(),
            add_uri: String::new(),
            timer: None,
            polling: false,
        }
    }
    fn send(&self, j: Job) {
        let _ = self.tx.send(j);
    }
    fn page(&mut self, title: &str, path: &str) {
        self.desktop.search_due = None;
        if path != self.path && !(self.path.starts_with("search?") && path.starts_with("search?")) {
            self.desktop.forward.clear();
            self.back.push((self.title.clone(), self.path.clone()));
        }
        self.settings = false;
        self.title = title.into();
        if self.path == LIKES {
            if self.desktop.reverse {
                self.rows.reverse()
            }
            self.desktop.saved = std::mem::take(&mut self.rows);
        }
        self.path = path.into();
        self.next = None;
        self.rows.clear();
        self.desktop.find = false;
        self.desktop.track_filter.clear();
        self.desktop.reverse = false;
        self.desktop.total = 0;
        if path == LIKES {
            self.rows = std::mem::take(&mut self.desktop.saved);
            self.desktop.total = self.desktop.saved_total;
            self.note.clear();
            if !self.desktop.started {
                self.desktop.started = true;
                self.desktop.cursor = Some(LIKES.into());
                self.note = "Загрузка…".into();
            }
            return;
        }
        if path == "@browse" {
            self.note.clear();
            return;
        }
        self.note = "Загрузка…".into();
        self.send(Job::Page(title.into(), path.into()))
    }
    fn play(&mut self, p: &str, b: V) {
        self.send(Job::Play(b, p.into()));
        self.last = Instant::now() - Duration::from_secs(3)
    }
    fn events(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Ready(ok) => {
                    let was_ready = self.ready;
                    self.ready = ok;
                    self.busy = false;
                    self.note.clear();
                    if ok {
                        self.pref.save();
                        self.page("Главная", HOME);
                        self.send(Job::Page("@profile".into(), "me".into()));
                        self.send(Job::Page(
                            "@artists".into(),
                            "me/top/artists?limit=20".into(),
                        ));
                        self.back.clear();
                        self.send(Job::Page("Плейлисты".into(), LISTS.into()));
                        self.send(Job::Devices)
                    } else {
                        if was_ready {
                            self.pref.save();
                        }
                        self.now = V::Null;
                        self.devices.clear();
                        self.lists.clear();
                        self.desktop = Default::default();
                        self.art = art::Art::new();
                        self.rows.clear();
                        self.back.clear();
                        self.target.clear();
                        self.settings = false;
                        self.timer = None;
                        self.query.clear();
                        self.add_uri.clear();
                        self.polling = false;
                    }
                }
                Msg::Page(t, p, v) => {
                    if t == "@likes" {
                        if !self.ready || self.desktop.cursor.as_deref() != Some(&p) {
                            continue;
                        }
                        self.desktop.pending = false;
                        if v.is_null() {
                            self.desktop.fetch_at = Some(Instant::now() + Duration::from_secs(30));
                            continue;
                        }
                        self.desktop.saved_total = v["total"].as_u64().unwrap_or_default();
                        let mut batch = items(&v);
                        batch.retain(|v| self.desktop.seen_ids.insert(text(&v["uri"]).into()));
                        if self.path == LIKES {
                            if self.note == "Загрузка…" {
                                self.note.clear()
                            }
                            self.desktop.total = self.desktop.saved_total;
                            if self.desktop.reverse {
                                self.rows.splice(..0, batch.into_iter().rev());
                            } else {
                                self.rows.extend(batch)
                            }
                        } else {
                            self.desktop.saved.extend(batch)
                        }
                        self.desktop.cursor = next_path(&v["next"])
                            .filter(|n| n.starts_with("me/tracks?") && n != &p);
                        self.desktop.fetch_at = Some(Instant::now() + Duration::from_millis(450));
                        continue;
                    }
                    if t == "@side" {
                        self.desktop.side = items(&v);
                        continue;
                    }
                    if t == "@profile" {
                        self.desktop.profile = v;
                        continue;
                    }
                    if t == "@artists" {
                        self.desktop.artists = items(&v);
                        continue;
                    }
                    if p == LISTS {
                        self.lists = items(&v);
                    }
                    if self.path == p {
                        self.title = t;
                        self.rows = items(&v);
                        self.desktop.total = v["total"].as_u64().unwrap_or(self.rows.len() as u64);
                        self.next = next_path(&v["next"]).or_else(|| {
                            [
                                "tracks",
                                "albums",
                                "artists",
                                "playlists",
                                "shows",
                                "episodes",
                            ]
                            .iter()
                            .find_map(|k| next_path(&v[*k]["next"]))
                        });
                        if self.note == "Загрузка…" {
                            self.note.clear()
                        }
                    }
                }
                Msg::Devices(v) => {
                    self.devices = v["devices"].as_array().cloned().unwrap_or_default()
                }
                Msg::Audio(s) => self.audio = s,
                Msg::Now(v) => {
                    self.polling = false;
                    self.seen = Instant::now();
                    self.progress = v["progress_ms"].as_u64().unwrap_or(0);
                    self.vol = v["device"]["volume_percent"].as_u64().unwrap_or(self.vol);
                    self.now = v
                }
                Msg::Library(uri, yes) => {
                    if yes {
                        self.desktop.liked.insert(uri);
                    } else {
                        self.desktop.liked.remove(&uri);
                    }
                }
                Msg::ReloadLikes => {
                    if self.path == LIKES {
                        self.rows.clear()
                    }
                    self.desktop.saved.clear();
                    self.desktop.seen_ids.clear();
                    self.desktop.pending = false;
                    self.desktop.fetch_at = None;
                    self.desktop.started = self.path == LIKES;
                    self.desktop.cursor = self.desktop.started.then(|| LIKES.to_owned());
                }
                Msg::Note(s) => {
                    self.polling = false;
                    self.note = s
                }
                Msg::Target(s) => self.target = s,
            }
        }
        if self.ready
            && !self.desktop.pending
            && self.desktop.fetch_at.is_none_or(|t| Instant::now() >= t)
            && let Some(p) = self.desktop.cursor.clone()
        {
            self.desktop.pending = true;
            self.send(Job::Page("@likes".into(), p));
        }
        if self.ready && !self.polling && self.last.elapsed().as_secs() >= 4 {
            self.polling = true;
            self.send(Job::Poll);
            self.last = Instant::now()
        }
        if self.timer.is_some_and(|t| Instant::now() >= t) {
            self.timer = None;
            self.play("pause", V::Null)
        }
    }
    fn sound(&mut self, u: &mut Ui) {
        u.label(bold("Качество звука · только librespot", 16.));
        if self.ready {
            u.horizontal(|u| {
                u.colored_label(self.pref.theme.sub(), "Качество стриминга на ПК");
                u.with_layout(e::Layout::right_to_left(e::Align::Center), |u| {
                    e::ComboBox::from_id_salt("quality")
                        .width(192.)
                        .selected_text(format!("{} кбит/с", self.pref.q))
                        .show_ui(u, |u| {
                            for q in [96, 160, 320] {
                                u.selectable_value(&mut self.pref.q, q, format!("{q} кбит/с"));
                            }
                        });
                });
            });
            u.horizontal(|u| {
                u.colored_label(self.pref.theme.sub(), "Выравнивать громкость");
                u.with_layout(e::Layout::right_to_left(e::Align::Center), |u| {
                    let (r, res) = u.allocate_exact_size(vec2(42., 24.), e::Sense::click());
                    if res.clicked() {
                        self.pref.norm = !self.pref.norm
                    }
                    u.painter().rect_filled(
                        r,
                        12.,
                        if self.pref.norm {
                            self.pref.theme.a()
                        } else {
                            C::GRAY
                        },
                    );
                    u.painter().circle_filled(
                        r.center() + vec2(if self.pref.norm { 9. } else { -9. }, 0.),
                        10.,
                        C::WHITE,
                    );
                });
            });
            return;
        }
        u.horizontal(|u| {
            for q in [96, 160, 320] {
                u.selectable_value(&mut self.pref.q, q, format!("{q} кбит/с"));
            }
        });
        u.checkbox(&mut self.pref.norm, "Выравнивать громкость");
    }
    fn login(&mut self, u: &mut Ui) {
        u.vertical_centered(|u| {
            u.add_space(16.);
            u.image((self.logo.id(), vec2(56., 56.)));
            u.add_space(12.);
            u.label(bold("Вход в Spotify from Rust", 32.));
            u.colored_label(
                self.pref.theme.sub(),
                "Неофициальный клиент для Spotify Premium",
            );
            u.add_space(22.);
        });
        if self.pref.id.is_empty() {
            u.label("Для первого входа создай своё приложение Spotify. Нужен Premium.");
        }
        e::CollapsingHeader::new("Настройки подключения")
            .default_open(self.pref.id.is_empty())
            .open(if self.note.contains("403") {
                Some(true)
            } else {
                None
            })
            .show(u, |u| {
                u.hyperlink_to(
                    T::new("1. Создать приложение в Spotify Dashboard ↗")
                        .color(self.pref.theme.a())
                        .underline(),
                    "https://developer.spotify.com/dashboard",
                );
                u.label("2. Включи Web API и добавь Redirect URI");
                u.horizontal(|u| {
                    u.monospace(auth::REDIRECT);
                    if u.button("Копировать").clicked() {
                        u.ctx().copy_text(auth::REDIRECT.into())
                    }
                });
                u.label("3. Вставь Client ID без секрета приложения.");
                u.add(
                    e::TextEdit::singleline(&mut self.pref.id)
                        .hint_text("Client ID")
                        .desired_width(345.),
                );
                u.add_space(12.);
            });
        u.add_space(12.);
        u.add_space(12.);
        let valid = self.pref.id.trim().len() == 32
            && self.pref.id.trim().bytes().all(|c| c.is_ascii_hexdigit());
        if u.add_enabled(
            valid && !self.busy,
            e::Button::new(
                bold(
                    if self.busy {
                        "Подключаемся…"
                    } else {
                        "Войти через Spotify"
                    },
                    16.,
                )
                .color(ink(self.pref.theme.a())),
            )
            .min_size(vec2(450., 45.))
            .fill(self.pref.theme.a())
            .corner_radius(24.),
        )
        .clicked()
        {
            self.pref.id = self.pref.id.trim().into();
            self.busy = true;
            self.note.clear();
            self.send(Job::Login(
                self.pref.id.clone(),
                true,
                self.pref.q,
                self.pref.norm,
            ))
        }
        if self.busy {
            u.spinner();
            u.label("Ожидаем авторизацию…");
        }
        u.vertical_centered(|u| {
            u.add_space(8.);
            u.colored_label(
                self.pref.theme.sub(),
                "Вход откроется на accounts.spotify.com",
            );
            u.add_space(18.);
            u.separator();
            u.add_space(10.);
            u.label("Слушай на этом ПК без Spotify Desktop");
            u.colored_label(self.pref.theme.sub(), "Встроенный плеер · Spotify SDK");
            u.add_space(12.);
        });
        u.colored_label(self.pref.theme.a(), &self.note);
    }

    fn prefs(&mut self, u: &mut Ui) {
        u.heading("Звук и устройства");
        u.label(&self.audio);
        u.separator();
        if u.button("Слушать на этом ПК · Spotify SDK").clicked() {
            self.send(Job::Select("@pc".into()))
        }
        u.label("Встроенный плеер выбирает качество автоматически.");
        u.add_space(12.);
        self.sound(u);
        u.colored_label(
            self.pref.theme.sub(),
            "Экспериментальный режим. Потребуется отдельный вход. Доступен не всем аккаунтам.",
        );
        if u.button("Подключить librespot").clicked() {
            self.pref.save();
            self.send(Job::Audio(self.pref.q, self.pref.norm));
            self.send(Job::Devices)
        }
        u.separator();
        u.horizontal(|u| {
            u.heading("Spotify Connect");
            if u.button("Обновить").clicked() {
                self.send(Job::Devices)
            }
        });
        if u.selectable_label(self.target.is_empty(), "Следовать за активным устройством")
            .clicked()
        {
            self.send(Job::Select(String::new()))
        }
        for d in &self.devices {
            let id = text(&d["id"]);
            if id.is_empty() {
                continue;
            }
            if u.selectable_label(
                id == self.target,
                format!("{}   ·   {}", text(&d["name"]), text(&d["type"])),
            )
            .clicked()
            {
                self.send(Job::Select(id.into()))
            }
        }
        u.separator();
        u.label("Таймер сна");
        u.horizontal(|u| {
            for m in [15, 30, 45, 60] {
                if u.button(format!("{m} мин")).clicked() {
                    self.timer = Some(Instant::now() + Duration::from_secs(m * 60))
                }
            }
            if let Some(t) = self.timer {
                if u.button(format!(
                    "Отмена · {}",
                    clock(t.saturating_duration_since(Instant::now()).as_millis() as u64)
                ))
                .clicked()
                {
                    self.timer = None
                }
            }
        });
        u.separator();
        if u.button("Выйти и удалить токен с ПК").clicked() {
            self.send(Job::Logout)
        }
    }
    fn browser(&mut self, u: &mut Ui) {
        let t = self.pref.theme;
        if self.path == "@browse" {
            self.browse_cards(u);
            return;
        }
        if self.path.starts_with("search?") && self.rows.is_empty() {
            if self.note == "Загрузка…" {
                u.spinner();
            } else if self.note.is_empty() {
                u.label("Ничего не найдено. Проверь запрос или выбери другую категорию.");
            }
        }
        if self.path == HOME {
            self.home(u)
        } else {
            self.collection(u)
        }
        if self.path.starts_with("me/playlists") {
            u.horizontal(|u| {
                u.add(
                    e::TextEdit::singleline(&mut self.new_list)
                        .hint_text("Новый приватный плейлист"),
                );
                if u.button("Создать").clicked() && !self.new_list.trim().is_empty() {
                    self.send(Job::Action(
                        Method::POST,
                        "me/playlists".into(),
                        json!({"name":self.new_list.trim(),"public":false}),
                    ));
                    self.new_list.clear();
                    self.page("Плейлисты", "me/playlists?limit=40")
                }
            });
            if !self.add_uri.is_empty() {
                u.horizontal(|u| {
                    u.label("Выбери плейлист для трека");
                    if u.button("Отмена").clicked() {
                        self.add_uri.clear()
                    }
                });
            }
        }
        if !self.path.starts_with("search?") && self.rows.is_empty() && self.note.is_empty() {
            u.colored_label(self.pref.theme.sub(), "Здесь пока пусто");
        }
        let q = self.desktop.track_filter.to_lowercase();
        let indexes: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, v)| {
                q.is_empty()
                    || format!("{} {}", text(&v["name"]), by(v))
                        .to_lowercase()
                        .contains(&q)
            })
            .map(|(i, _)| i)
            .collect();
        let wide = u.available_width() > 550.;
        let w = u.available_width();
        let album_x = w * 0.55;
        u.horizontal(|u| {
            u.set_height(32.);
            u.add_space(16.);
            u.label(T::new("#").color(t.sub()));
            u.add_space(12.);
            u.label(T::new("Название").size(14.).color(t.sub()));
            if wide {
                u.add_space((album_x - u.min_rect().width() - 16.).max(0.));
                u.label(T::new("Альбом").size(14.).color(t.sub()));
            }
            u.with_layout(e::Layout::right_to_left(e::Align::Center), |u| {
                if let Some(p) = self.next.clone() {
                    if u.small_button("Далее →").clicked() {
                        self.page(&self.title.clone(), &p)
                    }
                } else {
                    u.add_space(38.);
                    u.label(T::new("\u{e823}").font(font("glyph", 16.)));
                }
            });
        });
        u.separator();
        u.add_space(8.);
        if self.rows.is_empty() {
            return;
        }
        let y = u.cursor().top();
        let first = (((u.clip_rect().top() - y) / 56.).floor() as usize).min(indexes.len());
        let end =
            (((u.clip_rect().bottom() - y) / 56.).ceil() as usize).clamp(first, indexes.len());
        u.add_space(first as f32 * 56.);
        u.skip_ahead_auto_ids(first);
        for (ordinal, &i) in indexes.iter().enumerate().take(end).skip(first) {
            let (rect, res) = u.allocate_exact_size(vec2(w, 56.), e::Sense::click());
            let hover = res.hovered() || u.rect_contains_pointer(rect);
            if hover {
                u.painter().rect_filled(rect, 5., t.chip());
            }
            if !u.is_rect_visible(rect) {
                continue;
            }
            let v = self.rows[i].clone();
            let uri = text(&v["uri"]);
            let id = text(&v["id"]);
            let name = text(&v["name"]);
            let kind = text(&v["type"]);
            let active = uri == text(&self.now["item"]["uri"]);
            let playable = matches!(kind, "track" | "episode");
            let p = u.painter();
            let a = rect.min;
            p.text(
                a + vec2(24., 28.),
                e::Align2::CENTER_CENTER,
                if hover {
                    "▶".into()
                } else {
                    format!("{}", ordinal + 1)
                },
                e::FontId::proportional(16.),
                if active { t.a() } else { t.sub() },
            );
            let left = a.x + 50.;
            let right = rect.right() - 108.;
            let column = if wide { a.x + album_x } else { right };
            let cell = |x: f32, y: f32, width: f32, h: f32| {
                e::UiBuilder::new()
                    .max_rect(e::Rect::from_min_size(e::pos2(x, a.y + y), vec2(width, h)))
            };
            paint_cell(u, cell(left, 8., 40., 40.), |u| self.art.show(u, &v, 40.));
            paint_cell(
                u,
                cell(left + 52., 6., (column - left - 64.).max(60.), 46.),
                |u| {
                    u.spacing_mut().item_spacing.y = 1.;
                    u.add(
                        e::Label::new(T::new(name).size(16.).color(if active {
                            t.a()
                        } else {
                            t.fg()
                        }))
                        .truncate(),
                    );
                    u.add(
                        e::Label::new(
                            T::new(format!(
                                "{}{}",
                                if v["explicit"] == true { "E  " } else { "" },
                                by(&v)
                            ))
                            .size(14.)
                            .color(t.sub()),
                        )
                        .truncate(),
                    );
                },
            );
            if wide {
                paint_cell(
                    u,
                    cell(column, 17., (right - column - 10.).max(60.), 22.),
                    |u| {
                        u.add(
                            e::Label::new(
                                T::new(text(&v["album"]["name"])).size(14.).color(t.sub()),
                            )
                            .truncate(),
                        );
                    },
                );
            }
            let hit = u.interact(
                e::Rect::from_min_max(e::pos2(left, rect.top()), e::pos2(right, rect.bottom())),
                u.id().with(("track", uri, i)),
                e::Sense::click(),
            );
            if hit
                .clone()
                .on_hover_text("Двойной щелчок для запуска")
                .double_clicked()
                || (!playable && hit.clicked())
                || (res.clicked()
                    && !res.double_clicked()
                    && res.interact_pointer_pos().is_some_and(|p| p.x < left))
            {
                if playable {
                    let uris: Vec<_> = indexes[ordinal..]
                        .iter()
                        .map(|&idx| text(&self.rows[idx]["uri"]))
                        .filter(|u| {
                            u.starts_with("spotify:track:") || u.starts_with("spotify:episode:")
                        })
                        .take(100)
                        .collect();
                    self.play("play", json!({"uris":uris}));
                } else {
                    let path = match kind {
                        "artist" => format!("artists/{id}/albums?limit=30"),
                        "album" => format!("albums/{id}/tracks?limit=40"),
                        "show" => format!("shows/{id}/episodes?limit=40"),
                        _ => format!("playlists/{id}/items?limit=40"),
                    };
                    self.page(name, &path);
                    return;
                }
            }
            paint_cell(
                u,
                cell(right, 10., 118., 36.).layout(e::Layout::left_to_right(e::Align::Center)),
                |u| {
                    u.spacing_mut().item_spacing.x = 6.;
                    u.spacing_mut().button_padding = vec2(3., 4.);
                    if playable {
                        if self.path.starts_with("search?") && kind == "track" {
                            if self.desktop.liked.contains(uri) {
                                u.label(T::new("✓").color(t.a()).size(20.))
                                    .on_hover_text("Уже в любимых");
                            } else if button(
                                u,
                                '\u{e710}',
                                "Добавить в любимые треки",
                                25.,
                                t.a(),
                                C::TRANSPARENT,
                            ) {
                                self.send(Job::Action(
                                    Method::PUT,
                                    format!("me/library?uris={}", enc(uri)),
                                    V::Null,
                                ));
                            }
                        } else if hover {
                            if button(
                                u,
                                '\u{e710}',
                                "Добавить в очередь",
                                25.,
                                t.a(),
                                C::TRANSPARENT,
                            ) {
                                self.play(&format!("queue?uri={}", enc(uri)), V::Null)
                            }
                        } else {
                            u.add_space(31.)
                        }
                        u.label(
                            T::new(clock(v["duration_ms"].as_u64().unwrap_or(0)))
                                .size(14.)
                                .color(t.sub()),
                        );
                    }
                    if kind == "playlist" && !self.add_uri.is_empty() {
                        if u.button("Добавить").clicked() {
                            self.send(Job::Action(
                                Method::POST,
                                format!("playlists/{id}/items"),
                                json!({"uris":[self.add_uri]}),
                            ));
                            self.add_uri.clear()
                        }
                    } else {
                        u.visuals_mut().widgets.inactive.weak_bg_fill = C::TRANSPARENT;
                        u.visuals_mut().widgets.inactive.bg_fill = C::TRANSPARENT;
                        u.menu_button(
                            T::new("•••").color(if hover { t.fg() } else { C::TRANSPARENT }),
                            |u| {
                                if u.button("Сохранить в медиатеку").clicked() {
                                    self.send(Job::Action(
                                        Method::PUT,
                                        format!("me/library?uris={}", enc(uri)),
                                        V::Null,
                                    ));
                                    u.close_menu()
                                }
                                if u.button("Убрать из медиатеки").clicked() {
                                    self.send(Job::Action(
                                        Method::DELETE,
                                        format!("me/library?uris={}", enc(uri)),
                                        V::Null,
                                    ));
                                    u.close_menu()
                                }
                                if playable && u.button("В очередь").clicked() {
                                    self.play(&format!("queue?uri={}", enc(uri)), V::Null);
                                    u.close_menu()
                                }
                                if playable && u.button("В плейлист…").clicked() {
                                    self.add_uri = uri.into();
                                    self.page("Плейлисты", "me/playlists?limit=40");
                                    u.close_menu()
                                }
                                if u.button("Скопировать ссылку").clicked() {
                                    u.ctx()
                                        .copy_text(format!("https://open.spotify.com/{kind}/{id}"));
                                    u.close_menu()
                                }
                            },
                        );
                    }
                },
            );
            if self.rows.is_empty() {
                return;
            }
        }
        u.add_space((indexes.len() - end) as f32 * 56.);
    }
}
fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: e::ViewportBuilder::default()
            .with_icon(icon())
            .with_decorations(false)
            .with_position([10., 10.])
            .with_inner_size([1598., 898.])
            .with_min_inner_size([920., 630.]),
        ..Default::default()
    };
    eframe::run_native(NAME, opts, Box::new(|cc| Ok(Box::new(Deck::new(cc)))))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages() {
        assert_eq!(
            next_path(&json!("https://api.spotify.com/v1/me/tracks?offset=20")).unwrap(),
            "me/tracks?offset=20"
        );
        assert!(next_path(&json!("https://bad.example/v1/me")).is_none())
    }
    #[test]
    fn collections() {
        let t = json!({"name":"A","uri":"spotify:track:x"});
        for v in [
            json!({"items":[{"track":t}]}),
            json!({"tracks":{"items":[t]}}),
            json!({"items":[{"item":t},null]}),
            json!({"queue":[t]}),
        ] {
            assert_eq!(items(&v), vec![t.clone()])
        }
    }
    #[test]
    fn timestamps() {
        assert_eq!(clock(185123), "3:05")
    }
}
#[cfg(test)]
#[test]
#[ignore]
fn native_check() {
    use librespot::{
        core::{Session, SpotifyUri, authentication::Credentials},
        playback::{
            audio_backend,
            config::{Bitrate, PlayerConfig},
            mixer,
            player::{Player, PlayerEvent},
        },
    };
    let pref: Pref = serde_json::from_slice(&fs::read(Pref::path()).unwrap()).unwrap();
    let mut auth = auth::Auth::new();
    auth.id = pref.id;
    let token = auth.access(false).unwrap();
    let saved: V = auth
        .client
        .get("https://api.spotify.com/v1/me/tracks?limit=5")
        .bearer_auth(token)
        .send()
        .unwrap()
        .json()
        .unwrap();
    let token = auth::Auth::player().access(false).unwrap();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let s = Session::new(Default::default(), None);
        s.connect(Credentials::with_access_token(token), false)
            .await
            .unwrap();
        let mut ok = 0;
        for bitrate in [Bitrate::Bitrate320, Bitrate::Bitrate160, Bitrate::Bitrate96] {
            println!("checking {bitrate:?}");
            let mx = mixer::find(None).unwrap()(Default::default()).unwrap();
            mx.set_volume(0);
            let p = Player::new(
                PlayerConfig {
                    bitrate,
                    ..Default::default()
                },
                s.clone(),
                mx.get_soft_volume(),
                || audio_backend::find(None).unwrap()(None, Default::default()),
            );
            let mut ch = p.get_player_event_channel();
            let uri = SpotifyUri::from_uri(text(
                &saved["items"][match bitrate {
                    Bitrate::Bitrate320 => 1,
                    Bitrate::Bitrate160 => 3,
                    _ => 4,
                }]["track"]["uri"],
            ))
            .unwrap();
            p.load(uri, true, 0);
            let _ = tokio::time::timeout(Duration::from_secs(20), async {
                while let Some(e) = ch.recv().await {
                    match e {
                        PlayerEvent::Playing { .. } => {
                            println!("PLAYING");
                            ok += 1;
                            break;
                        }
                        PlayerEvent::Unavailable { .. } => {
                            println!("UNAVAILABLE");
                            break;
                        }
                        _ => {}
                    }
                }
            })
            .await;
            p.stop();
        }
        s.shutdown();
        assert_eq!(ok, 3);
    });
}
#[test]
#[ignore]
fn embedded_check() {
    let pref: Pref = serde_json::from_slice(&fs::read(Pref::path()).unwrap()).unwrap();
    let mut auth = auth::Auth::new();
    auth.id = pref.id;
    let token = auth.access(false).unwrap();
    let get = |path: &str| -> V {
        auth.client
            .get(format!("https://api.spotify.com/v1/{path}"))
            .bearer_auth(&token)
            .send()
            .unwrap()
            .json()
            .unwrap_or(V::Null)
    };
    let saved = get("me/tracks?limit=3");
    let web = web::Web::launch(token.clone(), true).unwrap();
    let id = web.device().unwrap();
    println!("ready");
    assert_ne!(get("me/player")["is_playing"], true, "busy");
    let uri = &saved["items"][1]["track"]["uri"];
    assert!(uri.is_string());
    let r = auth
        .client
        .put(format!(
            "https://api.spotify.com/v1/me/player/play?device_id={id}"
        ))
        .json(&json!({"uris":[uri]}))
        .bearer_auth(&token)
        .send()
        .unwrap();
    println!("play {}", r.status());
    for _ in 0..10 {
        std::thread::sleep(Duration::from_secs(3));
        web.device().unwrap();
        let v = get("me/player");
        if v["device"]["id"] == id
            && v["item"]["uri"] == *uri
            && v["is_playing"] == true
            && v["progress_ms"].as_u64().unwrap_or(0) > 3500
        {
            println!("own {}", v["progress_ms"]);
            auth.client
                .put(format!(
                    "https://api.spotify.com/v1/me/player/pause?device_id={id}"
                ))
                .bearer_auth(&token)
                .header("Content-Length", 0)
                .send()
                .unwrap();
            return;
        }
    }
    panic!("no playback");
}
#[test]
#[ignore]
fn catalog_check() {
    let pref: Pref = serde_json::from_slice(&fs::read(Pref::path()).unwrap()).unwrap();
    let mut auth = auth::Auth::new();
    auth.id = pref.id;
    let token = auth.access(false).unwrap();
    for path in [
        LIKES.into(),
        format!("search?q={}&type=track&limit=10", enc("Nirvana Heart")),
        format!("search?q={}&type=track&limit=10", enc("Кино группа крови")),
    ] {
        let r = auth
            .client
            .get(format!("https://api.spotify.com/v1/{path}"))
            .bearer_auth(&token)
            .send()
            .unwrap();
        println!("status {}", r.status());
        let v: V = r.json().unwrap();
        println!("items {} error {}", items(&v).len(), v["error"]["message"]);
        assert!(!items(&v).is_empty());
        if path.starts_with("search?") {
            let rows = items(&v);
            let uris = rows
                .iter()
                .map(|t| text(&t["uri"]))
                .collect::<Vec<_>>()
                .join(",");
            let flags: Vec<bool> = auth
                .client
                .get(format!(
                    "https://api.spotify.com/v1/me/library/contains?uris={}",
                    enc(&uris)
                ))
                .bearer_auth(&token)
                .send()
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .unwrap();
            println!("outside library {}", flags.iter().filter(|x| !**x).count());
            assert!(flags.contains(&false));
        }
    }
}

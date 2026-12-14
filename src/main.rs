#![windows_subsystem = "windows"]
mod art;
mod auth;
const HOME: &str = "me/player/recently-played?limit=40";
const LISTS: &str = "me/playlists?limit=40";
mod look;
mod meter;
mod shell;
use look::*;
mod engine;
use eframe::egui::{self as e, Color32 as C, RichText as T, Ui, ViewportCommand as VC, vec2};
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
const LIKES: &str = "me/tracks?limit=40";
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
            .join("PulseDeck")
            .join("settings.json")
    }
    fn save(&self) {
        let path = Self::path();
        let _ = fs::create_dir_all(path.parent().unwrap());
        let _ = fs::write(path, serde_json::to_vec(self).unwrap());
    }
}
struct Deck {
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
        let pref: Pref = fs::read(Pref::path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Pref {
                id: String::new(),
                q: 320,
                norm: true,
                theme: Theme::default(),
            });
        let busy = pref.id.len() == 32 && pref.id.bytes().all(|c| c.is_ascii_hexdigit());
        if busy {
            let _ = tx.send(Job::Login(pref.id.clone(), false, pref.q, pref.norm));
        }
        Self {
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
        if path != self.path {
            self.back.push((self.title.clone(), self.path.clone()));
        }
        self.settings = false;
        self.title = title.into();
        self.path = path.into();
        self.next = None;
        self.rows.clear();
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
                        self.back.clear();
                        self.send(Job::Page("Плейлисты".into(), LISTS.into()));
                        self.send(Job::Devices)
                    } else {
                        if was_ready {
                            self.pref.id.clear();
                        }
                        if was_ready {
                            self.pref.save();
                        }
                        self.now = V::Null;
                        self.devices.clear();
                        self.lists.clear();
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
                    if p == LISTS {
                        self.lists = items(&v);
                    }
                    if self.path == p {
                        self.title = t;
                        self.rows = items(&v);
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
                Msg::Note(s) => {
                    self.polling = false;
                    self.note = s
                }
                Msg::Target(s) => self.target = s,
            }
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
        u.label(T::new("Качество на этом ПК").strong());
        u.horizontal(|u| {
            for q in [96, 160, 320] {
                u.selectable_value(&mut self.pref.q, q, format!("{q} кбит/с"));
            }
        });
        u.checkbox(&mut self.pref.norm, "Выравнивать громкость");
    }
    fn login(&mut self, u: &mut Ui) {
        u.vertical_centered(|u| {
            u.image((self.logo.id(), vec2(60., 60.)));
            u.label(bold(NAME, 32.));
            u.colored_label(
                self.pref.theme.sub(),
                "Неофициальный клиент для Spotify Premium",
            );
        });
        u.add_space(16.);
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
        self.sound(u);
        u.add_space(12.);
        let valid = self.pref.id.trim().len() == 32
            && self.pref.id.trim().bytes().all(|c| c.is_ascii_hexdigit());
        if u.add_enabled(
            valid && !self.busy,
            e::Button::new(bold("Войти через Spotify", 16.).color(ink(self.pref.theme.a())))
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
        u.colored_label(self.pref.theme.sub(), "Авторизация откроется в браузере.");
        u.colored_label(self.pref.theme.a(), &self.note);
    }

    fn prefs(&mut self, u: &mut Ui) {
        u.heading("Звук и устройства");
        self.sound(u);
        u.colored_label(
            self.pref.theme.sub(),
            "Смена качества переподключит плеер и прервёт текущий трек на ПК.",
        );
        if u.button("Применить и переподключить").clicked() {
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
        if self.path == HOME {
            self.home(u)
        } else {
            u.horizontal(|u| {
                if let Some(p) = self.next.clone() {
                    if u.button("Дальше →").clicked() {
                        self.page(&self.title.clone(), &p)
                    }
                }
                u.add(e::Label::new(bold(&self.title, 26.)).truncate());
            });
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
        if self.rows.is_empty() && self.note.is_empty() {
            u.colored_label(self.pref.theme.sub(), "Здесь пока пусто");
        }
        e::ScrollArea::vertical()
            .id_salt(&self.path)
            .auto_shrink([false, false])
            .show_rows(u, 52., self.rows.len(), |u, range| {
                for i in range {
                    let v = self.rows[i].clone();
                    let uri = text(&v["uri"]);
                    let id = text(&v["id"]);
                    let name = text(&v["name"]);
                    let kind = text(&v["type"]);
                    let active = uri == text(&self.now["item"]["uri"]);
                    u.allocate_ui_with_layout(
                        vec2(u.available_width(), 52.),
                        e::Layout::left_to_right(e::Align::Center),
                        |u| {
                            self.art.show(u, &v, 42.);
                            let playable = matches!(kind, "track" | "episode");
                            if u.button(if playable { "▶" } else { "→" }).clicked() {
                                if playable {
                                    let uris: Vec<_> = self.rows[i..]
                                        .iter()
                                        .filter(|r| matches!(text(&r["type"]), "track" | "episode"))
                                        .map(|r| text(&r["uri"]))
                                        .collect();
                                    self.play("play", json!({"uris":uris}))
                                } else {
                                    let path = match kind {
                                        "artist" => format!("artists/{id}/albums?limit=30"),
                                        "album" => format!("albums/{id}/tracks?limit=40"),
                                        "show" => format!("shows/{id}/episodes?limit=40"),
                                        _ => format!("playlists/{id}/items?limit=40"),
                                    };
                                    self.page(name, &path)
                                }
                            }
                            let width = (u.available_width() - 166.).max(80.);
                            u.allocate_ui_with_layout(
                                vec2(width, 48.),
                                e::Layout::top_down(e::Align::Min),
                                |u| {
                                    u.set_width(width);
                                    u.spacing_mut().item_spacing.y = 3.;
                                    u.add(
                                        e::Label::new(T::new(name).strong().color(if active {
                                            self.pref.theme.a()
                                        } else {
                                            self.pref.theme.fg()
                                        }))
                                        .truncate(),
                                    );
                                    u.add(
                                        e::Label::new(
                                            T::new(by(&v)).size(14.).color(self.pref.theme.sub()),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                            if playable {
                                u.label(clock(v["duration_ms"].as_u64().unwrap_or(0)));
                                if u.button("+").on_hover_text("Добавить в очередь").clicked()
                                {
                                    self.play(&format!("queue?uri={}", enc(uri)), V::Null)
                                }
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
                                u.menu_button("•••", |u| {
                                    if u.button("Сохранить в медиатеку").clicked()
                                    {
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
                                    if playable && u.button("В плейлист…").clicked() {
                                        self.add_uri = uri.into();
                                        self.page("Плейлисты", "me/playlists?limit=40");
                                        u.close_menu()
                                    }
                                    if u.button("Скопировать ссылку").clicked() {
                                        u.ctx().copy_text(format!(
                                            "https://open.spotify.com/{kind}/{id}"
                                        ));
                                        u.close_menu()
                                    }
                                });
                            }
                        },
                    );
                    if self.rows.is_empty() {
                        break;
                    }
                }
            });
    }
}

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: e::ViewportBuilder::default()
            .with_icon(icon())
            .with_inner_size([1380., 810.])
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

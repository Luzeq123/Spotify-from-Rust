#![windows_subsystem = "windows"]
mod art;
mod auth;
const HOME: &str = "me/player/recently-played?limit=40";
const LISTS: &str = "me/playlists?limit=40";
mod meter;
fn vinyl(u: &mut Ui) {
    let (r, _) = u.allocate_exact_size(vec2(250., 250.), e::Sense::hover());
    let p = u.painter();
    let o = r.center();
    p.circle_filled(o, 123., C::from_rgb(8, 11, 16));
    for i in 0..29 {
        let rad = 44. + 2.65 * i as f32;
        p.circle_stroke(o, rad, e::Stroke::new(1_f32, C::from_rgb(32, 43, 51)));
        for a in [0.7, 3.84] {
            let points = (0..17)
                .map(|j| o + e::Vec2::angled(a + j as f32 * 0.034) * rad)
                .collect();
            p.add(e::Shape::line(
                points,
                e::Stroke::new(1.2_f32, C::from_rgb(55, 74, 83)),
            ));
        }
    }
    p.circle_filled(o, 42., MINT);
    p.circle_filled(o, 7., BG);
}
fn icon() -> e::IconData {
    let mut rgba = vec![];
    for y in 0..64i32 {
        for x in 0..64i32 {
            let d = (x - 32).pow(2) + (y - 32).pow(2);
            let line = [7, 15, 21, 12, 6]
                .iter()
                .enumerate()
                .any(|(i, h)| (x - 16 - i as i32 * 8).abs() <= 2 && (y - 32).abs() < *h);
            rgba.extend_from_slice(if line {
                &[15, 18, 24, 255]
            } else if d < 990 {
                &[89, 235, 184, 255]
            } else {
                &[0, 0, 0, 0]
            });
        }
    }
    e::IconData {
        rgba,
        width: 64,
        height: 64,
    }
}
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
const MINT: C = C::from_rgb(89, 235, 184);
const BG: C = C::from_rgb(15, 18, 24);
const CARD: C = C::from_rgb(25, 30, 39);
const SOFT: C = C::from_rgb(156, 169, 188);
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
            });
        let busy = !pref.id.is_empty();
        if busy {
            let _ = tx.send(Job::Login(pref.id.clone(), false, pref.q, pref.norm));
        }
        Self {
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
                        self.pref.save();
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
        u.heading(T::new("Настройка плеера").size(26.));
        u.add_space(16.);
        u.hyperlink_to(
            T::new("1. Создать приложение в Spotify Dashboard ↗")
                .color(MINT)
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
            e::Button::new(T::new("Войти через Spotify").strong().color(BG)).fill(MINT),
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
        u.colored_label(
            SOFT,
            "Неофициальный клиент. Вход в браузере через OAuth PKCE.",
        );
        u.colored_label(MINT, &self.note);
    }

    fn prefs(&mut self, u: &mut Ui) {
        u.heading("Звук и устройства");
        self.sound(u);
        u.colored_label(
            SOFT,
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
    fn transport(&mut self, u: &mut Ui) {
        let playing = self.now["is_playing"] == true;
        let levels = meter::take();
        if !self.mini && levels != [0., 0.] {
            u.ctx().request_repaint_after(Duration::from_millis(55));
            let rect = u.available_rect_before_wrap();
            for (i, level) in levels.iter().enumerate() {
                let a = rect.right_top() + vec2(-115., 8. + 8. * i as f32);
                u.painter().rect_filled(
                    e::Rect::from_min_size(a, vec2(110. * level.sqrt(), 4.)),
                    2.,
                    MINT,
                );
            }
        }
        let dur = self.now["item"]["duration_ms"].as_u64().unwrap_or(0);
        let different = !self.now.is_null()
            && !self.target.is_empty()
            && self.target != text(&self.now["device"]["id"]);
        let title = if different {
            "Выбран другой выход"
        } else {
            self.now["item"]["name"].as_str().unwrap_or("Выбери трек")
        };
        u.horizontal(|u| {
            if !self.mini && !different {
                self.art.show(u, &self.now["item"], 32.);
            }
            if u.button(if self.mini {
                "Развернуть"
            } else {
                "Мини"
            })
            .clicked()
            {
                self.mini = !self.mini;
                let c = u.ctx();
                c.send_viewport_cmd(VC::MinInnerSize(if self.mini {
                    vec2(520., 160.)
                } else {
                    vec2(820., 610.)
                }));
                c.send_viewport_cmd(VC::InnerSize(if self.mini {
                    vec2(570., 165.)
                } else {
                    vec2(1100., 730.)
                }));
                c.send_viewport_cmd(VC::WindowLevel(if self.mini {
                    e::WindowLevel::AlwaysOnTop
                } else {
                    e::WindowLevel::Normal
                }));
            }
            u.add(
                e::Label::new(
                    T::new(format!(
                        "{}    {}",
                        title,
                        if different {
                            String::new()
                        } else {
                            by(&self.now["item"])
                        }
                    ))
                    .strong()
                    .color(MINT),
                )
                .truncate(),
            );
        });
        u.horizontal(|u| {
            if u.button("Назад").clicked() {
                self.play("previous", V::Null)
            }
            if u.add(
                e::Button::new(
                    T::new(if playing && !different {
                        "Пауза"
                    } else {
                        "Играть"
                    })
                    .color(BG)
                    .strong(),
                )
                .fill(MINT),
            )
            .clicked()
            {
                self.play(
                    if playing && !different {
                        "pause"
                    } else {
                        "play"
                    },
                    V::Null,
                )
            }
            if u.button("Далее").clicked() {
                self.play("next", V::Null)
            }
            if !self.mini {
                let shuffle = self.now["shuffle_state"] == true;
                if u.selectable_label(shuffle, "Случайно").clicked() {
                    self.play(&format!("shuffle?state={}", !shuffle), V::Null)
                }
                let (label, next) = match text(&self.now["repeat_state"]) {
                    "context" => ("Повтор всех", "track"),
                    "track" => ("Повтор трека", "off"),
                    _ => ("Повтор выкл.", "context"),
                };
                if u.button(label).clicked() {
                    self.play(&format!("repeat?state={next}"), V::Null)
                }
            }
            u.label("Звук");
            let r = u.add(e::Slider::new(&mut self.vol, 0..=100).suffix("%"));
            if r.drag_stopped() || r.changed() && !r.dragged() {
                self.play(&format!("volume?volume_percent={}", self.vol), V::Null)
            }
        });
        u.horizontal(|u| {
            let mut pos = if different {
                0
            } else {
                (self.progress
                    + if playing {
                        self.seen.elapsed().as_millis() as u64
                    } else {
                        0
                    })
                .min(dur)
            };
            u.label(clock(pos));
            u.spacing_mut().slider_width = (u.available_width() - 70.).max(80.);
            let r = u.add_enabled(
                dur > 0 && !different,
                e::Slider::new(&mut pos, 0..=dur.max(1)).show_value(false),
            );
            if r.changed() {
                self.progress = pos;
                self.seen = Instant::now()
            }
            if r.drag_stopped() || r.changed() && !r.dragged() {
                self.play(&format!("seek?position_ms={pos}"), V::Null)
            }
            u.label(clock(dur));
        });
    }
    fn browser(&mut self, u: &mut Ui) {
        let kinds = [
            ("Треки", "track"),
            ("Артисты", "artist"),
            ("Альбомы", "album"),
            ("Плейлисты", "playlist"),
            ("Подкасты", "show"),
            ("Эпизоды", "episode"),
        ];
        u.horizontal(|u| {
            let input = u.add(
                e::TextEdit::singleline(&mut self.query)
                    .desired_width((u.available_width() - 250.).max(130.))
                    .hint_text("Найти в Spotify"),
            );
            e::ComboBox::from_id_salt("type")
                .selected_text(kinds[self.kind].0)
                .show_ui(u, |u| {
                    for (i, k) in kinds.iter().enumerate() {
                        u.selectable_value(&mut self.kind, i, k.0);
                    }
                });
            if (u.button("Найти").clicked()
                || input.lost_focus() && u.input(|i| i.key_pressed(e::Key::Enter)))
                && !self.query.trim().is_empty()
            {
                self.page(
                    "Результаты",
                    &format!(
                        "search?q={}&type={}&limit=10",
                        enc(self.query.trim()),
                        kinds[self.kind].1
                    ),
                )
            }
        });
        u.horizontal(|u| {
            if !self.back.is_empty() && u.button("<").clicked() {
                let (t, p) = self.back.pop().unwrap();
                self.page(&t, &p);
                self.back.pop();
            }
            if let Some(p) = self.next.clone() {
                if u.button("Дальше >").clicked() {
                    self.page(&self.title.clone(), &p)
                }
            }
            u.add(e::Label::new(T::new(&self.title).size(24.).strong()).truncate());
        });
        if self.path == HOME {
            let width = (u.available_width() - 22.) / 3.;
            let mut links = vec![
                ("Любимые треки".to_string(), LIKES.to_string()),
                ("Мой топ".into(), "me/top/tracks?limit=40".into()),
                ("Альбомы".into(), "me/albums?limit=40".into()),
            ];
            for v in self.lists.iter().take(3) {
                links.push((
                    text(&v["name"]).to_string(),
                    format!("playlists/{}/items?limit=40", text(&v["id"])),
                ))
            }
            for row in links.chunks(3) {
                u.horizontal(|u| {
                    for (i, (name, path)) in row.iter().enumerate() {
                        let color = [
                            C::from_rgb(39, 77, 73),
                            C::from_rgb(57, 53, 87),
                            C::from_rgb(66, 49, 62),
                        ][i];
                        if u.add_sized(
                            [width, 42.],
                            e::Button::new(T::new(name).strong()).fill(color).truncate(),
                        )
                        .clicked()
                        {
                            self.page(name, path)
                        }
                    }
                });
            }
            u.add_space(5.);
            u.heading("Недавно слушали");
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
            u.colored_label(SOFT, "Здесь пока пусто");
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
                            let width = (u.available_width() - 210.).max(80.);
                            u.allocate_ui_with_layout(
                                vec2(width, 48.),
                                e::Layout::top_down(e::Align::Min),
                                |u| {
                                    u.spacing_mut().item_spacing.y = 3.;
                                    u.add(
                                        e::Label::new(T::new(name).strong().color(if active {
                                            MINT
                                        } else {
                                            C::WHITE
                                        }))
                                        .truncate(),
                                    );
                                    u.add(
                                        e::Label::new(T::new(by(&v)).size(14.).color(SOFT))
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

impl eframe::App for Deck {
    fn update(&mut self, c: &e::Context, _: &mut eframe::Frame) {
        self.events();
        c.request_repaint_after(Duration::from_millis(if self.busy { 200 } else { 500 }));
        let panel = || e::Frame::new().fill(CARD).inner_margin(15);
        if !self.ready {
            e::CentralPanel::default().show(c, |u| {
                let width = u.available_width();
                u.add_space(((u.available_height() - 510.) / 2.).max(0.));
                u.horizontal_top(|u| {
                    u.add_space(((width - 845.) / 2.).max(0.));
                    u.allocate_ui_with_layout(
                        vec2(290., 490.),
                        e::Layout::top_down(e::Align::Center),
                        |u| {
                            u.add_space(48.);
                            vinyl(u);
                            u.add_space(14.);
                            u.heading(T::new("PulseDeck").size(39.).color(MINT));
                            u.label(
                                T::new("SPOTIFY PREMIUM   /   WINDOWS")
                                    .size(13.)
                                    .color(SOFT),
                            );
                        },
                    );
                    u.add_space(18.);
                    e::Frame::new()
                        .fill(CARD)
                        .corner_radius(18.)
                        .inner_margin(24)
                        .show(u, |u| {
                            u.set_width((width - 395.).clamp(390., 455.));
                            u.vertical(|u| self.login(u));
                        });
                });
            });
            return;
        }
        if self.mini {
            e::CentralPanel::default()
                .frame(panel())
                .show(c, |u| self.transport(u));
            return;
        }
        e::TopBottomPanel::bottom("transport")
            .frame(panel())
            .show(c, |u| self.transport(u));
        e::SidePanel::left("side")
            .resizable(false)
            .exact_width(199.)
            .frame(panel())
            .show(c, |u| {
                u.heading(T::new("PulseDeck").color(MINT).size(27.));
                u.colored_label(SOFT, "SPOTIFY   /   PREMIUM");
                u.add_space(13.);
                for (t, p) in [
                    ("Главная", HOME),
                    ("Любимые треки", LIKES),
                    ("Плейлисты", "me/playlists?limit=40"),
                    ("Альбомы", "me/albums?limit=40"),
                    ("Подкасты", "me/shows?limit=40"),
                    ("Мой топ", "me/top/tracks?limit=40"),
                    ("Очередь", "me/player/queue"),
                ] {
                    if u.add_sized(
                        [169., 32.],
                        e::Button::new(t).selected(!self.settings && self.path == p),
                    )
                    .clicked()
                    {
                        self.page(t, p)
                    }
                }
                u.separator();
                if u.button("Звук и устройства").clicked() {
                    self.settings = true;
                    self.send(Job::Devices)
                }
                u.colored_label(MINT, &self.audio);
                u.add(
                    e::Label::new(T::new(text(&self.now["device"]["name"])).color(SOFT)).truncate(),
                );
                if u.available_height() > 52. && !self.lists.is_empty() {
                    u.separator();
                    u.label(T::new("МОИ ПЛЕЙЛИСТЫ").size(12.).color(SOFT));
                    e::ScrollArea::vertical().id_salt("mylists").show(u, |u| {
                        for i in 0..self.lists.len() {
                            let v = &self.lists[i];
                            let name = text(&v["name"]).to_owned();
                            let path = format!("playlists/{}/items?limit=40", text(&v["id"]));
                            if u.add(e::Button::new(&name).frame(false).truncate())
                                .clicked()
                            {
                                self.page(&name, &path)
                            }
                        }
                    });
                }
            });
        e::CentralPanel::default()
            .frame(e::Frame::new().fill(BG).inner_margin(20))
            .show(c, |u| {
                if !self.note.is_empty() {
                    u.horizontal_wrapped(|u| {
                        if u.small_button("×").clicked() {
                            self.note.clear()
                        }
                        u.colored_label(MINT, &self.note);
                    });
                }
                if self.settings {
                    e::ScrollArea::vertical().show(u, |u| self.prefs(u));
                } else {
                    self.browser(u)
                }
            });
    }
}
fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: e::ViewportBuilder::default()
            .with_icon(icon())
            .with_inner_size([1100., 730.])
            .with_min_inner_size([820., 610.]),
        ..Default::default()
    };
    eframe::run_native(
        "PulseDeck",
        opts,
        Box::new(|cc| Ok(Box::new(Deck::new(cc)))),
    )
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

use super::*;
use e::{Align, Align2, Frame, Layout, Sense};
const NONE: C = C::TRANSPARENT;
#[derive(Default)]
pub struct Desktop {
    pub forward: Vec<(String, String)>,
    pub queue: bool,
    pub history: bool,
    pub side: Vec<V>,
    pub total: u64,
    pub track_filter: String,
    pub find: bool,
    pub library_search: bool,
    pub search_due: Option<Instant>,
    pub artists: Vec<V>,
    pub artists_only: bool,
    pub profile: V,
    pub fullscreen: bool,
    pub reverse: bool,
    pub saved: Vec<V>,
    pub saved_total: u64,
    pub cursor: Option<String>,
    pub fetch_at: Option<Instant>,
    pub pending: bool,
    pub seen_ids: std::collections::HashSet<String>,
    pub started: bool,
    pub liked: std::collections::HashSet<String>,
}
impl Deck {
    pub fn side_page(&mut self, history: bool) {
        self.desktop.queue = true;
        self.desktop.history = history;
        self.detail = true;
        self.desktop.side.clear();
        self.send(Job::Page(
            "@side".into(),
            if history { HOME } else { "me/player/queue" }.into(),
        ))
    }
    fn history_move(&mut self, forward: bool) {
        if self.settings {
            self.settings = false;
            return;
        }
        let entry = if forward {
            self.desktop.forward.pop()
        } else {
            self.back.pop()
        };
        if let Some((title, path)) = entry {
            let mut future = std::mem::take(&mut self.desktop.forward);
            if !forward {
                future.push((self.title.clone(), self.path.clone()));
            }
            self.page(&title, &path);
            if !forward {
                self.back.pop();
            }
            self.desktop.forward = future;
        }
    }
    pub fn desktop_header(&mut self, u: &mut Ui) {
        let t = self.pref.theme;
        let fg = ink(t.b());
        let low = blend(fg, t.b(), 0.32);
        let chip = blend(t.b(), fg, 0.12);
        let r = u.max_rect();
        let cx = r.center().x;
        let drag = u.interact(r, u.id().with("drag"), Sense::click_and_drag());
        let max = u.input(|i| i.viewport().maximized.unwrap_or(false));
        if drag.drag_started() {
            u.ctx().send_viewport_cmd(VC::StartDrag)
        }
        if drag.double_clicked() {
            u.ctx().send_viewport_cmd(VC::Maximized(!max))
        }
        u.horizontal_centered(|u| {
            u.spacing_mut().item_spacing.x = 0.;
            u.menu_button(bold("•••", 15.).color(fg), |u| {
                if u.button("Настройки").clicked() {
                    self.settings = true;
                    u.close_menu()
                }
                if u.button("Закрыть").clicked() {
                    u.ctx().send_viewport_cmd(VC::Close)
                }
            });
            u.add_space(10.);
            for (next, icon, tip) in [(false, '\u{e76b}', "Назад"), (true, '\u{e76c}', "Вперёд")]
            {
                let dim = if next {
                    self.desktop.forward.is_empty()
                } else {
                    self.back.is_empty() && !self.settings
                };
                if button(
                    u,
                    icon,
                    tip,
                    32.,
                    if dim { blend(fg, t.b(), 0.74) } else { low },
                    NONE,
                ) {
                    self.history_move(next)
                }
            }
            if self.ready {
                let width = (r.width() - 600.).clamp(264., 474.);
                u.add_space((cx - width / 2. - 28. - u.cursor().left()).max(0.));
                let (home, hit) = u.allocate_exact_size(vec2(48., 48.), Sense::click());
                let p = u.painter();
                let center = home.center();
                p.circle_filled(center, 24., if hit.hovered() { t.chip() } else { chip });
                let color = if self.path == HOME || hit.hovered() {
                    fg
                } else {
                    low
                };
                let shape = vec![
                    center + vec2(-10., -4.),
                    center + vec2(0., -11.),
                    center + vec2(10., -4.),
                    center + vec2(10., 9.),
                    center + vec2(-10., 9.),
                ];
                if self.path == HOME {
                    p.add(e::Shape::convex_polygon(shape, color, e::Stroke::NONE));
                } else {
                    p.add(e::Shape::closed_line(shape, e::Stroke::new(1.8_f32, color)));
                }
                p.rect_filled(
                    e::Rect::from_center_size(center + vec2(0., 6.), vec2(6., 9.)),
                    2.,
                    chip,
                );
                if hit.on_hover_text("Главная").clicked() {
                    self.page("Главная", HOME)
                }
                u.add_space(8.);
                Frame::new()
                    .fill(chip)
                    .corner_radius(24.)
                    .inner_margin(e::Margin::symmetric(8, 6))
                    .show(u, |u| {
                        u.set_width(width - 16.);
                        u.set_height(36.);
                        let go = button(u, '\u{e721}', "Поиск", 36., low, NONE);
                        let q = u.add(
                            e::TextEdit::singleline(&mut self.query)
                                .id_salt("catalog")
                                .desired_width(width - 110.)
                                .frame(false)
                                .text_color(fg)
                                .hint_text(T::new("Поиск по всему Spotify").color(low)),
                        );
                        if go || u.input(|i| i.modifiers.ctrl && i.key_pressed(e::Key::K)) {
                            q.request_focus()
                        }
                        u.separator();
                        if button(u, '\u{e8f1}', "Обзор", 36., low, NONE) {
                            self.page("Обзор", "@browse")
                        }
                        if q.changed() {
                            self.kind = 0;
                            self.desktop.search_due =
                                Some(Instant::now() + Duration::from_millis(380));
                            if self.query.trim().is_empty() {
                                self.desktop.search_due = None;
                                if self.path.starts_with("search?") {
                                    self.page("Обзор", "@browse")
                                }
                            }
                        }
                        if let Some(due) = self.desktop.search_due {
                            u.ctx().request_repaint_after(
                                due.saturating_duration_since(Instant::now()),
                            );
                        }
                        if (go
                            || (q.has_focus() || q.lost_focus())
                                && u.input(|i| i.key_pressed(e::Key::Enter))
                            || self.desktop.search_due.is_some_and(|t| Instant::now() >= t))
                            && !self.query.trim().is_empty()
                        {
                            self.search()
                        }
                    });
            } else {
                u.label(bold(NAME, 17.).color(fg));
            }
            u.with_layout(Layout::right_to_left(Align::Center), |u| {
                for (code, cmd) in [
                    ('\u{e8bb}', VC::Close),
                    (
                        if max { '\u{e923}' } else { '\u{e922}' },
                        VC::Maximized(!max),
                    ),
                    ('\u{e921}', VC::Minimized(true)),
                ] {
                    let (rect, res) = u.allocate_exact_size(vec2(45., 46.), Sense::click());
                    if res.hovered() {
                        u.painter().rect_filled(
                            rect,
                            1.,
                            if code == '\u{e8bb}' {
                                C::from_rgb(194, 28, 39)
                            } else {
                                chip
                            },
                        );
                    }
                    u.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        code,
                        font("glyph", 11.),
                        fg,
                    );
                    if res.clicked() {
                        u.ctx().send_viewport_cmd(cmd)
                    }
                }
                u.add_space(16.);
                if self.ready {
                    let avatar = self.desktop.profile["images"][0]["url"].is_string();
                    let res = u.menu_button(
                        bold(
                            text(&self.desktop.profile["display_name"])
                                .chars()
                                .next()
                                .unwrap_or('♪')
                                .to_string(),
                            18.,
                        )
                        .color(fg),
                        |u| {
                            u.label(bold(text(&self.desktop.profile["display_name"]), 16.));
                            if u.button("Настройки").clicked() {
                                self.settings = true;
                                self.send(Job::Devices);
                                u.close_menu()
                            }
                            if u.button("Цветовая тема").clicked() {
                                self.settings = true;
                                u.close_menu()
                            }
                            if u.button("Выйти").clicked() {
                                self.send(Job::Logout);
                                u.close_menu()
                            }
                        },
                    );
                    if avatar {
                        let mut profile = self.desktop.profile.clone();
                        profile["type"] = json!("artist");
                        let r =
                            e::Rect::from_center_size(res.response.rect.center(), vec2(32., 32.));
                        let mut ui = u.new_child(
                            e::UiBuilder::new()
                                .max_rect(r)
                                .layout(e::Layout::top_down(e::Align::Min)),
                        );
                        self.art.show(&mut ui, &profile, 32.);
                    }
                    res.response.on_hover_text("Профиль");
                    u.add_space(8.);
                    if button(u, '\u{e81c}', "История прослушивания", 38., low, NONE)
                    {
                        self.side_page(true)
                    }
                } else if button(u, '\u{e713}', "Настройки", 38., fg, chip) {
                    self.settings = !self.settings
                }
                if button(u, '\u{e790}', "Цветовая тема", 38., low, NONE) {
                    self.settings = true
                }
            });
        });
    }
    fn search(&mut self) {
        self.desktop.search_due = None;
        if self.query.trim().is_empty() {
            return;
        }
        let k = ["track", "artist", "album", "playlist", "show", "episode"][self.kind];
        self.page(
            "Результаты",
            &format!("search?q={}&type={k}&limit=10", enc(self.query.trim())),
        )
    }
    pub fn browse_cards(&mut self, u: &mut Ui) {
        u.add_space(46.);
        u.label(bold("Все остальное", 24.));
        u.add_space(10.);
        let w = (u.available_width() - 24.) / 2.;
        let links = [
            ("Музыка", "me/top/tracks?limit=40", [220, 20, 140]),
            ("Подкасты", "me/shows?limit=40", [0, 100, 80]),
            ("Альбомы", "me/albums?limit=40", [35, 58, 161]),
            ("Плейлисты", LISTS, [132, 0, 231]),
            ("Для тебя", HOME, [30, 50, 100]),
            ("Любимые треки", LIKES, [80, 55, 167]),
        ];
        for row in links.chunks(2) {
            u.horizontal(|u| {
                u.spacing_mut().item_spacing.x = 24.;
                for (name, path, color) in row {
                    let (r, res) = u.allocate_exact_size(vec2(w, w * 0.562), Sense::click());
                    u.painter().rect_filled(r, 8., rgb(*color));
                    u.painter().text(
                        r.min + vec2(16., 16.),
                        Align2::LEFT_TOP,
                        *name,
                        font("title", 23.),
                        C::WHITE,
                    );
                    if res.on_hover_cursor(e::CursorIcon::PointingHand).clicked() {
                        self.page(name, path)
                    }
                }
            });
            u.add_space(16.);
        }
    }
    pub fn collection(&mut self, u: &mut Ui) {
        let t = self.pref.theme;
        if self.path.starts_with("search?") {
            u.label(bold("Каталог Spotify", 24.));
            u.add_space(10.);
            u.horizontal_wrapped(|u| {
                for (i, name) in [
                    "Треки",
                    "Исполнители",
                    "Альбомы",
                    "Плейлисты",
                    "Подкасты",
                    "Эпизоды",
                ]
                .iter()
                .enumerate()
                {
                    if u.selectable_label(i == self.kind, *name).clicked() {
                        self.kind = i;
                        self.search()
                    }
                }
            });
            return;
        }
        let liked = self.path.starts_with("me/tracks?");
        let album = self.path.starts_with("albums/");
        if !liked && !album && !self.path.starts_with("playlists/") {
            u.label(bold(&self.title, 28.));
            return;
        }
        let w = u.available_width();
        let size = if w > 585. { 160. } else { 112. };
        u.add_space(if w > 585. { 38. } else { 12. });
        u.horizontal(|u| {
            u.spacing_mut().item_spacing.x = 18.;
            if liked {
                heart(u, size)
            } else {
                let cover = self
                    .lists
                    .iter()
                    .find(|p| {
                        self.path
                            .starts_with(&format!("playlists/{}/", text(&p["id"])))
                    })
                    .or_else(|| self.rows.first().map(|v| &v["album"]))
                    .unwrap_or(&V::Null);
                self.art.show(u, cover, size);
            }
            u.vertical(|u| {
                u.set_width(w - size - 20.);
                u.add_space(if size > 120. { 51. } else { 10. });
                u.spacing_mut().item_spacing.y = 5.;
                u.label(
                    T::new(if album {
                        "Альбом"
                    } else {
                        "Плейлист"
                    })
                    .size(14.),
                );
                let fs = ((w - size - 22.) / (self.title.chars().count().max(1) as f32 * 0.58))
                    .clamp(23., if liked { 48. } else { 64. });
                u.add(e::Label::new(bold(&self.title, fs)).truncate());
                let owner = if liked {
                    text(&self.desktop.profile["display_name"])
                } else {
                    ""
                };
                let count = if liked && (self.desktop.pending || self.desktop.cursor.is_some()) {
                    format!("{} из {}", self.rows.len(), self.desktop.total)
                } else {
                    self.desktop.total.to_string()
                };
                u.label(T::new(format!("{owner}  •  {count} треков")).size(14.));
            });
        });
        u.add_space(36.);
        u.horizontal(|u| {
            if button(u, '\u{e768}', "Слушать", 56., ink(t.a()), t.a()) && !self.rows.is_empty()
            {
                let uris: Vec<_> = self
                    .rows
                    .iter()
                    .map(|v| text(&v["uri"]))
                    .filter(|u| {
                        u.starts_with("spotify:track:") || u.starts_with("spotify:episode:")
                    })
                    .take(100)
                    .collect();
                self.play("play", json!({"uris":uris}))
            }
            let sh = self.now["shuffle_state"] == true;
            if button(
                u,
                '\u{e8b1}',
                "Случайный порядок",
                40.,
                if sh { t.a() } else { t.sub() },
                NONE,
            ) {
                self.play(&format!("shuffle?state={}", !sh), V::Null)
            }
            u.with_layout(Layout::right_to_left(Align::Center), |u| {
                if u.add(
                    e::Button::new(
                        T::new(if self.desktop.reverse {
                            "В обратном порядке  ☰"
                        } else {
                            "По дате добавления  ☰"
                        })
                        .size(14.),
                    )
                    .frame(false),
                )
                .clicked()
                {
                    self.desktop.reverse = !self.desktop.reverse;
                    self.rows.reverse()
                }
                if button(u, '\u{e721}', "Фильтр этого списка", 32., t.sub(), NONE)
                {
                    self.desktop.find = !self.desktop.find;
                    self.desktop.track_filter.clear()
                }
            });
        });
        if liked && !self.rows.is_empty() {
            u.add_space(26.);
            e::ScrollArea::horizontal().id_salt("shelves").show(u, |u| {
                u.horizontal(|u| {
                    let mut names = vec![];
                    for v in &self.rows {
                        let name = by(v);
                        if !name.is_empty() && name.len() < 36 && !names.contains(&name) {
                            names.push(name)
                        }
                        if names.len() == 10 {
                            break;
                        }
                    }
                    for name in names {
                        let sel = self.desktop.track_filter == name;
                        if u.add(
                            e::Button::new(T::new(&name).size(14.).color(if sel {
                                t.p()
                            } else {
                                t.fg()
                            }))
                            .fill(if sel {
                                t.fg()
                            } else {
                                t.chip()
                            }),
                        )
                        .clicked()
                        {
                            self.desktop.track_filter = if sel { String::new() } else { name };
                        }
                    }
                });
            });
            u.add_space(10.);
        } else {
            u.add_space(20.);
        }
        if self.desktop.find {
            u.add(
                e::TextEdit::singleline(&mut self.desktop.track_filter)
                    .hint_text("Фильтр этого списка"),
            );
        }
    }
    pub fn queue_view(&mut self, u: &mut Ui) {
        let t = self.pref.theme;
        u.horizontal(|u| {
            for (h, label) in [(false, "Очередь"), (true, "Недавно прослушано")]
            {
                let resp = u.add(
                    e::Button::new(bold(label, 14.).color(if self.desktop.history == h {
                        t.fg()
                    } else {
                        t.sub()
                    }))
                    .frame(false),
                );
                if self.desktop.history == h {
                    u.painter().line_segment(
                        [resp.rect.left_bottom(), resp.rect.right_bottom()],
                        e::Stroke::new(2_f32, t.a()),
                    );
                }
                if resp.clicked() {
                    self.side_page(h)
                }
            }
            u.with_layout(Layout::right_to_left(Align::Center), |u| {
                if button(u, '\u{e8bb}', "Закрыть", 26., t.sub(), NONE) {
                    self.desktop.queue = false
                }
            });
        });
        u.add_space(18.);
        let list = &self.desktop.side;
        let mut selected = None;
        for v in std::iter::once(&self.now["item"]).chain(list.iter()) {
            if v.is_null() {
                continue;
            }
            let current = std::ptr::eq(v, &self.now["item"]);
            if current {
                u.label(bold("Сейчас играет", 16.));
            }
            let r = u
                .horizontal(|u| {
                    self.art.show(u, v, 48.);
                    u.vertical(|u| {
                        u.add(
                            e::Label::new(T::new(text(&v["name"])).size(16.).color(if current {
                                t.a()
                            } else {
                                t.fg()
                            }))
                            .truncate(),
                        );
                        u.add(e::Label::new(T::new(by(v)).size(14.).color(t.sub())).truncate());
                    });
                })
                .response
                .interact(Sense::click());
            if r.clicked() {
                selected = Some(v["uri"].clone())
            }
            if current {
                u.add_space(24.);
                u.label(bold(
                    if self.desktop.history {
                        "История"
                    } else {
                        "Далее"
                    },
                    16.,
                ));
            }
        }
        if let Some(uri) = selected {
            self.play("play", json!({"uris":[uri]}))
        }
    }
}

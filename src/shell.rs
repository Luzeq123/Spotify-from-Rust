use super::*;
use e::{Align, Frame, Layout, Vec2};
const NONE: C = C::TRANSPARENT;
impl Deck {
    fn library(&mut self, u: &mut Ui) {
        let t = self.pref.theme;
        u.spacing_mut().item_spacing = vec2(12., 16.);
        u.add_space(1.);
        u.horizontal(|u| {
            u.label(bold("Моя медиатека", 16.));
            u.with_layout(Layout::right_to_left(Align::Center), |u| {
                if button(u, '\u{e740}', "Развернуть медиатеку", 32., t.sub(), NONE)
                {
                    self.detail = !self.detail
                }
                if u.add(e::Button::new(bold("+  Создать", 14.)).min_size(vec2(110., 36.)))
                    .clicked()
                {
                    self.page("Плейлисты", LISTS)
                }
            });
        });
        u.spacing_mut().item_spacing.x = 8.;
        u.horizontal_wrapped(|u| {
            for (name, path) in [
                ("Плейлисты", LISTS),
                ("Исполнители", "@artists"),
                ("Альбомы", "me/albums?limit=40"),
            ] {
                if u.button(T::new(name).size(14.)).clicked() {
                    self.desktop.artists_only = path == "@artists" && !self.desktop.artists_only;
                    if path != "@artists" {
                        self.page(name, path)
                    }
                }
            }
        });
        u.horizontal(|u| {
            if button(u, '\u{e721}', "Искать в медиатеке", 28., t.sub(), NONE) {
                self.desktop.library_search = !self.desktop.library_search;
                self.filter.clear()
            }
            if self.desktop.library_search {
                u.add(
                    e::TextEdit::singleline(&mut self.filter)
                        .frame(false)
                        .desired_width(131.)
                        .hint_text("Поиск в медиатеке"),
                );
            }
            u.with_layout(Layout::right_to_left(Align::Center), |u| {
                if u.small_button(if self.sort {
                    "А — Я"
                } else {
                    "Недавние   ☰"
                })
                .clicked()
                {
                    self.sort = !self.sort
                }
            });
        });
        e::ScrollArea::vertical().id_salt("library").show(u, |u| {
            let mut entries: Vec<_> = self
                .lists
                .iter()
                .map(|v| {
                    (
                        text(&v["name"]).to_string(),
                        format!("playlists/{}/items?limit=40", text(&v["id"])),
                        v.clone(),
                    )
                })
                .collect();
            if !self.desktop.artists_only {
                entries.insert(0, ("Любимые треки".into(), LIKES.into(), V::Null));
            } else {
                entries.clear();
            }
            for (i, v) in self.desktop.artists.iter().enumerate() {
                entries.insert(
                    (i * 2 + 1).min(entries.len()),
                    (
                        text(&v["name"]).to_string(),
                        format!("artists/{}/albums?limit=30", text(&v["id"])),
                        v.clone(),
                    ),
                );
            }
            if self.sort {
                entries.sort_by_key(|v| v.0.to_lowercase());
            }
            u.spacing_mut().item_spacing.x = 12.;
            for (name, path, v) in entries {
                if !name.to_lowercase().contains(&self.filter.to_lowercase()) {
                    continue;
                }
                let r = u
                    .horizontal(|u| {
                        if v.is_null() {
                            heart(u, 48.)
                        } else {
                            self.art.show(u, &v, 48.)
                        }
                        u.vertical(|u| {
                            u.set_width((u.available_width() - 4.).max(90.));
                            u.spacing_mut().item_spacing.y = 4.;
                            u.add(
                                e::Label::new(
                                    T::new(&name).size(16.).color(if self.path == path {
                                        t.a()
                                    } else {
                                        t.fg()
                                    }),
                                )
                                .truncate(),
                            );
                            u.add(
                                e::Label::new(
                                    T::new(if v.is_null() {
                                        format!(
                                            "Плейлист • {}",
                                            text(&self.desktop.profile["display_name"])
                                        )
                                    } else if v["type"] == "artist" {
                                        "Исполнитель".into()
                                    } else {
                                        format!("Плейлист  ·  {}", by(&v))
                                    })
                                    .size(14.)
                                    .color(t.sub()),
                                )
                                .truncate(),
                            );
                        });
                    })
                    .response
                    .interact(e::Sense::click())
                    .on_hover_cursor(e::CursorIcon::PointingHand);
                if r.clicked() {
                    self.page(&name, &path)
                }
            }
        });
    }
    pub(super) fn home(&mut self, u: &mut Ui) {
        let t = self.pref.theme;
        if let Some(item) = self.rows.first().cloned() {
            let w = u.available_width();
            Frame::new()
                .fill(blend(t.p(), C::BLACK, 0.22))
                .corner_radius(8.)
                .show(u, |u| {
                    u.horizontal(|u| {
                        u.set_width(w);
                        let hero = (w * 0.437).clamp(160., 284.);
                        let (rect, _) = u.allocate_exact_size(vec2(hero, 160.), e::Sense::hover());
                        let mut cover = u.new_child(
                            e::UiBuilder::new()
                                .max_rect(e::Rect::from_center_size(
                                    rect.center(),
                                    vec2(hero, hero),
                                ))
                                .layout(Layout::top_down(Align::Min)),
                        );
                        cover.shrink_clip_rect(rect);
                        self.art.show(&mut cover, &item, hero);
                        u.add_space(6.);
                        u.vertical(|u| {
                            u.set_width((w - hero - 28.).max(105.));
                            u.add_space(14.);
                            u.add(
                                e::Label::new(T::new(by(&item)).size(14.).color(t.sub()))
                                    .truncate(),
                            );
                            u.add_space(14.);
                            u.add(e::Label::new(bold(text(&item["name"]), 22.)).truncate());
                            u.add_space(24.);
                            if u.add(
                                e::Button::new(bold("Слушать снова", 14.).color(t.p()))
                                    .fill(t.fg()),
                            )
                            .clicked()
                            {
                                self.play("play", json!({"uris":[item["uri"]]}))
                            }
                        });
                    });
                });
            u.add_space(36.);
        }
        u.horizontal(|u| {
            for (name, path) in [
                ("Все", HOME),
                ("Музыка", "me/top/tracks?limit=40"),
                ("Подкасты", "me/shows?limit=40"),
                ("Альбомы", "me/albums?limit=40"),
            ] {
                let sel = path == self.path;
                if u.add(
                    e::Button::new(
                        T::new(name)
                            .color(if sel { t.p() } else { t.fg() })
                            .size(14.),
                    )
                    .fill(if sel { t.fg() } else { t.chip() }),
                )
                .clicked()
                {
                    self.page(name, path)
                }
            }
        });
        u.add_space(8.);
        let width = (u.available_width() - 9.) / 2.;
        let mut links = vec![("Любимые треки".to_string(), LIKES.to_string(), V::Null)];
        links.extend(self.lists.iter().take(7).map(|v| {
            (
                text(&v["name"]).into(),
                format!("playlists/{}/items?limit=40", text(&v["id"])),
                v.clone(),
            )
        }));
        for (i, v) in self
            .desktop
            .artists
            .iter()
            .take(8 - links.len())
            .enumerate()
        {
            links.insert(
                (i * 2 + 1).min(links.len()),
                (
                    text(&v["name"]).to_string(),
                    format!("artists/{}/albums?limit=30", text(&v["id"])),
                    v.clone(),
                ),
            );
        }
        for pair in links.chunks(2) {
            u.add_space(8.);
            u.horizontal(|u| {
                for (name, path, v) in pair {
                    let r = Frame::new()
                        .fill(t.chip())
                        .corner_radius(5.)
                        .show(u, |u| {
                            u.allocate_ui_with_layout(
                                vec2(width, 48.),
                                Layout::left_to_right(Align::Center),
                                |u| {
                                    u.set_width(width);
                                    if v.is_null() {
                                        heart(u, 48.)
                                    } else {
                                        self.art.show(u, v, 48.)
                                    }
                                    u.add(e::Label::new(bold(name, 14.)).truncate());
                                },
                            );
                        })
                        .response
                        .interact(e::Sense::click())
                        .on_hover_cursor(e::CursorIcon::PointingHand);
                    if r.clicked() {
                        self.page(name, path)
                    }
                }
            });
        }
        u.add_space(48.);
        u.horizontal(|u| {
            u.label(bold("Недавно слушали", 23.));
        });
    }
    fn details(&mut self, u: &mut Ui) {
        let t = self.pref.theme;
        let v = &self.now["item"].clone();
        u.horizontal(|u| {
            if button(u, '\u{e89f}', "Скрыть панель", 28., t.sub(), NONE) {
                self.detail = false
            }
            u.with_layout(Layout::right_to_left(Align::Center), |u| {
                if button(u, '\u{e72d}', "Скопировать ссылку", 28., t.sub(), NONE)
                {
                    u.ctx()
                        .copy_text(format!("https://open.spotify.com/track/{}", text(&v["id"])))
                }
            });
        });
        u.add_space(11.);
        if v.is_null() && self.path == HOME && !self.rows.is_empty() {
            let last = &self.rows[0];
            u.label(bold("Недавно прослушано", 16.));
            u.add_space(12.);
            self.art.show(u, last, u.available_width().min(386.));
            u.add_space(12.);
            u.label(bold(text(&last["name"]), 24.));
            u.colored_label(t.sub(), by(last));
            u.add_space(16.);
            if u.add(
                e::Button::new(bold("Слушать снова", 14.).color(ink(t.a())))
                    .fill(t.a())
                    .corner_radius(22.)
                    .min_size(vec2(164., 42.)),
            )
            .clicked()
            {
                self.play("play", json!({"uris":[last["uri"]]}))
            }
            return;
        }
        if v.is_null() {
            u.colored_label(
                t.sub(),
                "Выбери трек или запусти музыку на другом устройстве Spotify.",
            );
            return;
        }
        self.art.show(u, v, u.available_width().min(386.));
        u.add_space(14.);
        u.label(bold(text(&v["name"]), 24.));
        u.colored_label(t.sub(), by(v));
        u.separator();
        u.label(text(&v["album"]["name"]));
        u.label(&self.audio);
        let levels = meter::take();
        if levels != [0., 0.] {
            u.ctx().request_repaint_after(Duration::from_millis(55));
            let (r, _) = u.allocate_exact_size(vec2(u.available_width(), 12.), e::Sense::hover());
            for (i, p) in levels.iter().enumerate() {
                let a = r.left_top() + vec2(0., 7. * i as f32);
                u.painter().rect_filled(
                    e::Rect::from_min_size(a, vec2(r.width() * p.sqrt(), 4.)),
                    2.,
                    t.a(),
                );
            }
        }
        if u.button("Открыть очередь").clicked() {
            self.side_page(false)
        }
    }
    fn bottom(&mut self, u: &mut Ui) {
        let t = self.pref.theme;
        let fg = ink(t.b());
        let low = blend(fg, t.b(), 0.32);
        let playing = self.now["is_playing"] == true
            && (self.target.is_empty() || self.target == text(&self.now["device"]["id"]));
        let v = &self.now["item"].clone();
        let dur = v["duration_ms"].as_u64().unwrap_or(0);
        let width = u.available_width();
        let side = (width * 0.25).clamp(210., 370.);
        let center = if self.mini {
            width
        } else {
            width - 2. * side - 20.
        };
        u.horizontal_centered(|u| {
            if !self.mini {
                u.allocate_ui_with_layout(
                    vec2(side, 60.),
                    Layout::left_to_right(Align::Center),
                    |u| {
                        if v.is_null() {
                            u.image((self.logo.id(), Vec2::splat(47.)));
                        } else {
                            self.art.show(u, v, 56.);
                        }
                        u.vertical(|u| {
                            u.set_width(side - 73.);
                            u.spacing_mut().item_spacing.y = 3.;
                            u.add(
                                e::Label::new(
                                    bold(v["name"].as_str().unwrap_or(NAME), 14.).color(fg),
                                )
                                .truncate(),
                            );
                            u.add(
                                e::Label::new(
                                    T::new(if v.is_null() {
                                        self.audio.clone()
                                    } else {
                                        by(v)
                                    })
                                    .size(13.)
                                    .color(low),
                                )
                                .truncate(),
                            );
                        });
                    },
                );
            }
            u.allocate_ui_with_layout(vec2(center, 68.), Layout::top_down(Align::Center), |u| {
                u.spacing_mut().item_spacing.y = 3.;
                u.horizontal(|u| {
                    u.add_space((center - 176.) / 2.);
                    let shuffle = self.now["shuffle_state"] == true;
                    if button(
                        u,
                        '\u{e8b1}',
                        "Перемешать",
                        30.,
                        if shuffle { t.a() } else { low },
                        NONE,
                    ) {
                        self.play(&format!("shuffle?state={}", !shuffle), V::Null)
                    }
                    if button(u, '\u{e892}', "Предыдущий", 30., fg, NONE) {
                        self.play("previous", V::Null)
                    }
                    if button(
                        u,
                        if playing { '\u{e769}' } else { '\u{e768}' },
                        "Пуск / пауза",
                        36.,
                        t.b(),
                        fg,
                    ) {
                        self.play(if playing { "pause" } else { "play" }, V::Null)
                    }
                    if button(u, '\u{e893}', "Следующий", 30., fg, NONE) {
                        self.play("next", V::Null)
                    }
                    let repeat = text(&self.now["repeat_state"]);
                    let next = match repeat {
                        "context" => "track",
                        "track" => "off",
                        _ => "context",
                    };
                    if button(
                        u,
                        if repeat == "track" {
                            '\u{e8ed}'
                        } else {
                            '\u{e8ee}'
                        },
                        "Повтор",
                        30.,
                        if next != "context" { t.a() } else { low },
                        NONE,
                    ) {
                        self.play(&format!("repeat?state={next}"), V::Null)
                    }
                });
                u.horizontal(|u| {
                    let mut pos = (self.progress
                        + if playing {
                            self.seen.elapsed().as_millis() as u64
                        } else {
                            0
                        })
                    .min(dur);
                    let before = pos;
                    let bar_width = (center - 96.).clamp(80., 520.);
                    u.add_space(((center - 96. - bar_width) / 2.).max(0.));
                    u.label(T::new(clock(pos)).size(12.).color(low));
                    if bar(u, &mut pos, dur, bar_width, fg, t.a()) && dur > 0 {
                        self.play(&format!("seek?position_ms={pos}"), V::Null)
                    }
                    if pos != before {
                        self.progress = pos;
                        self.seen = Instant::now();
                    }
                    u.label(T::new(clock(dur)).size(12.).color(low));
                });
            });
            if !self.mini {
                u.with_layout(Layout::right_to_left(Align::Center), |u| {
                    u.spacing_mut().item_spacing.x = 6.;
                    if !self.detail && button(u, '\u{e89f}', "Сейчас играет", 25., low, NONE)
                    {
                        self.detail = true
                    }
                    if button(u, '\u{e740}', "Полноэкранный режим", 26., low, NONE)
                    {
                        self.desktop.fullscreen = !self.desktop.fullscreen;
                        u.ctx()
                            .send_viewport_cmd(VC::Fullscreen(self.desktop.fullscreen))
                    }
                    if button(u, '\u{e8a7}', "Мини-плеер", 26., low, NONE) {
                        self.mini = true
                    }
                    if bar(
                        u,
                        &mut self.vol,
                        100,
                        (side - 142.).clamp(60., 110.),
                        fg,
                        t.a(),
                    ) {
                        self.play(&format!("volume?volume_percent={}", self.vol), V::Null)
                    }
                    if button(
                        u,
                        if self.vol == 0 {
                            '\u{e74f}'
                        } else {
                            '\u{e767}'
                        },
                        "Звук",
                        23.,
                        low,
                        NONE,
                    ) {
                        if self.vol > 0 {
                            self.saved_volume = self.vol;
                            self.vol = 0
                        } else {
                            self.vol = self.saved_volume
                        };
                        self.play(&format!("volume?volume_percent={}", self.vol), V::Null)
                    }
                    if button(u, '\u{e772}', "Устройства", 26., low, NONE) {
                        self.settings = true;
                        self.send(Job::Devices)
                    }
                    if button(u, '\u{e8fd}', "Очередь", 26., low, NONE) {
                        if self.desktop.queue {
                            self.desktop.queue = false
                        } else {
                            self.side_page(false)
                        }
                    }
                });
            }
        });
    }
}

impl eframe::App for Deck {
    fn update(&mut self, c: &e::Context, _: &mut eframe::Frame) {
        self.events();
        if c.input(|i| i.key_pressed(e::Key::Escape)) && self.desktop.fullscreen {
            self.desktop.fullscreen = false;
            c.send_viewport_cmd(VC::Fullscreen(false))
        }
        c.request_repaint_after(Duration::from_millis(if self.busy { 180 } else { 450 }));
        let t = self.pref.theme;
        c.style_mut(|s| s.visuals.widgets.noninteractive.bg_stroke = e::Stroke::NONE);
        let panel = || {
            Frame::new()
                .fill(t.p())
                .corner_radius(8.)
                .inner_margin(16)
                .outer_margin(4)
        };
        let base = || {
            Frame::new()
                .fill(t.b())
                .inner_margin(e::Margin::symmetric(16, 6))
        };
        if self.mini {
            e::CentralPanel::default().frame(base()).show(c, |u| {
                u.horizontal(|u| {
                    if u.button("Развернуть").clicked() {
                        self.mini = false;
                        c.send_viewport_cmd(VC::MinInnerSize(vec2(920., 630.)));
                        c.send_viewport_cmd(VC::InnerSize(vec2(1380., 810.)));
                        c.send_viewport_cmd(VC::WindowLevel(e::WindowLevel::Normal));
                    }
                    u.add(
                        e::Label::new(bold(text(&self.now["item"]["name"]), 16.).color(ink(t.b())))
                            .truncate(),
                    );
                });
                self.bottom(u);
            });
            return;
        }
        e::TopBottomPanel::top("head")
            .exact_height(60.)
            .frame(base())
            .show(c, |u| {
                t.apply(u);
                self.desktop_header(u)
            });
        if self.ready {
            e::TopBottomPanel::bottom("player")
                .exact_height(84.)
                .frame(base())
                .show(c, |u| self.bottom(u));
            if self.mini {
                c.send_viewport_cmd(VC::MinInnerSize(vec2(460., 135.)));
                c.send_viewport_cmd(VC::InnerSize(vec2(520., 140.)));
                c.send_viewport_cmd(VC::WindowLevel(e::WindowLevel::AlwaysOnTop));
            }
            e::SidePanel::left("library")
                .resizable(true)
                .width_range(268.0..=500.)
                .default_width((c.screen_rect().width() * 0.269).max(270.))
                .frame(panel())
                .show(c, |u| {
                    t.apply(u);
                    self.library(u)
                });
            if self.detail && c.available_rect().width() > 855. {
                e::SidePanel::right("details")
                    .resizable(false)
                    .exact_width((c.screen_rect().width() * 0.269).min(430.))
                    .frame(panel())
                    .show(c, |u| {
                        t.apply(u);
                        e::ScrollArea::vertical()
                            .id_salt(self.desktop.queue)
                            .show(u, |u| {
                                if self.desktop.queue {
                                    self.queue_view(u)
                                } else {
                                    self.details(u)
                                }
                            });
                    });
            }
        }
        e::CentralPanel::default()
            .frame(Frame::new().fill(t.b()))
            .show(c, |u| {
                let area = u.max_rect().shrink(4.);
                u.painter().rect_filled(area, 8., t.p());
                if !self.settings
                    && (self.path == HOME
                        || !self.ready
                        || self.path.starts_with("me/tracks?")
                        || self.path.starts_with("playlists/")
                        || self.path.starts_with("albums/"))
                {
                    let mut r = area.shrink(1.);
                    r.max.y = r.min.y + if self.path == HOME { 260. } else { 470. };
                    gradient(
                        u,
                        r,
                        if self.path.starts_with("me/tracks?") && t.fg() == C::WHITE {
                            C::from_rgb(79, 57, 156)
                        } else {
                            blend(
                                t.p(),
                                if self.ready { t.sub() } else { t.a() },
                                if self.ready { 0.10 } else { 0.17 },
                            )
                        },
                        t.p(),
                    );
                }
                let content = area.shrink2(vec2(
                    if self.settings {
                        32.
                    } else if self.path == HOME {
                        40.
                    } else {
                        18.
                    },
                    16.,
                ));
                u.scope_builder(e::UiBuilder::new().max_rect(content), |u| {
                    t.apply(u);
                    if !self.ready {
                        e::ScrollArea::vertical().show(u, |u| {
                            let w = u.available_width();
                            u.add_space(((content.height() - 560.) / 2.).max(4.));
                            u.horizontal_top(|u| {
                                u.add_space(((w - 560.) / 2.).max(0.));
                                Frame::new()
                                    .fill(t.p())
                                    .corner_radius(12.)
                                    .inner_margin(e::Margin::symmetric(48, 26))
                                    .show(u, |u| {
                                        u.vertical(|u| {
                                            u.set_width(450.);
                                            if self.settings {
                                                self.colors(u);
                                                u.add_space(12.);
                                                if u.button("Назад ко входу").clicked()
                                                {
                                                    self.settings = false
                                                }
                                            } else {
                                                self.login(u)
                                            }
                                        });
                                    });
                            });
                        });
                    } else {
                        if !self.note.is_empty()
                            && self.note != "Загрузка…"
                            && !self.note.starts_with("Spotify не подключил локальный")
                        {
                            u.horizontal_wrapped(|u| {
                                if u.small_button("×").clicked() {
                                    self.note.clear()
                                }
                                u.colored_label(t.fg(), &self.note);
                            });
                        }
                        if self.settings {
                            e::ScrollArea::vertical().show(u, |u| {
                                u.label(bold("Настройки", 32.));
                                u.add_space(26.);
                                self.colors(u);
                                u.add_space(24.);
                                self.prefs(u);
                                if self.note.starts_with("Spotify не подключил локальный")
                                {
                                    u.label(&self.note);
                                }
                            });
                        } else {
                            e::ScrollArea::vertical()
                                .id_salt(&self.path)
                                .auto_shrink([false, false])
                                .show(u, |u| {
                                    u.spacing_mut().item_spacing.y = 0.;
                                    self.browser(u)
                                });
                        }
                    }
                });
            });
    }
}

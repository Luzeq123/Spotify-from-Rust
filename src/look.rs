use super::*;
use e::{Align2, FontFamily, FontId, Rect, Sense, Stroke, Vec2};
pub const NAME: &str = "Spotify from Rust";
pub fn icon() -> e::IconData {
    let a = image::load_from_memory(include_bytes!("../assets/spotify.png"))
        .unwrap()
        .into_rgba8();
    e::IconData {
        width: a.width(),
        height: a.height(),
        rgba: a.into_raw(),
    }
}
fn local_fonts(f: &mut e::FontDefinitions) -> usize {
    use std::io::Read;
    let bold = FontFamily::Name("bold".into());
    let title = FontFamily::Name("title".into());
    f.families.insert(title.clone(), f.families[&bold].clone());
    let Some(root) = std::env::var_os("APPDATA") else {
        return 0;
    };
    let Ok(file) = fs::File::open(std::path::PathBuf::from(root).join("Spotify/Apps/xpui.spa"))
    else {
        return 0;
    };
    let Ok(mut zip) = zip::ZipArchive::new(file) else {
        return 0;
    };
    let mut count = 0;
    for (family, face, weight) in [
        (FontFamily::Proportional, "SpotifyMixUI", "Regular"),
        (bold, "SpotifyMixUI", "Bold"),
        (title, "SpotifyMixUITitle", "Extrabold"),
    ] {
        for subset in ["Cyrl-", ""] {
            let key = format!("fonts/{face}-{subset}{weight}.woff2");
            let Ok(entry) = zip.by_name(&key) else {
                continue;
            };
            let mut data = vec![];
            if entry.take(2_000_000).read_to_end(&mut data).is_err() {
                continue;
            }
            if let Ok(bytes) = woff2_patched::convert_woff2_to_ttf(&mut &data[..]) {
                f.font_data
                    .insert(key.clone(), e::FontData::from_owned(bytes).into());
                f.families.get_mut(&family).unwrap().insert(0, key);
                count += 1;
            }
        }
    }
    count
}
#[test]
fn local_typography() {
    let mut f = e::FontDefinitions::default();
    f.families.insert(FontFamily::Name("bold".into()), vec![]);
    let n = local_fonts(&mut f);
    println!("Loaded {n} local faces");
    assert!(n <= 6);
}
pub fn fonts(c: &e::Context) {
    let mut f = e::FontDefinitions::default();
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into()))
        .join("Fonts");
    for (name, file) in [
        ("ui", "segoeui.ttf"),
        ("bold", "segoeuib.ttf"),
        ("glyph", "segmdl2.ttf"),
    ] {
        let mut list = f.families[&FontFamily::Proportional].clone();
        if let Ok(bytes) = fs::read(dir.join(file)) {
            f.font_data
                .insert(name.into(), e::FontData::from_owned(bytes).into());
            list.insert(0, name.into());
        }
        f.families.insert(
            if name == "ui" {
                FontFamily::Proportional
            } else {
                FontFamily::Name(name.into())
            },
            list,
        );
    }
    local_fonts(&mut f);
    c.set_fonts(f);
}
pub fn bold(s: impl Into<String>, size: f32) -> T {
    T::new(s).font(font(if size >= 21. { "title" } else { "bold" }, size))
}
pub fn font(name: &str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(name.into()))
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
pub struct Theme {
    pub accent: [u8; 3],
    pub base: [u8; 3],
    pub panel: [u8; 3],
}
const THEMES: [(&str, Theme); 5] = [
    (
        "Spotify",
        Theme {
            accent: [30, 215, 96],
            base: [0, 0, 0],
            panel: [18, 18, 18],
        },
    ),
    (
        "Сирень",
        Theme {
            accent: [190, 154, 255],
            base: [13, 9, 20],
            panel: [33, 25, 48],
        },
    ),
    (
        "Океан",
        Theme {
            accent: [76, 200, 255],
            base: [1, 10, 20],
            panel: [14, 34, 51],
        },
    ),
    (
        "Закат",
        Theme {
            accent: [255, 135, 102],
            base: [19, 8, 7],
            panel: [46, 25, 23],
        },
    ),
    (
        "Светлая",
        Theme {
            accent: [0, 113, 60],
            base: [219, 223, 227],
            panel: [248, 249, 250],
        },
    ),
];
impl Default for Theme {
    fn default() -> Self {
        THEMES[0].1
    }
}
pub fn rgb(a: [u8; 3]) -> C {
    C::from_rgb(a[0], a[1], a[2])
}
pub fn ink(c: C) -> C {
    if (c.r() as u32 * 3 + c.g() as u32 * 6 + c.b() as u32) > 1450 {
        C::BLACK
    } else {
        C::WHITE
    }
}
pub fn blend(a: C, b: C, f: f32) -> C {
    a.lerp_to_gamma(b, f)
}
impl Theme {
    pub fn a(self) -> C {
        rgb(self.accent)
    }
    pub fn p(self) -> C {
        rgb(self.panel)
    }
    pub fn b(self) -> C {
        rgb(self.base)
    }
    pub fn fg(self) -> C {
        ink(self.p())
    }
    pub fn sub(self) -> C {
        blend(self.p(), self.fg(), 0.68)
    }
    pub fn chip(self) -> C {
        blend(self.p(), self.fg(), 0.10)
    }
    pub fn apply(self, u: &mut Ui) {
        let v = u.visuals_mut();
        v.override_text_color = Some(self.fg());
        v.extreme_bg_color = self.chip();
        v.hyperlink_color = self.a();
        v.selection.bg_fill = blend(self.p(), self.a(), 0.38);
        for (w, f) in [
            (&mut v.widgets.inactive, 0.10),
            (&mut v.widgets.hovered, 0.20),
            (&mut v.widgets.active, 0.26),
            (&mut v.widgets.open, 0.15),
        ] {
            w.weak_bg_fill = blend(self.p(), self.fg(), f);
            w.bg_fill = w.weak_bg_fill;
            w.corner_radius = 18.into();
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke.color = self.fg();
        }
    }
}
pub fn button(u: &mut Ui, code: char, tip: &str, size: f32, color: C, bg: C) -> bool {
    let (r, response) = u.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hover = response.hovered();
    if bg != C::TRANSPARENT {
        u.painter().circle_filled(
            r.center(),
            size * 0.49,
            if hover { blend(bg, ink(bg), 0.12) } else { bg },
        );
    }
    if code == '\u{e768}' || code == '\u{e769}' {
        let a = r.center();
        let h = size * 0.215;
        if code == '\u{e768}' {
            u.painter().add(e::Shape::convex_polygon(
                vec![
                    a + vec2(-h * 0.7, -h),
                    a + vec2(h, 0.),
                    a + vec2(-h * 0.7, h),
                ],
                color,
                Stroke::NONE,
            ));
        } else {
            for dx in [-0.5, 0.5] {
                u.painter().rect_filled(
                    Rect::from_center_size(a + vec2(dx * h, 0.), vec2(h * 0.56, h * 2.)),
                    1.,
                    color,
                );
            }
        }
    } else {
        u.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            code,
            font(
                "glyph",
                if size > 32. { 19. } else { 16. } + if hover { 1. } else { 0. },
            ),
            color,
        );
    }
    response
        .on_hover_text(tip)
        .on_hover_cursor(e::CursorIcon::PointingHand)
        .clicked()
}
pub fn bar(u: &mut Ui, value: &mut u64, max: u64, width: f32, fg: C, accent: C) -> bool {
    let (r, response) = u.allocate_exact_size(vec2(width, 18.), Sense::click_and_drag());
    if (response.clicked() || response.dragged())
        && let Some(p) = response.interact_pointer_pos()
    {
        *value = (((p.x - r.left()) / width).clamp(0., 1.) * max as f32).round() as u64;
    }
    let hover = response.hovered() || response.dragged();
    let p = u.painter();
    let a = r.left_center();
    let b = a + vec2(width * (*value).min(max) as f32 / max.max(1) as f32, 0.);
    p.line_segment(
        [a, r.right_center()],
        Stroke::new(4_f32, fg.gamma_multiply(0.3)),
    );
    p.line_segment([a, b], Stroke::new(4_f32, if hover { accent } else { fg }));
    if hover {
        p.circle_filled(b, 6., fg);
    }
    response.clicked() || response.drag_stopped()
}
pub fn gradient(u: &Ui, rect: Rect, top: C, bottom: C) {
    let mut mesh = e::Mesh::default();
    for (p, c) in [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.left_bottom(), bottom),
        (rect.right_bottom(), bottom),
    ] {
        mesh.colored_vertex(p, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    u.painter().add(mesh);
}
pub fn heart(u: &mut Ui, size: f32) {
    let (r, _) = u.allocate_exact_size(Vec2::splat(size), Sense::hover());
    gradient(u, r, C::from_rgb(74, 21, 213), C::from_rgb(161, 187, 224));
    u.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        "\u{eb52}",
        font("glyph", size * 0.41),
        C::WHITE,
    );
}
impl Deck {
    pub fn colors(&mut self, u: &mut Ui) {
        let mut t = self.pref.theme;
        u.label(bold("Цветовая тема", 22.));
        u.add_space(5.);
        u.horizontal_wrapped(|u| {
            for (name, p) in THEMES {
                let active = p == t;
                if u.add(
                    e::Button::new(bold(name, 14.).color(if active { ink(p.a()) } else { p.a() }))
                        .fill(if active { p.a() } else { p.p() })
                        .corner_radius(18.),
                )
                .clicked()
                {
                    t = p
                }
            }
        });
        u.add_space(7.);
        for (label, v) in [
            ("Акцент", &mut t.accent),
            ("Фон окна", &mut t.base),
            ("Панели", &mut t.panel),
        ] {
            u.horizontal(|u| {
                u.color_edit_button_srgb(v);
                u.label(label);
                u.colored_label(
                    self.pref.theme.sub(),
                    format!("#{:02X}{:02X}{:02X}", v[0], v[1], v[2]),
                );
            });
        }
        if u.button("Вернуть цвета Spotify").clicked() {
            t = Theme::default()
        }
        if t != self.pref.theme {
            self.pref.theme = t;
            self.pref.save();
            u.ctx().request_repaint();
        }
    }
}
#[test]
fn theme_roundtrip() {
    let old: Pref = serde_json::from_str(r#"{"id":"","q":320,"norm":true}"#).unwrap();
    assert_eq!(old.theme, Theme::default());
    for (_, t) in THEMES {
        assert_eq!(
            serde_json::from_slice::<Theme>(&serde_json::to_vec(&t).unwrap()).unwrap(),
            t
        );
        assert_ne!(t.fg(), t.p());
    }
}

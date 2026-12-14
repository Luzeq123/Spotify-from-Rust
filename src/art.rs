use eframe::egui as e;
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    sync::mpsc::{self, Receiver, SyncSender},
    time::Duration,
};

fn allowed(link: &str) -> bool {
    url::Url::parse(link).is_ok_and(|u| {
        u.scheme() == "https"
            && u.port().is_none()
            && u.host_str()
                .is_some_and(|h| h.ends_with(".scdn.co") || h.ends_with(".spotifycdn.com"))
    })
}
fn fetch(client: &reqwest::blocking::Client, link: &str) -> Option<e::ColorImage> {
    if !allowed(link) {
        return None;
    }
    let mut bytes = Vec::new();
    client
        .get(link)
        .send()
        .ok()?
        .error_for_status()
        .ok()?
        .take(2_000_000)
        .read_to_end(&mut bytes)
        .ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    reader.limits(limits);
    let pic = reader.decode().ok()?.thumbnail(384, 384).to_rgba8();
    Some(e::ColorImage::from_rgba_unmultiplied(
        [pic.width() as usize, pic.height() as usize],
        pic.as_raw(),
    ))
}
pub struct Art {
    tx: SyncSender<String>,
    rx: Receiver<(String, Option<e::ColorImage>)>,
    pending: HashSet<String>,
    cache: VecDeque<(String, Option<e::TextureHandle>)>,
}
impl Art {
    pub fn new() -> Self {
        let (tx, jobs) = mpsc::sync_channel::<String>(20);
        let (done, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok(client) = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(5))
                .redirect(reqwest::redirect::Policy::none())
                .build()
            else {
                return;
            };
            for url in jobs {
                let pic = fetch(&client, &url);
                if done.send((url, pic)).is_err() {
                    break;
                }
            }
        });
        Self {
            tx,
            rx,
            pending: HashSet::new(),
            cache: VecDeque::new(),
        }
    }
    pub fn show(&mut self, u: &mut e::Ui, item: &Value, size: f32) {
        while let Ok((url, pic)) = self.rx.try_recv() {
            self.pending.remove(&url);
            let texture = pic.map(|p| u.ctx().load_texture("cover", p, e::TextureOptions::LINEAR));
            self.cache.push_front((url, texture));
            self.cache.truncate(96);
        }
        let images = item["images"]
            .as_array()
            .or_else(|| item["album"]["images"].as_array());
        let link = images
            .and_then(|a| if size > 100. { a.first() } else { a.last() })
            .and_then(|i| i["url"].as_str())
            .unwrap_or("");
        let (r, _) = u.allocate_exact_size(e::Vec2::splat(size), e::Sense::hover());
        if let Some((_, Some(tex))) = self.cache.iter().find(|(k, _)| k == link) {
            if item["type"] == "artist" {
                let mut mesh = e::Mesh::with_texture(tex.id());
                mesh.vertices.push(e::epaint::Vertex {
                    pos: r.center(),
                    uv: e::pos2(0.5, 0.5),
                    color: e::Color32::WHITE,
                });
                for n in 0..=48 {
                    let v = e::Vec2::angled(n as f32 * std::f32::consts::TAU / 48.) * 0.5;
                    mesh.vertices.push(e::epaint::Vertex {
                        pos: r.center() + v * size,
                        uv: e::pos2(0.5, 0.5) + v,
                        color: e::Color32::WHITE,
                    });
                    if n > 0 {
                        mesh.add_triangle(0, n, n + 1)
                    }
                }
                u.painter().add(mesh);
                return;
            }
            u.painter().image(
                tex.id(),
                r,
                e::Rect::from_min_max(e::pos2(0., 0.), e::pos2(1., 1.)),
                e::Color32::WHITE,
            );
        } else {
            let fg = u.visuals().text_color();
            u.painter().rect_filled(r, 5., fg.gamma_multiply(0.10));
            u.painter().text(
                r.center(),
                e::Align2::CENTER_CENTER,
                "\u{e8d6}",
                super::look::font("glyph", size * 0.42),
                fg.gamma_multiply(0.65),
            );
            if !link.is_empty()
                && !self.pending.contains(link)
                && !self.cache.iter().any(|(k, _)| k == link)
                && self.tx.try_send(link.into()).is_ok()
            {
                self.pending.insert(link.into());
            }
        }
    }
}
#[test]
fn covers() {
    assert!(allowed("https://i.scdn.co/image/a"));
    assert!(!allowed("https://i.scdn.co.example.org/x"));
    assert!(!allowed("http://i.scdn.co/x"))
}

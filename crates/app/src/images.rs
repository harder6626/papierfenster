//! Vorschaubilder laden, dekodieren und als Texturen halten.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Context, Rect, TextureHandle, TextureOptions, Ui, pos2, vec2};
use paperless_api::{Client, with_query};
use tokio::sync::Semaphore;

use crate::backend::Backend;
use crate::theme;

const PARALLEL: usize = 8;
/// So viele Bilder bleiben im Grafikspeicher.
const KEEP: usize = 400;
const RETRY: Duration = Duration::from_secs(30);

pub struct Images {
    backend: Arc<Backend>,
    ready: HashMap<String, (TextureHandle, u64)>,
    loading: HashSet<String>,
    failed: HashMap<String, Instant>,
    frame: u64,
    slots: Arc<Semaphore>,
}

impl Images {
    pub fn new(backend: Arc<Backend>) -> Self {
        Self {
            backend,
            ready: HashMap::new(),
            loading: HashSet::new(),
            failed: HashMap::new(),
            frame: 0,
            slots: Arc::new(Semaphore::new(PARALLEL)),
        }
    }

    pub fn clear(&mut self) {
        self.ready.clear();
        self.loading.clear();
        self.failed.clear();
    }

    pub fn end_frame(&mut self) {
        self.frame += 1;
        if self.ready.len() > KEEP {
            let mut ages: Vec<u64> = self.ready.values().map(|v| v.1).collect();
            ages.sort_unstable();
            let limit = ages[ages.len() - KEEP];
            let frame = self.frame;
            self.ready.retain(|_, v| v.1 >= limit || v.1 + 2 > frame);
        }
    }

    /// Vorschaubild der ersten Seite. `modified` sorgt nach Änderungen für ein neues Bild.
    pub fn thumb(&mut self, id: u64, modified: &str) -> Option<TextureHandle> {
        let mut h = DefaultHasher::new();
        modified.hash(&mut h);
        let name = format!("bild-{id}-{:x}", h.finish());
        self.load(name, format!("documents/{id}/thumb/"), Some(id))
    }

    /// Anderes Bild vom Server, z. B. eine Seite für OCR-Vorlagen. Wird nicht gespeichert.
    pub fn remote(&mut self, path: &str) -> Option<TextureHandle> {
        self.load(path.to_owned(), path.to_owned(), None)
    }

    fn load(&mut self, name: String, path: String, document: Option<u64>) -> Option<TextureHandle> {
        let frame = self.frame;
        if let Some((texture, used)) = self.ready.get_mut(&name) {
            *used = frame;
            return Some(texture.clone());
        }
        let wait = self.failed.get(&name).is_some_and(|t| t.elapsed() < RETRY);
        if wait || !self.loading.insert(name.clone()) {
            return None;
        }
        let (backend, slots, client) = (self.backend.clone(), self.slots.clone(), self.backend.client());
        let epoch = backend.epoch();
        let b = backend.clone();
        b.spawn(async move {
            let _slot = slots.acquire().await;
            let image = bytes(&backend, client, &name, &path, document).await;
            let image = match image {
                Some(data) => tokio::task::spawn_blocking(move || decode(&data)).await.ok().flatten(),
                None => None,
            };
            backend.run_for(epoch, move |app| app.images.finished(name, image));
        });
        None
    }

    fn finished(&mut self, name: String, image: Option<ColorImage>) {
        self.loading.remove(&name);
        match image {
            Some(image) => self.put(name, image),
            None => {
                self.failed.insert(name, Instant::now());
            }
        }
    }

    /// Malt eine PDF-Seite im Hintergrund.
    pub fn make(&mut self, name: String, path: std::path::PathBuf, page: usize) {
        if self.failed.contains_key(&name) || !self.loading.insert(name.clone()) {
            return;
        }
        let (backend, slots) = (self.backend.clone(), self.slots.clone());
        let epoch = backend.epoch();
        self.backend.spawn(async move {
            let _slot = slots.acquire().await;
            let made = tokio::task::spawn_blocking(move || crate::pdf::render(&path, page, 280.0)).await;
            backend.run_for(epoch, move |app| app.images.finished(name, made.ok().flatten()));
        });
    }

    fn put(&mut self, name: String, image: ColorImage) {
        let texture = self.backend.ctx.load_texture(&name, image, TextureOptions::LINEAR);
        self.ready.insert(name, (texture, self.frame));
    }

    pub fn peek(&mut self, name: &str) -> Option<TextureHandle> {
        let frame = self.frame;
        self.ready.get_mut(name).map(|(t, used)| {
            *used = frame;
            t.clone()
        })
    }
}

async fn bytes(
    backend: &Backend,
    client: Option<Client>,
    name: &str,
    path: &str,
    document: Option<u64>,
) -> Option<Vec<u8>> {
    if document.is_some()
        && let Some(file) = backend.cache.file(name)
    {
        return std::fs::read(file).ok();
    }
    let data = client?.bytes(path).await.map_err(|e| eprintln!("{path}: {e}")).ok()?.to_vec();
    if document.is_some()
        && let Err(e) = backend.cache.write(name, &data, document)
    {
        eprintln!("{e}");
    }
    Some(data)
}

fn decode(data: &[u8]) -> Option<ColorImage> {
    let image = image::load_from_memory(data).map_err(|e| eprintln!("Bild: {e}")).ok()?;
    let image = if image.width().max(image.height()) > 2400 { image.thumbnail(2400, 2400) } else { image };
    let image = image.into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

/// Malt den oberen Teil einer Seite in das Rechteck, wie die Karten der Weboberfläche.
pub fn paint_top(ui: &Ui, texture: Option<&TextureHandle>, rect: Rect, radius: u8) {
    let Some(texture) = texture else {
        ui.painter().rect_filled(rect, radius, theme::of(ui).field);
        return;
    };
    let size = texture.resolution_vec2();
    let part = (size.x * rect.height() / rect.width() / size.y).min(1.0);
    let uv = Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, part));
    let shown = Rect::from_min_size(rect.min, vec2(rect.width(), rect.width() * size.y / size.x * part));
    ui.painter().rect_filled(rect, radius, egui::Color32::WHITE);
    egui::Image::new((texture.id(), shown.size())).uv(uv).corner_radius(radius).paint_at(ui, shown);
}

/// Malt das ganze Bild so groß wie möglich und liefert seine Fläche.
pub fn paint_fit(ui: &Ui, texture: &TextureHandle, rect: Rect) -> Rect {
    let size = texture.resolution_vec2();
    let scale = (rect.width() / size.x).min(rect.height() / size.y);
    let shown = Rect::from_center_size(rect.center(), size * scale);
    egui::Image::new((texture.id(), shown.size())).paint_at(ui, shown);
    shown
}

/// Adresse mit Version, falls nicht die neueste gemeint ist.
pub fn versioned(path: String, version: Option<u64>) -> String {
    match version {
        Some(v) => with_query(&path, &[("version", v.to_string())]),
        None => path,
    }
}

pub fn repaint_soon(ctx: &Context) {
    ctx.request_repaint_after(Duration::from_millis(200));
}

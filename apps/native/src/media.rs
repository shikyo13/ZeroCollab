//! Local-only, bounded media path. No user-supplied origin and no token in
//! texture keys. One blocking worker decodes a new artifact once.
use crate::{board::field, transport::Room};
use anyhow::{Context, Result, ensure};
use eframe::egui::{self, ColorImage, TextureHandle};
use serde_json::Value as V;
use std::{
    collections::{HashMap, VecDeque},
    io::Cursor,
    sync::mpsc::{Receiver, SyncSender, sync_channel},
};

fn load(room: &Room, url: &str) -> Result<ColorImage> {
    let bytes = if let Some(file) = url.strip_prefix("/uploads/") {
        room.download(file)?
    } else {
        room.browser_frame(url)?
    };
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(80 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().context("Unsupported image")?;
    ensure!(image.width() > 0 && image.height() > 0, "Empty image");
    let rgba = if image.width() > 1120 || image.height() > 720 {
        image.thumbnail(1120, 720).into_rgba8()
    } else {
        image.into_rgba8()
    };
    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        &rgba,
    ))
}

pub struct Media {
    tx: SyncSender<(String, String)>,
    results: Receiver<(String, Option<ColorImage>)>,
    images: HashMap<String, Option<TextureHandle>>,
    order: VecDeque<String>,
}
impl Media {
    #[cfg(feature = "preview")]
    pub fn example(texture: TextureHandle) -> Self {
        let (tx, _) = sync_channel(1);
        let (_, results) = sync_channel(1);
        let images = HashMap::from([("/uploads/example.png|1".to_owned(), Some(texture))]);
        Self {
            tx,
            results,
            images,
            order: VecDeque::new(),
        }
    }
    pub fn start(port: u16, token: String, ctx: egui::Context) -> Self {
        let (tx, rx) = sync_channel::<(String, String)>(6);
        let (out, results) = sync_channel(3);
        std::thread::spawn(move || {
            let Ok(room) = Room::local(&format!("http://127.0.0.1:{port}"), token) else {
                return;
            };
            for (key, url) in rx {
                let result = load(&room, &url).ok();
                if out.send((key, result)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            tx,
            results,
            images: HashMap::new(),
            order: VecDeque::new(),
        }
    }
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        artifact: &V,
        project: &str,
    ) -> Option<TextureHandle> {
        while let Ok((key, image)) = self.results.try_recv() {
            if let Some(slot) = self.images.get_mut(&key) {
                *slot = image.map(|pixels| {
                    ctx.load_texture("room evidence", pixels, egui::TextureOptions::LINEAR)
                });
            }
        }
        let url = field(artifact, "url");
        if url.is_empty() {
            return None;
        }
        if !url.starts_with("/uploads/")
            && url
                .strip_prefix("/api/runtime/browser/frame?project=")
                .and_then(|s| s.split('&').next())
                != Some(project)
        {
            return None;
        }
        let key = format!("{url}|{}", artifact["at"]);
        if let Some(texture) = self.images.get(&key) {
            return texture.clone();
        }
        if self.tx.try_send((key.clone(), url.into())).is_ok() {
            self.images.insert(key.clone(), None);
            self.order.push_back(key);
            if self.order.len() > 12
                && let Some(k) = self.order.pop_front()
            {
                self.images.remove(&k);
            }
        }
        None
    }
}

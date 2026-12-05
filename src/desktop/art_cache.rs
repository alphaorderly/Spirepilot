use crate::platform::art::GameArt;
use eframe::egui::{self, TextureHandle};
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};

pub struct ArtCache {
    jobs: SyncSender<String>,
    images: Receiver<(String, Option<egui::ColorImage>)>,
    cache: HashMap<String, (Option<TextureHandle>, Instant)>,
    recent: VecDeque<String>,
    in_flight: std::collections::HashSet<String>,
}

impl ArtCache {
    pub fn new(ctx: egui::Context) -> Self {
        let (jobs, work) = mpsc::sync_channel::<String>(24);
        let (finished, images) = mpsc::channel();
        std::thread::spawn(move || {
            let mut art = GameArt::new();
            while let Ok(key) = work.recv() {
                let image = art.image(&key);
                if finished.send((key, image)).is_err() {
                    break;
                }
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        });
        Self {
            jobs,
            images,
            cache: HashMap::new(),
            recent: VecDeque::new(),
            in_flight: Default::default(),
        }
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        for (key, image) in self.images.try_iter() {
            self.in_flight.remove(&key);
            let texture =
                image.map(|image| ctx.load_texture(&key, image, egui::TextureOptions::LINEAR));
            self.recent.retain(|old| old != &key);
            self.recent.push_back(key.clone());
            self.cache.insert(key, (texture, Instant::now()));
            while self.recent.len() > 160 {
                if let Some(old) = self.recent.pop_front() {
                    self.cache.remove(&old);
                }
            }
        }
    }
    pub fn get(&mut self, key: &str) -> Option<TextureHandle> {
        if let Some((texture, loaded)) = self.cache.get(key) {
            if loaded.elapsed() < Duration::from_secs(if texture.is_some() { 300 } else { 15 }) {
                return texture.clone();
            }
        }
        if !self.in_flight.contains(key) && self.jobs.try_send(key.to_owned()).is_ok() {
            self.in_flight.insert(key.to_owned());
        }
        self.cache.get(key).and_then(|(texture, _)| texture.clone())
    }
}

pub fn option_key<'a>(option: &'a Value) -> &'a str {
    option["key"]
        .as_str()
        .or_else(|| option["id"].as_str())
        .unwrap_or("")
}

pub fn art_key(run: &Value, option: &Value) -> Option<String> {
    let id = option["id"].as_str()?;
    let (category, id) = id.split_once('.').unwrap_or(("", id));
    let id = id.trim_end_matches('+');
    match (category, option["kind"].as_str().unwrap_or("")) {
        ("RELIC", _) | (_, "relic") => Some(format!("item:RELIC:{id}")),
        ("POTION", _) | (_, "potion") => Some(format!("item:POTION:{id}")),
        ("CARD", _) | (_, "card" | "attack" | "skill" | "power") => {
            let character = run["character"].as_str()?.rsplit('.').next()?;
            Some(format!("art:{character}:{id}"))
        }
        _ => None,
    }
}

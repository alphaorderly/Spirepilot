mod art_cache;
mod controls;
mod history_view;
mod live;
mod overlay;
mod platform;
mod preferences;
mod reward;
mod style_kit;
mod theme;

use crate::{bridge::BridgeFeed, coach::Coach};
use art_cache::{art_key, option_key, ArtCache};
use controls::{Command, Controls};
use eframe::egui::{
    self, Align, Frame, Layout, Margin, RichText, ViewportBuilder, ViewportCommand, ViewportId,
};
use platform::Bounds;
use preferences::Preferences;
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use style_kit::{
    bevel_box, paint_brand_emblem, ui_divider, ui_ledger_row, ui_nav_item, FrameTone,
};
use theme::{
    bold_font, tr, BG, CAUTION, DIM, GOLD, INK, MUTED, POSITIVE, SIDEBAR, SURFACE_ALT,
};

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: ViewportBuilder::default()
            .with_title("Spiresmith")
            .with_transparent(true)
            .with_inner_size([1000., 700.])
            .with_min_inner_size([720., 500.])
            .with_icon(theme::icon()),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "Spiresmith",
        options,
        Box::new(|cc| Ok(Box::new(Desktop::new(&cc.egui_ctx)))),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Live,
    History,
    Settings,
}

#[derive(Default)]
struct Live {
    frame: Option<Arc<Value>>,
    status: String,
    bounds: Option<Bounds>,
}

struct Watch {
    latest: Arc<Mutex<Option<Live>>>,
    stop: Arc<AtomicBool>,
}
impl Watch {
    fn start(ctx: egui::Context, replay: bool) -> Self {
        let latest = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let inbox = Arc::clone(&latest);
        let stopped = Arc::clone(&stop);
        thread::spawn(move || {
            let mut feed = BridgeFeed::new();
            let mut frame = None;
            let mut previous_bounds = None;
            let mut first = true;
            while !stopped.load(Ordering::Relaxed) {
                let changed = feed.poll();
                if changed || first {
                    frame = feed.snapshot().cloned().map(Arc::new);
                }
                let bounds = frame.as_deref().and_then(|v| Bounds::for_game(v, replay));
                if first || changed || bounds != previous_bounds {
                    if let Ok(mut slot) = inbox.lock() {
                        *slot = Some(Live {
                            frame: frame.clone(),
                            status: feed.status().to_owned(),
                            bounds,
                        });
                    }
                    previous_bounds = bounds;
                    first = false;
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
                thread::sleep(Duration::from_millis(if frame.is_some() {
                    70
                } else {
                    360
                }));
            }
        });
        Self { latest, stop }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Desktop {
    watch: Watch,
    live: Live,
    coach: Coach,
    prefs: Preferences,
    controls: Controls,
    art: ArtCache,
    page: Page,
    selected_history: String,
    selected_route: Option<String>,
    expanded_offer: Option<String>,
    hidden_revision: Option<u64>,
    detail: bool,
    overlay_pages: overlay::OverlayPages,
    smoke: bool,
    replay: bool,
    started: Instant,
    frames: u32,
    overlay_frames: u32,
    rendered_reward_options: usize,
    last_overlay_bounds: Option<Bounds>,
    _sandbox: Option<tempfile::TempDir>,
}
impl Desktop {
    fn new(ctx: &egui::Context) -> Self {
        theme::setup(ctx);
        let replay = std::env::var_os("SPIRESMITH_REPLAY_FILE").is_some();
        let smoke = std::env::var_os("SPIRESMITH_SMOKE").is_some();
        let sandbox = if replay || smoke {
            tempfile::tempdir().ok()
        } else {
            None
        };
        let dir = sandbox
            .as_ref()
            .map(|s| s.path().to_owned())
            .unwrap_or_else(crate::game::data_dir);
        let mut coach = Coach::open(dir);
        coach.set_offline(replay || smoke);
        let prefs = Preferences::new(&coach.settings);
        let controls = Controls::new(ctx, coach.settings.language == "en", smoke);
        Self {
            watch: Watch::start(ctx.clone(), replay),
            live: Live::default(),
            coach,
            prefs,
            controls,
            art: ArtCache::new(ctx.clone()),
            page: Page::Live,
            selected_history: String::new(),
            selected_route: None,
            expanded_offer: None,
            hidden_revision: None,
            detail: false,
            overlay_pages: overlay::OverlayPages::default(),
            smoke,
            replay,
            started: Instant::now(),
            frames: 0,
            overlay_frames: 0,
            rendered_reward_options: 0,
            last_overlay_bounds: None,
            _sandbox: sandbox,
        }
    }
    fn tick(&mut self, ctx: &egui::Context) {
        self.art.poll(ctx);
        let incoming = self
            .watch
            .latest
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        if let Some(live) = incoming {
            let previous_scene = self.coach.scene_revision();
            match (&live.frame, &self.live.frame) {
                (Some(frame), Some(old)) if Arc::ptr_eq(frame, old) => {}
                (Some(frame), _) => self.coach.update(frame),
                (None, _) => self.coach.clear(),
            }
            if previous_scene != self.coach.scene_revision() {
                self.overlay_pages = overlay::OverlayPages::default();
                self.selected_route = None;
                self.expanded_offer = None;
            }
            self.live = live;
        }
        self.coach.poll();
        self.controls.sync_shortcuts(
            !self.replay && self.live.bounds.is_some() && self.coach.settings.show_overlay,
            !self.replay && self.live.bounds.is_some() && self.coach.live_state == crate::coach::LiveState::CombatReady,
        );
        for command in self.controls.pending() {
            match command {
                Command::Settings => self.page = Page::Settings,
                Command::History => self.page = Page::History,
                Command::CombatPlan => self.coach.request_combat(),
                Command::Details => {
                    self.overlay_pages.advance(&mut self.detail);
                    self.hidden_revision = None;
                }
                Command::Guide => {
                    let revision = self.coach.scene_revision();
                    self.hidden_revision =
                        (self.hidden_revision != Some(revision)).then_some(revision);
                }
                Command::Quit => ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close),
            }
        }
        if self.coach.busy() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
    fn sidebar(&mut self, ctx: &egui::Context, en: bool) {
        egui::SidePanel::left("navigation")
            .exact_width(226.)
            .resizable(false)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::symmetric(14, 16)))
            .show(ctx, |ui| {
                // Brand header with forged-gold Spire + Anvil emblem
                ui.horizontal(|ui| {
                    let (emblem_rect, _) =
                        ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                    paint_brand_emblem(ui.painter(), emblem_rect);
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("SPIRESMITH")
                            .font(bold_font(18.5))
                            .color(GOLD),
                    );
                });
                ui.add_space(6.0);
                ui_divider(ui, FrameTone::Gold);
                ui.add_space(10.0);

                // Navigation + Connection status inside dark-iron beveled container
                bevel_box(
                    ui,
                    FrameTone::Iron,
                    SURFACE_ALT,
                    true,
                    Margin::symmetric(10, 12),
                    None,
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        for (page, ko, eng) in [
                            (Page::Live, "실시간 판단", "Live"),
                            (Page::History, "런 복기", "History"),
                            (Page::Settings, "설정", "Settings"),
                        ] {
                            if ui_nav_item(ui, tr(en, ko, eng), self.page == page).clicked() {
                                self.page = page;
                                self.prefs.notice.clear();
                            }
                        }
                        ui.add_space(6.0);
                        ui_divider(ui, FrameTone::Iron);
                        ui.add_space(4.0);

                        let (dot_color, status_text) = match self.live.status.as_str() {
                            "Connected" => {
                                let suffix = self
                                    .live
                                    .frame
                                    .as_deref()
                                    .and_then(|f| {
                                        let act = f["run"]["act"].as_i64()?;
                                        let floor = f["run"]["floor"].as_i64()?;
                                        Some(if en {
                                            format!(" · Act {act} · F{floor}")
                                        } else {
                                            format!(" · {act}막 · {floor}층")
                                        })
                                    })
                                    .unwrap_or_default();
                                (
                                    POSITIVE,
                                    format!("{}{suffix}", tr(en, "연결됨", "Connected")),
                                )
                            }
                            "Replay" => (CAUTION, tr(en, "기록 재생 중", "Replay").to_owned()),
                            "Game disconnected" => (
                                DIM,
                                tr(en, "게임 연결 끊김", "Game disconnected").to_owned(),
                            ),
                            "" | "Waiting for game" => {
                                (DIM, tr(en, "게임 대기 중", "Waiting for game").to_owned())
                            }
                            other => (MUTED, other.to_owned()),
                        };
                        ui.horizontal(|ui| {
                            let (dot, _) =
                                ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot.center(), 3.8, dot_color);
                            ui.label(
                                RichText::new(status_text)
                                    .size(12.0)
                                    .color(if self.live.frame.is_some() {
                                        dot_color
                                    } else {
                                        MUTED
                                    }),
                            );
                        });
                    },
                );

                // Bottom-anchored Metadata Ledger (SOURCE / FILTER / SAMPLE / MODE)
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    let advice = self.coach.advice.as_ref();
                    let meta = advice.and_then(|a| a.meta.as_ref());

                    let source = advice.map(|a| a.source.as_str()).unwrap_or("—");
                    let filter = meta
                        .map(|m| m.applied_scope.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("—");
                    let filter_color = if meta.is_some_and(|m| m.widened) {
                        CAUTION
                    } else if filter == "—" {
                        DIM
                    } else {
                        INK
                    };
                    let sample = meta
                        .map(|m| m.sample_note.as_str())
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            s.strip_prefix("n=")
                                .map(|n| format!("{n} runs"))
                                .unwrap_or_else(|| s.to_owned())
                        })
                        .unwrap_or_else(|| "—".into());

                    let (mode_text, mode_color) = if self.replay {
                        ("◆ Offline · Replay", CAUTION)
                    } else if advice.is_some() {
                        ("◆ Live · AI", GOLD)
                    } else {
                        ("◆ Live", MUTED)
                    };

                    bevel_box(
                        ui,
                        FrameTone::Iron,
                        SURFACE_ALT,
                        false,
                        Margin::symmetric(10, 10),
                        None,
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 5.0;
                            ui_ledger_row(
                                ui,
                                "SOURCE",
                                source,
                                if source == "—" { DIM } else { INK },
                            );
                            ui_ledger_row(ui, "FILTER", filter, filter_color);
                            ui_ledger_row(
                                ui,
                                "SAMPLE",
                                &sample,
                                if sample == "—" { DIM } else { MUTED },
                            );
                            ui_ledger_row(ui, "MODE", mode_text, mode_color);
                        },
                    );
                });
            });
    }
    fn live_page(&mut self, ui: &mut egui::Ui, en: bool) {
        let Some(state) = self.live.frame.as_deref() else {
            if live::show_waiting(ui, en) {
                self.page = Page::Settings;
            }
            return;
        };
        let run = &state["run"];
        let screen = state["screen"].as_str().unwrap_or("");
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(theme::screen_name(screen, en))
                    .font(bold_font(24.0))
                    .color(INK),
            );
            ui.add_space(8.0);
            if let Some(name) = run["character"].as_str() {
                let id = name.trim_start_matches("CHARACTER.");
                if let Some(texture) = self.art.get(&format!("emblem:{id}")) {
                    ui.image((texture.id(), egui::vec2(24., 24.)));
                }
                ui.label(RichText::new(id).font(bold_font(14.0)).color(GOLD));
            }
            let mut stats = Vec::new();
            if let (Some(act), Some(floor)) = (run["act"].as_i64(), run["floor"].as_i64()) {
                stats.push(if en {
                    format!("Act {act} · F{floor}")
                } else {
                    format!("{act}막 {floor}층")
                });
            }
            if let Some(hp) = run["hp"].as_i64() {
                if let Some(max_hp) = run["maxHp"].as_i64() {
                    stats.push(format!("HP {hp}/{max_hp}"));
                } else {
                    stats.push(format!("HP {hp}"));
                }
            }
            if let Some(gold) = run["gold"].as_i64() {
                stats.push(format!("{gold}G"));
            }
            for item in stats {
                ui.label(RichText::new("|").color(DIM));
                ui.label(RichText::new(item).size(13.5).color(MUTED));
            }
            if let Some(version) = state["gameVersion"].as_str() {
                ui.label(RichText::new("|").color(DIM));
                ui.label(RichText::new(version).size(12.5).color(DIM));
            }
        });
        ui_divider(ui, FrameTone::Iron);
        ui.add_space(6.0);
        use crate::coach::LiveState;
        match &self.coach.live_state {
            LiveState::NeedsSetup => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr(
                        en,
                        "AI를 연결하면 추천을 볼 수 있습니다.",
                        "Connect an AI provider for recommendations.",
                    ));
                    if ui.button(tr(en, "AI 설정", "AI settings")).clicked() {
                        self.prefs.tab = preferences::SettingsTab::AiProfiles;
                        self.page = Page::Settings;
                    }
                });
            }
            LiveState::CombatReady => {
                let shortcut = controls::COMBAT_SHORTCUT;
                if ui.button(format!("{}  ({shortcut})", tr(en, "연계 요청", "Request combat plan"))).clicked() {
                    self.coach.request_combat();
                }
            }
            LiveState::Waiting => {
                ui.label(tr(en, "AI 응답 대기 중…", "Waiting for AI…"));
            }
            LiveState::Failed(error) => {
                ui.colored_label(
                    CAUTION,
                    format!("{} · {error}", tr(en, "AI 추천 실패", "AI request failed")),
                );
                if ui.button(tr(en, "다시 시도", "Retry")).clicked() {
                    self.coach.retry_live();
                }
            }
            LiveState::Idle => {}
        }
        if screen == "reward" {
            self.rendered_reward_options = reward::show(
                ui,
                state,
                self.coach.advice.as_ref(),
                None,
                &mut self.art,
                en,
                self.detail,
                &mut self.expanded_offer,
            );
            if self.coach.advice.is_some() {
                ui.checkbox(
                    &mut self.detail,
                    tr(en, "모든 후보 상세 펼치기", "Expand all candidate details"),
                );
            }
        } else {
            live::show_screen(
                ui,
                state,
                self.coach.advice.as_ref(),
                &mut self.art,
                en,
                &mut self.detail,
                &mut self.selected_route,
                &mut self.expanded_offer,
            );
        }
        live::show_inventory_drawers(ui, state, &mut self.art, en);
    }
    fn history(&mut self, ui: &mut egui::Ui, en: bool) {
        if let Some(action) = history_view::show(
            ui,
            &self.coach,
            &mut self.selected_history,
            &mut self.expanded_offer,
            &mut self.art,
            en,
        ) {
            match action {
                history_view::HistoryAction::RequestReview(id) => {
                    self.prefs.notice = self
                        .coach
                        .request_review(&id)
                        .map(|_| tr(en, "복기 요청 중…", "Review requested…").into())
                        .unwrap_or_else(|e| e);
                }
                history_view::HistoryAction::RequestStats(id) => {
                    self.prefs.notice = self
                        .coach
                        .request_history_stats(&id)
                        .map(|_| {
                            tr(
                                en,
                                "Spire Codex 커뮤니티 통계 이력 조회 중…",
                                "Loading Spire Codex community stats…",
                            )
                            .into()
                        })
                        .unwrap_or_else(|e| e);
                }
            }
        }
    }
    fn show_overlay(&mut self, ctx: &egui::Context) {
        let (Some(state), Some(bounds)) = (self.live.frame.as_deref(), self.live.bounds) else {
            self.last_overlay_bounds = None;
            return;
        };
        let settings = &self.coach.settings;
        if self.replay
            || !settings.show_overlay
            || !settings.show_guide
            || self.hidden_revision == Some(self.coach.scene_revision())
        {
            self.last_overlay_bounds = None;
            return;
        }
        let Some(content) = overlay::OverlayContent::for_scene(
            state,
            &self.coach.live_state,
            self.coach.advice.as_ref(),
            settings.language == "en",
        ) else {
            self.last_overlay_bounds = None;
            return;
        };
        let art = content
            .advice()
            .and_then(|advice| advice.choice.as_deref())
            .and_then(|key| {
                state["options"]
                    .as_array()?
                    .iter()
                    .find(|v| option_key(v) == key)
            })
            .and_then(|option| art_key(&state["run"], option))
            .and_then(|key| self.art.get(&key));
        #[cfg(not(windows))]
        let bounds_changed = self.last_overlay_bounds != Some(bounds);
        let logical_pos = bounds.origin / bounds.scale;
        let logical_size = bounds.size / bounds.scale;
        let viewport = ViewportBuilder::default()
            .with_title(platform::OVERLAY_TITLE)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_active(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_mouse_passthrough(true)
            .with_position(logical_pos)
            .with_inner_size(logical_size);
        let id = ViewportId::from_hash_of("game-overlay");
        ctx.show_viewport_immediate(id, viewport, |view, kind| {
            if kind == egui::ViewportClass::Embedded {
                return;
            }
            #[cfg(not(windows))]
            if bounds_changed {
                view.send_viewport_cmd(ViewportCommand::OuterPosition(logical_pos));
                view.send_viewport_cmd(ViewportCommand::InnerSize(logical_size));
            }
            platform::configure_overlay(bounds);
            let _ = overlay::draw(
                view,
                state,
                settings,
                content,
                self.detail,
                art.as_ref(),
                &mut self.overlay_pages,
            );
            self.overlay_frames += 1;
        });
        self.last_overlay_bounds = Some(bounds);
    }
}

impl eframe::App for Desktop {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0., 0., 0., 0.]
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.frames += 1;
        self.tick(ctx);
        let en = self.coach.settings.language == "en";
        self.sidebar(ctx, en);
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(23))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("work-area", self.page as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        match self.page {
                            Page::Live => self.live_page(ui, en),
                            Page::History => self.history(ui, en),
                            Page::Settings => self.prefs.settings_hub(ui, &mut self.coach, en),
                        }
                        if !self.prefs.notice.is_empty() {
                            ui.separator();
                            ui.colored_label(GOLD, &self.prefs.notice);
                        }
                        if !self.coach.status.is_empty() {
                            ui.colored_label(MUTED, &self.coach.status);
                        }
                        if self.page == Page::Settings && !self.controls.warnings.is_empty() {
                            for warning in &self.controls.warnings {
                                ui.colored_label(GOLD, warning);
                            }
                        }
                    });
            });
        self.show_overlay(ctx);
        if self.smoke {
            let waited = self.started.elapsed();
            if (self.frames >= 3
                && waited > Duration::from_millis(400)
                && (!self.replay || self.rendered_reward_options > 0))
                || waited > Duration::from_secs(8)
            {
                if let Some(path) = std::env::var_os("SPIRESMITH_SMOKE_REPORT") {
                    let korean_font = ctx
                        .fonts(|f| f.has_glyphs(&egui::FontId::proportional(14.), "게임설정추천"));
                    let report = serde_json::json!({"frames": self.frames, "overlayFrames": self.overlay_frames,
                        "bridge": self.live.status, "koreanFont": korean_font,
                        "screen": self.live.frame.as_ref().map(|v| &v["screen"]),
                        "renderedOptions": self.rendered_reward_options,
                        "recommendation": self.coach.advice.as_ref().map(|a| &a.detail)});
                    if let Err(e) = std::fs::write(path, report.to_string()) {
                        eprintln!("Smoke report: {e}");
                    }
                }
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_millis(70));
            }
        }
    }
}

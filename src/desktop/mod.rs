mod art_cache;
mod controls;
mod icons;
mod live;
mod metrics;
mod preferences;
mod reward;
mod style_kit;
mod theme;

use crate::{
    coach::Coach,
    platform::{
        bridge::{live_snapshot_path, BridgeFeed, IpcServer},
        updater::{self, AppUpdater, UpdateState},
    },
    protocol::hud,
};
use art_cache::ArtCache;
use controls::{Command, Controls};
use eframe::egui::{
    self, Align, Frame, Layout, Margin, RichText, ViewportBuilder, ViewportCommand, ViewportId,
};
use preferences::Preferences;
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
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

pub fn run(replay_file: Option<std::path::PathBuf>) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: ViewportBuilder::default()
            .with_title("Spirepilot")
            .with_inner_size([1000., 700.])
            .with_min_inner_size([720., 500.])
            .with_icon(theme::icon()),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "Spirepilot",
        options,
        Box::new(move |cc| Ok(Box::new(Desktop::new(&cc.egui_ctx, replay_file)))),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Live,
    Settings,
}

#[derive(Default)]
struct Live {
    frame: Option<Arc<Value>>,
    status: String,
}

struct Watch {
    hud: Arc<Mutex<Option<Arc<Value>>>>,
    display: Arc<Mutex<Option<Value>>>,
    latest: Arc<Mutex<Option<Live>>>,
    ipc: Option<Arc<IpcServer>>,
    wake: Arc<(Mutex<bool>, Condvar)>,
    stop: Arc<AtomicBool>,
}
impl Watch {
    fn start(
        ctx: egui::Context,
        replay_file: Option<std::path::PathBuf>,
        replay: bool,
        smoke: bool,
    ) -> Self {
        let latest = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let wake = Arc::new((Mutex::new(false), Condvar::new()));
        let inbox = Arc::clone(&latest);
        let stopped = Arc::clone(&stop);
        let hud = Arc::new(Mutex::new(None::<Arc<Value>>));
        let outbox = Arc::clone(&hud);
        let display = Arc::new(Mutex::new(None::<Value>));
        let prefs = Arc::clone(&display);

        let path = live_snapshot_path();
        let ipc = if !replay && !smoke {
            let wake_cb = Arc::clone(&wake);
            IpcServer::start(&path, move || {
                let (lock, cvar) = &*wake_cb;
                *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
                cvar.notify_one();
            })
            .map(Arc::new)
        } else {
            None
        };
        let ipc_bg = ipc.clone();
        let wake_bg = Arc::clone(&wake);

        thread::spawn(move || {
            let mut writer = hud::Writer::new(path.with_file_name("hud-v2.json"));
            let mut settings_writer = hud::Writer::new(path.with_file_name("hud-settings-v2.json"));
            let mut hud_error = None;
            let mut feed = BridgeFeed::open(replay_file);
            let mut frame = None;
            let mut first = true;
            while !stopped.load(Ordering::Relaxed) {
                let mut changed = false;
                if let Some(ref server) = ipc_bg {
                    if let Some(pushed) = server.take_frame() {
                        changed |= feed.accept_push(pushed);
                    }
                }
                if !changed {
                    changed = feed.poll();
                }
                if changed || first {
                    frame = feed.snapshot().cloned().map(Arc::new);
                }
                let previous_error = hud_error.clone();
                if !replay && !smoke {
                    let message = outbox.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let current = message.as_deref().filter(|v| {
                        frame.as_deref().is_some_and(|f| {
                            hud::integrated(f)
                                && f["session"] == v["session"]
                                && f["hudRevision"] == v["revision"]
                                && f["screen"] == v["screen"]
                                && f["hudRequest"]["number"] == v["request"]
                        })
                    });
                    let settings = prefs.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if let Some(ref server) = ipc_bg {
                        if let Some(ref s) = settings {
                            server.send_settings(s);
                        }
                        if let Some(c) = current {
                            server.send_hud(c);
                        }
                        server.heartbeat();
                    }
                    match settings_writer.poll(settings.as_ref()).and_then(|_| writer.poll(current)) {
                        Ok(true) => hud_error = None,
                        Ok(false) if current.is_none() => hud_error = None,
                        Ok(false) => {}
                        Err(e) => hud_error = Some(e),
                    }
                }
                if first || changed || previous_error != hud_error {
                    *inbox.lock().unwrap_or_else(|e| e.into_inner()) = Some(Live {
                        frame: frame.clone(),
                        status: hud_error
                            .as_ref()
                            .map(|e| format!("HUD: {e}"))
                            .unwrap_or_else(|| feed.status().to_owned()),
                    });
                    first = false;
                    ctx.request_repaint_of(ViewportId::ROOT);
                } else if ipc_bg.as_ref().is_some_and(|s| s.has_spirenet_obs()) {
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
                let wait = Duration::from_millis(if frame.is_some() { 20 } else { 250 });
                let (lock, cvar) = &*wake_bg;
                let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                if !*guard {
                    let (g, _) = cvar.wait_timeout(guard, wait).unwrap_or_else(|e| e.into_inner());
                    guard = g;
                }
                *guard = false;
            }
        });
        Self { latest, stop, hud, display, ipc, wake }
    }

    fn take_spirenet_obs(&self) -> Option<crate::rl::SpireNetObsPacket> {
        self.ipc.as_ref().and_then(|s| s.take_spirenet_obs())
    }

    fn push_outgoing(&self, settings: Value, reply: Option<Value>) {
        if let Some(ref server) = self.ipc {
            server.send_settings(&settings);
            if let Some(ref r) = reply {
                server.send_hud(r);
            }
        }
        *self.display.lock().unwrap_or_else(|e| e.into_inner()) = Some(settings);
        *self.hud.lock().unwrap_or_else(|e| e.into_inner()) = reply.map(Arc::new);
        let (lock, cvar) = &*self.wake;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cvar.notify_one();
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let (lock, cvar) = &*self.wake;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cvar.notify_all();
    }
}

struct Desktop {
    watch: Watch,
    hud_client: hud::Client,
    live: Live,
    coach: Coach,
    updater: AppUpdater,
    bridge_outdated: bool,
    prefs: Preferences,
    controls: Controls,
    art: ArtCache,
    page: Page,
    selected_route: Option<String>,
    expanded_offer: Option<String>,
    hidden_revision: Option<u64>,
    detail: bool,
    show_spirenet_logs: bool,
    smoke: bool,
    replay: bool,
    started: Instant,
    frames: u32,
    rendered_reward_options: usize,
    _sandbox: Option<tempfile::TempDir>,
}
impl Desktop {
    fn new(ctx: &egui::Context, replay_file: Option<std::path::PathBuf>) -> Self {
        theme::setup(ctx);
        let replay = replay_file.is_some()
            || std::env::var_os("SPIREPILOT_REPLAY_FILE")
                .or_else(|| std::env::var_os("SPIRESMITH_REPLAY_FILE"))
                .is_some();
        let smoke = std::env::var_os("SPIREPILOT_SMOKE")
            .or_else(|| std::env::var_os("SPIRESMITH_SMOKE"))
            .is_some();
        let sandbox = if replay || smoke {
            tempfile::tempdir().ok()
        } else {
            None
        };
        let dir = sandbox
            .as_ref()
            .map(|s| s.path().to_owned())
            .unwrap_or_else(crate::platform::game::data_dir);
        let mut coach = Coach::open(dir.clone());
        let wake_ctx = ctx.clone();
        coach.set_wake_callback(Arc::new(move || {
            wake_ctx.request_repaint_of(ViewportId::ROOT);
        }));
        coach.set_offline(replay || smoke);
        coach.start_auto_weight_update();
        let mut updater = AppUpdater::new(ctx.clone(), dir, replay || smoke);
        if !replay && !smoke && coach.settings.app_auto_update {
            updater.check(true);
        }
        let bridge_outdated = !replay && !smoke && crate::platform::game::bridge_update_needed();
        let prefs = Preferences::new(&coach.settings);
        let controls = Controls::new(ctx, coach.settings.language == "en", smoke);
        Self {
            watch: Watch::start(ctx.clone(), replay_file, replay, smoke),
            hud_client: hud::Client::new(),
            live: Live::default(),
            coach,
            updater,
            bridge_outdated,
            prefs,
            controls,
            art: ArtCache::new(ctx.clone()),
            page: Page::Live,
            selected_route: None,
            expanded_offer: None,
            hidden_revision: None,
            detail: false,
            show_spirenet_logs: false,
            smoke,
            replay,
            started: Instant::now(),
            frames: 0,
            rendered_reward_options: 0,
            _sandbox: sandbox,
        }
    }
    fn tick(&mut self, ctx: &egui::Context) {
        self.art.poll(ctx);
        let mut pending_obs = self.watch.take_spirenet_obs();
        let incoming = self
            .watch
            .latest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(live) = incoming {
            let previous_scene = self.coach.scene_revision();
            let frame_changed = match (&live.frame, &self.live.frame) {
                (Some(frame), Some(old)) if Arc::ptr_eq(frame, old) => false,
                (Some(_), _) => true,
                (None, _) => false,
            };
            if frame_changed {
                if let Some(pkt) = pending_obs.take() {
                    self.coach.stage_spirenet_obs(pkt);
                }
            }
            match (&live.frame, &self.live.frame) {
                (Some(frame), Some(old)) if Arc::ptr_eq(frame, old) => {}
                (Some(frame), _) => self.coach.update(frame),
                (None, _) => self.coach.clear(),
            }
            if previous_scene != self.coach.scene_revision() {
                self.selected_route = None;
                self.expanded_offer = None;
            }
            if !self.replay && !self.smoke {
                if let Some(action) = live
                    .frame
                    .as_deref()
                    .and_then(|f| self.hud_client.poll_request(f))
                {
                    match action {
                        hud::HudAction::Cancel => self.coach.cancel_explain(),
                        hud::HudAction::Explain => self.coach.request_explain(),
                        hud::HudAction::SetRlEnabled(enabled) => {
                            match self.coach.set_rl_enabled(enabled) {
                                Ok(()) => self.prefs.draft.rl_enabled = enabled,
                                Err(e) => self.coach.status = e,
                            }
                        }
                        hud::HudAction::SetCombatRlEnabled(enabled) => {
                            match self.coach.set_combat_rl_enabled(enabled) {
                                Ok(()) => {
                                    self.prefs.draft.combat_rl_enabled =
                                        self.coach.settings.combat_rl_enabled;
                                    self.prefs.draft.rl_enabled = self.coach.settings.rl_enabled;
                                }
                                Err(e) => self.coach.status = e,
                            }
                        }
                    }
                }
            }
            self.live = live;
        }
        if let Some(pkt) = pending_obs {
            self.coach.observe_spirenet_obs(pkt);
        }
        self.coach.poll();
        if self.updater.poll() {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
        for command in self.controls.pending() {
            match command {
                Command::Settings => self.page = Page::Settings,
                Command::Guide => {
                    let revision = self.coach.scene_revision();
                    self.hidden_revision =
                        (self.hidden_revision != Some(revision)).then_some(revision);
                }
                Command::Quit => ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close),
            }
        }
        if self.coach.rl_pending() {
            ctx.request_repaint_after(Duration::from_millis(8));
        } else if self.coach.auto_ai_pending() {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if self.coach.busy()
            || self.updater.busy()
            || matches!(
                self.coach.spirenet_status,
                crate::rl::SpireNetStatus::Bootstrapping { .. }
                    | crate::rl::SpireNetStatus::Downloading { .. }
            )
        {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }
    fn sidebar(&mut self, ctx: &egui::Context, en: bool) {
        egui::SidePanel::left("navigation")
            .exact_width(240.)
            .resizable(false)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::symmetric(16, 20)))
            .show(ctx, |ui| {
                // Brand header with Guiding Card emblem
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (emblem_rect, _) =
                        ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                    paint_brand_emblem(ui.painter(), emblem_rect);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("Spirepilot")
                                .font(bold_font(18.0))
                                .color(INK),
                        );
                        ui.label(
                            RichText::new(format!("v{}", updater::current_version()))
                                .size(11.5)
                                .color(DIM),
                        );
                    });
                });
                ui.add_space(12.0);
                ui_divider(ui, FrameTone::Iron);
                ui.add_space(12.0);

                // Quiet navigation rows directly on sidebar surface (no nested box chrome)
                ui.spacing_mut().item_spacing.y = 4.0;
                for (page, ko, eng) in [
                    (Page::Live, "실시간 판단", "Live"),
                    (Page::Settings, "설정", "Settings"),
                ] {
                    if ui_nav_item(ui, tr(en, ko, eng), self.page == page).clicked() {
                        self.page = page;
                        self.prefs.clear_notices();
                    }
                }
                ui.add_space(12.0);
                ui_divider(ui, FrameTone::Iron);
                ui.add_space(8.0);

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
                                    format!(" · {act}막 {floor}층")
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
                        tr(en, "게임 연결 끊김", "Disconnected").to_owned(),
                    ),
                    "" | "Waiting for game" => {
                        (DIM, tr(en, "게임 대기 중", "Waiting for game").to_owned())
                    }
                    other => (MUTED, other.to_owned()),
                };
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, dot_color);
                    ui.label(
                        RichText::new(status_text)
                            .size(12.5)
                            .color(if self.live.frame.is_some() {
                                dot_color
                            } else {
                                MUTED
                            }),
                    );
                });

                if self.updater.banner_visible() {
                    ui.add_space(10.0);
                    let mut start_download = false;
                    let mut start_install = false;
                    let mut open_details = false;
                    let mut dismiss = false;
                    bevel_box(
                        ui,
                        FrameTone::Gold,
                        SURFACE_ALT,
                        false,
                        Margin::symmetric(12, 10),
                        None,
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            match &self.updater.state {
                                UpdateState::Available(info) => {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(if en {
                                                format!("Update {}", info.tag)
                                            } else {
                                                format!("새 버전 {}", info.tag)
                                            })
                                            .font(bold_font(13.0))
                                            .color(GOLD),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui
                                                    .small_button("×")
                                                    .on_hover_text(tr(en, "닫기", "Dismiss"))
                                                    .clicked()
                                                {
                                                    dismiss = true;
                                                }
                                            },
                                        );
                                    });
                                    ui.horizontal_wrapped(|ui| {
                                        if style_kit::ui_button(
                                            ui,
                                            tr(en, "지금 업데이트", "Update now"),
                                            FrameTone::Gold,
                                            true,
                                        )
                                        .clicked()
                                        {
                                            start_download = true;
                                        }
                                        if ui.small_button(tr(en, "상세", "Details")).clicked() {
                                            open_details = true;
                                        }
                                    });
                                }
                                UpdateState::Downloading { info, percent, .. } => {
                                    ui.label(
                                        RichText::new(if en {
                                            format!("Downloading {}… {}%", info.tag, percent)
                                        } else {
                                            format!("{} 다운로드 중… {}%", info.tag, percent)
                                        })
                                        .size(12.5)
                                        .color(GOLD),
                                    );
                                    ui.add(
                                        egui::ProgressBar::new((*percent as f32) / 100.0)
                                            .desired_height(6.0),
                                    );
                                }
                                UpdateState::ReadyToInstall { info, .. } => {
                                    ui.label(
                                        RichText::new(if en {
                                            format!("{} ready to install", info.tag)
                                        } else {
                                            format!("{} 설치 준비됨", info.tag)
                                        })
                                        .font(bold_font(12.5))
                                        .color(POSITIVE),
                                    );
                                    if style_kit::ui_button(
                                        ui,
                                        tr(en, "설치 후 재시작", "Install & Restart"),
                                        FrameTone::Gold,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        start_install = true;
                                    }
                                }
                                UpdateState::Installing { version } => {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            RichText::new(if en {
                                                format!("Installing v{version}…")
                                            } else {
                                                format!("v{version} 설치 중…")
                                            })
                                            .size(12.5)
                                            .color(GOLD),
                                        );
                                    });
                                }
                                _ => {}
                            }
                        },
                    );
                    if dismiss {
                        self.updater.dismiss_banner();
                    }
                    if open_details {
                        self.prefs.tab = preferences::SettingsTab::General;
                        self.page = Page::Settings;
                    }
                    if start_download {
                        self.updater.download_and_install();
                    }
                    if start_install && self.updater.install_ready() {
                        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                    }
                }

                if self.bridge_outdated && self.page != Page::Settings {
                    ui.add_space(6.0);
                    if ui
                        .small_button(
                            RichText::new(tr(
                                en,
                                "브리지 갱신 필요 → 설정",
                                "Bridge update needed → Settings",
                            ))
                            .color(CAUTION),
                        )
                        .clicked()
                    {
                        self.prefs.tab = preferences::SettingsTab::General;
                        self.page = Page::Settings;
                    }
                }

                // Bottom-anchored Metadata Ledger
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
                        ("Offline · Replay", CAUTION)
                    } else if advice.is_some_and(|a| a.explanation.is_some()) {
                        ("Live · RL + AI", GOLD)
                    } else if advice.is_some_and(|a| a.rl.as_ref().is_some_and(|r| r.coverage.is_supported())) {
                        ("Live · RL", POSITIVE)
                    } else if self.coach.has_fallback_advice() {
                        ("Live · AI", GOLD)
                    } else {
                        ("Live", MUTED)
                    };

                    bevel_box(
                        ui,
                        FrameTone::Iron,
                        SURFACE_ALT,
                        false,
                        Margin::symmetric(12, 12),
                        None,
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui_ledger_row(
                                ui,
                                tr(en, "엔진", "Engine"),
                                source,
                                if source == "—" { DIM } else { INK },
                            );
                            ui_ledger_row(ui, tr(en, "기준", "Scope"), filter, filter_color);
                            ui_ledger_row(
                                ui,
                                tr(en, "표본", "Sample"),
                                &sample,
                                if sample == "—" { DIM } else { MUTED },
                            );
                            ui_ledger_row(ui, tr(en, "모드", "Mode"), mode_text, mode_color);
                        },
                    );
                });
            });
    }
    fn live_page(&mut self, ui: &mut egui::Ui, en: bool) {
        let is_spirenet = self.coach.settings.rl_engine == crate::rl::RlEngineKind::SpireNet;
        let Some(state) = self.live.frame.as_deref() else {
            if live::show_waiting(ui, en) {
                self.page = Page::Settings;
            }
            if is_spirenet {
                ui.add_space(12.0);
                show_spirenet_log_panel(ui, &mut self.coach, en, 220.0);
            }
            return;
        };
        let run = &state["run"];
        let screen = state["screen"].as_str().unwrap_or("");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                RichText::new(theme::screen_name(screen, en))
                    .font(bold_font(22.0))
                    .color(INK),
            );
            ui.add_space(8.0);
            if let Some(name) = run["character"].as_str() {
                let id = name.trim_start_matches("CHARACTER.");
                if let Some(texture) = self.art.get(&format!("emblem:{id}")) {
                    ui.image((texture.id(), egui::vec2(22., 22.)));
                }
                ui.label(RichText::new(id).font(bold_font(14.0)).color(GOLD));
            }
            if let (Some(act), Some(floor)) = (run["act"].as_i64(), run["floor"].as_i64()) {
                ui.label(RichText::new("·").color(DIM));
                ui.label(
                    RichText::new(if en {
                        format!("Act {act} · F{floor}")
                    } else {
                        format!("{act}막 {floor}층")
                    })
                    .size(13.5)
                    .color(MUTED),
                );
            }
            if let Some(hp) = run["hp"].as_i64() {
                ui.label(RichText::new("·").color(DIM));
                if let Some(tex) = self.art.get("ui:heart") {
                    ui.image((tex.id(), egui::vec2(16., 16.)));
                }
                let hp_str = match run["maxHp"].as_i64() {
                    Some(max_hp) => format!("{hp}/{max_hp}"),
                    None => format!("{hp}"),
                };
                ui.label(RichText::new(hp_str).size(13.5).color(INK));
            }
            if let Some(gold) = run["gold"].as_i64() {
                ui.label(RichText::new("·").color(DIM));
                if let Some(tex) = self.art.get("ui:gold") {
                    ui.image((tex.id(), egui::vec2(16., 16.)));
                }
                ui.label(RichText::new(format!("{gold}G")).size(13.5).color(GOLD));
            }
            if let Some(version) = state["gameVersion"].as_str() {
                ui.label(RichText::new("·").color(DIM));
                ui.label(RichText::new(version).size(12.5).color(DIM));
            }
            if is_spirenet {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let count = self.coach.spirenet_logs.len();
                    let label = if en {
                        format!("SpireNet Logs ({count})")
                    } else {
                        format!("SpireNet 로그 ({count})")
                    };
                    if style_kit::ui_tab_button(ui, &label, self.show_spirenet_logs).clicked() {
                        self.show_spirenet_logs = !self.show_spirenet_logs;
                    }
                });
            }
        });
        ui.add_space(4.0);
        ui_divider(ui, FrameTone::Iron);
        ui.add_space(8.0);
        if is_spirenet && self.show_spirenet_logs {
            show_spirenet_log_panel(ui, &mut self.coach, en, 200.0);
            ui.add_space(8.0);
        }
        use crate::coach::LiveState;
        let is_decision = matches!(
            screen,
            "combat"
                | "reward"
                | "shop"
                | "map"
                | "event"
                | "ancient"
                | "rest"
                | "upgrade"
                | "selection"
                | "relic"
                | "treasure"
                | "potion_swap"
        ) && state["options"]
            .as_array()
            .is_some_and(|o| !o.is_empty());

        if is_decision {
            let is_combat = screen == "combat";
            let in_combat = crate::coach::in_combat(state);
            let is_multiplayer = crate::coach::is_multiplayer(state);
            let rl_enabled = self.coach.settings.rl_enabled;
            let rl_active = self.coach.settings.rl_active_for(is_combat);
            let coop_auto_ai_enabled = self.coach.settings.coop_auto_ai;
            let coop_auto_ai_active = self
                .coach
                .settings
                .coop_auto_ai_active(is_multiplayer, in_combat)
                && self.coach.has_ai_explainer();
            let rl_summary = self.coach.advice.as_ref().and_then(|a| a.rl.as_ref()).map(|r| {
                (r.coverage.is_supported(), r.win_rate, r.latency_ms)
            });
            let rl_supported = rl_summary.is_some_and(|(ok, _, _)| ok);
            let has_fallback = self.coach.has_fallback_advice();
            ui.horizontal_wrapped(|ui| {
                if is_multiplayer && in_combat {
                    icons::show(ui, icons::UiIcon::CoopCrest, 15.0);
                    ui.label(
                        RichText::new(tr(
                            en,
                            "협동 전투 · 전투 AI 추천 미제공 (보상·상점·지도 등 비전투 화면에서 AI 추천 지원)",
                            "Co-op combat · Combat AI disabled (AI advice is available on non-combat screens)",
                        ))
                        .size(13.0)
                        .color(MUTED),
                    );
                    return;
                }
                if is_combat {
                    let toggle_label = if rl_active {
                        tr(en, "전투 AI 켬", "Combat AI On")
                    } else {
                        tr(en, "전투 AI 끔", "Combat AI Off")
                    };
                    if style_kit::ui_tab_button(ui, toggle_label, rl_active)
                        .on_hover_text(tr(
                            en,
                            "클릭해서 전투 AI 추천만 켜기/끄기 (보상·상점·지도 추천 유지)",
                            "Click to toggle combat AI recommendations only (keeps non-combat recs on)",
                        ))
                        .clicked()
                    {
                        let next = !rl_active;
                        match self.coach.set_combat_rl_enabled(next) {
                            Ok(()) => {
                                self.prefs.draft.combat_rl_enabled =
                                    self.coach.settings.combat_rl_enabled;
                                self.prefs.draft.rl_enabled = self.coach.settings.rl_enabled;
                            }
                            Err(e) => self.coach.status = e,
                        }
                    }
                } else {
                    let toggle_label = if rl_enabled {
                        tr(en, "AI 추천 켬", "AI Recs On")
                    } else {
                        tr(en, "AI 추천 끔", "AI Recs Off")
                    };
                    if style_kit::ui_tab_button(ui, toggle_label, rl_enabled)
                        .on_hover_text(tr(
                            en,
                            "클릭해서 로컬 RL 추천 켜기/끄기",
                            "Click to toggle AI recommendations on/off",
                        ))
                        .clicked()
                    {
                        let next = !rl_enabled;
                        match self.coach.set_rl_enabled(next) {
                            Ok(()) => self.prefs.draft.rl_enabled = next,
                            Err(e) => self.coach.status = e,
                        }
                    }
                }
                if !rl_active {
                    ui.add_space(4.0);
                    let off_msg = if is_combat && rl_enabled {
                        tr(
                            en,
                            "전투 AI 추천이 꺼져 있음 (비전투 추천 유지)",
                            "Combat AI recommendations are off (non-combat stays on)",
                        )
                    } else {
                        tr(
                            en,
                            "AI 추천이 꺼져 있음",
                            "AI recommendations are off",
                        )
                    };
                    ui.label(RichText::new(off_msg).size(13.0).color(MUTED));
                    return;
                }
                ui.add_space(4.0);
                // RL / Co-op AI engine status chip
                if let Some((supported, win_rate, latency_ms)) = rl_summary {
                    if supported {
                        let wr_part = win_rate
                            .map(|w| format!(" · WR {w:.1}%"))
                            .unwrap_or_default();
                        let label = format!("RL {latency_ms}ms{wr_part}");
                        ui.label(RichText::new(label).font(bold_font(12.5)).color(POSITIVE));
                    } else if coop_auto_ai_active {
                        ui.label(
                            RichText::new(tr(en, "협동 · 자동 AI", "Co-op · Auto AI"))
                                .font(bold_font(12.5))
                                .color(POSITIVE),
                        );
                    } else {
                        ui.label(
                            RichText::new(tr(
                                en,
                                if is_multiplayer { "협동 · RL 미지원" } else { "RL 미지원" },
                                if is_multiplayer { "Co-op · No RL" } else { "RL unsupported" },
                            ))
                            .font(bold_font(12.5))
                            .color(CAUTION),
                        );
                    }
                    ui.add_space(4.0);
                }

                if is_multiplayer && !in_combat && self.coach.has_ai_explainer() {
                    let auto_label = if coop_auto_ai_enabled {
                        tr(en, "비전투 자동 AI 켬", "Co-op Auto AI On")
                    } else {
                        tr(en, "비전투 자동 AI 끔", "Co-op Auto AI Off")
                    };
                    if style_kit::ui_tab_button(ui, auto_label, coop_auto_ai_enabled)
                        .on_hover_text(tr(
                            en,
                            "멀티플레이 비전투 화면(보상·상점·지도·이벤트·휴식)에서 AI 추천 자동 실행 (전투 제외)",
                            "Auto-run AI recommendations on co-op non-combat screens (excludes combat)",
                        ))
                        .clicked()
                    {
                        let next = !coop_auto_ai_enabled;
                        match self.coach.set_coop_auto_ai(next) {
                            Ok(()) => self.prefs.draft.coop_auto_ai = next,
                            Err(e) => self.coach.status = e,
                        }
                    }
                    ui.add_space(4.0);
                }

                // Unified manual AI explanation / fallback button
                match &self.coach.live_state {
                    LiveState::Waiting => {
                        ui.spinner();
                        ui.label(tr(
                            en,
                            if rl_supported {
                                "AI 설명 생성 중…"
                            } else {
                                "AI 추천 생성 중…"
                            },
                            if rl_supported {
                                "Generating AI explanation…"
                            } else {
                                "Generating AI advice…"
                            },
                        ));
                        if let Some(tex) = icons::texture(ui.ctx(), icons::UiIcon::CloseX) {
                            if ui
                                .add(egui::Button::image_and_text(
                                    (tex.id(), egui::vec2(13., 13.)),
                                    tr(en, "취소", "Cancel"),
                                ))
                                .clicked()
                            {
                                self.coach.cancel_explain();
                            }
                        } else if ui.button(tr(en, "취소", "Cancel")).clicked() {
                            self.coach.cancel_explain();
                        }
                    }
                    LiveState::Failed(error) => {
                        ui.colored_label(
                            CAUTION,
                            format!(
                                "{} · {error}",
                                tr(
                                    en,
                                    if rl_supported { "AI 설명 실패" } else { "AI 추천 실패" },
                                    "AI request failed",
                                )
                            ),
                        );
                        if ui.button(tr(en, "다시 시도", "Retry")).clicked() {
                            self.coach.request_explain();
                        }
                    }
                    LiveState::Idle => {
                        if self.coach.has_ai_explainer() {
                            let has_exp = self
                                .coach
                                .advice
                                .as_ref()
                                .is_some_and(|a| a.explanation.is_some());
                            let btn_label = if !rl_supported {
                                if has_fallback {
                                    tr(en, "AI 다시 추천", "Re-ask AI")
                                } else {
                                    tr(en, "AI 직접 추천", "Ask AI")
                                }
                            } else if has_exp {
                                tr(en, "AI 설명 다시 받기", "Re-explain")
                            } else {
                                tr(en, "AI 설명", "Explain with AI")
                            };
                            if let Some(tex) = icons::texture(ui.ctx(), icons::UiIcon::AiStrategist)
                            {
                                if ui
                                    .add(egui::Button::image_and_text(
                                        (tex.id(), egui::vec2(15., 15.)),
                                        btn_label,
                                    ))
                                    .clicked()
                                {
                                    self.coach.request_explain();
                                }
                            } else if ui.button(btn_label).clicked() {
                                self.coach.request_explain();
                            }
                        } else if ui
                            .button(tr(en, "AI 설명 설정", "Setup AI Explanation"))
                            .clicked()
                        {
                            self.prefs.tab = preferences::SettingsTab::AiProfiles;
                            self.page = Page::Settings;
                        }
                    }
                }
            });
            ui.add_space(6.0);

            if self.coach.spireadvisor_conflict {
                ui.colored_label(
                    CAUTION,
                    tr(
                        en,
                        "⚠ SpireAdvisor 모드가 동시에 로드됨 — 중복 오버레이 방지를 위해 한쪽만 켜두세요.",
                        "⚠ SpireAdvisor mod is also loaded — keep only one active to avoid duplicate overlays.",
                    ),
                );
                ui.add_space(4.0);
            }

            // Live RL engine status, win-rate strip & collapsible detailed metrics
            if let Some(rl) = self.coach.advice.as_ref().and_then(|a| a.rl.as_ref()) {
                if rl.coverage.is_supported() {
                    let has_metrics = rl.win_rate.is_some()
                        || rl.state_value.is_some()
                        || rl.expected_hp.is_some()
                        || rl.entropy_norm.is_some()
                        || !rl.candidates.is_empty();
                    if has_metrics {
                        bevel_box(
                            ui,
                            if rl.is_close_call { FrameTone::Gold } else { FrameTone::Iron },
                            SURFACE_ALT,
                            false,
                            Margin::symmetric(14, 9),
                            None,
                            |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let engine_lbl = if !rl.model_label.is_empty() {
                                        rl.model_label.as_str()
                                    } else {
                                        rl.engine_kind.label(en)
                                    };
                                    ui.label(RichText::new(engine_lbl).size(12.5).color(MUTED));
                                    if let Some(wr) = rl.win_rate {
                                        let wr_color = if wr >= 70.0 {
                                            POSITIVE
                                        } else if wr >= 45.0 {
                                            GOLD
                                        } else {
                                            CAUTION
                                        };
                                        let mut wr_text = format!("P(Win) {wr:.1}%");
                                        if let Some(d) = rl.win_rate_delta.filter(|d| d.abs() >= 0.05) {
                                            wr_text.push_str(&format!(" ({d:+.1}%)"));
                                        }
                                        ui.label(
                                            RichText::new(wr_text)
                                                .font(bold_font(13.5))
                                                .color(wr_color),
                                        );
                                    }
                                    if let Some(v) = rl.state_value {
                                        ui.label(
                                            RichText::new(format!("V {v:.2}"))
                                                .size(12.5)
                                                .color(INK),
                                        );
                                    }
                                    if let Some(hp) = rl.expected_hp {
                                        ui.label(
                                            RichText::new(format!(
                                                "{} {hp:.0}",
                                                tr(en, "전투 후 HP", "Post-HP")
                                            ))
                                            .size(12.5)
                                            .color(INK),
                                        );
                                    }
                                    if let Some(ent) = rl.entropy_norm {
                                        ui.label(
                                            RichText::new(format!(
                                                "{} {:.0}%",
                                                tr(en, "엔트로피", "Entropy"),
                                                ent * 100.0
                                            ))
                                            .size(12.5)
                                            .color(MUTED),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(format!("{}ms", rl.latency_ms))
                                            .size(12.0)
                                            .color(DIM),
                                    );
                                    if rl.is_close_call {
                                        ui.label(
                                            RichText::new(tr(
                                                en,
                                                "⚡ 접전 분기점",
                                                "⚡ Close call",
                                            ))
                                            .font(bold_font(12.5))
                                            .color(GOLD),
                                        );
                                    }
                                    let detail_open =
                                        self.detail ^ self.coach.settings.show_detailed_metrics;
                                    let toggle_text = if detail_open {
                                        tr(en, "메트릭 접기", "Hide metrics")
                                    } else {
                                        tr(en, "상세 메트릭", "Detailed metrics")
                                    };
                                    if ui.small_button(toggle_text).clicked() {
                                        self.detail = !self.detail;
                                    }
                                });

                                let detail_open =
                                    self.detail ^ self.coach.settings.show_detailed_metrics;
                                if detail_open && !rl.candidates.is_empty() {
                                    ui.add_space(6.0);
                                    ui.separator();
                                    ui.add_space(4.0);
                                    for (idx, c) in rl.candidates.iter().take(6).enumerate() {
                                        ui.horizontal(|ui| {
                                            let rank_color = if c.is_best { GOLD } else { MUTED };
                                            ui.label(
                                                RichText::new(format!("#{}", idx + 1))
                                                    .font(bold_font(12.0))
                                                    .color(rank_color),
                                            );
                                            ui.label(
                                                RichText::new(&c.label)
                                                    .size(12.5)
                                                    .color(if c.banned { DIM } else { INK }),
                                            );
                                            ui.label(
                                                RichText::new(format!("{:.1}%", c.prob * 100.0))
                                                    .size(12.5)
                                                    .color(if c.is_best { POSITIVE } else { MUTED }),
                                            );
                                            if let Some(dl) = c.delta_logit {
                                                ui.label(
                                                    RichText::new(format!("Δlogit {dl:+.2}"))
                                                        .size(12.0)
                                                        .color(DIM),
                                                );
                                            }
                                            if let Some(dwr) = c.delta_wr {
                                                ui.label(
                                                    RichText::new(format!("ΔWR {dwr:+.1}%p"))
                                                        .size(12.0)
                                                        .color(DIM),
                                                );
                                            }
                                            if c.banned {
                                                ui.colored_label(
                                                    CAUTION,
                                                    tr(en, "[차단]", "[Banned]"),
                                                );
                                            }
                                        });
                                    }
                                }
                            },
                        );
                        ui.add_space(6.0);
                    }
                }
            }

            // Render manual AI explanation card when present
            if let Some(exp) = self
                .coach
                .advice
                .as_ref()
                .and_then(|a| a.explanation.as_ref())
            {
                bevel_box(
                    ui,
                    FrameTone::Gold,
                    SURFACE_ALT,
                    false,
                    Margin::symmetric(16, 12),
                    Some(tr(en, "AI 설명", "AI explanation")),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if !exp.headline.is_empty() {
                            ui.label(
                                RichText::new(&exp.headline)
                                    .font(bold_font(15.5))
                                    .color(GOLD),
                            );
                        }
                        if !exp.summary.is_empty() {
                            ui.label(RichText::new(&exp.summary).size(14.0).color(INK));
                        }
                        if !exp.alternative_note.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "{}: {}",
                                    tr(en, "차선책 비교", "Alternative"),
                                    exp.alternative_note
                                ))
                                .size(13.0)
                                .color(MUTED),
                            );
                        }
                        if !exp.caveat.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "{}: {}",
                                    tr(en, "주의", "Caveat"),
                                    exp.caveat
                                ))
                                .size(13.0)
                                .color(CAUTION),
                            );
                        }
                        if !exp.model.is_empty() {
                            ui.label(RichText::new(&exp.model).size(12.0).color(DIM));
                        }
                    },
                );
                ui.add_space(8.0);
            }
        }
        if screen == "reward" {
            self.rendered_reward_options = reward::show(
                ui,
                state,
                self.coach.advice.as_ref(),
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
}

impl eframe::App for Desktop {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.frames += 1;
        self.tick(ctx);
        if ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Comma,
            ))
        }) {
            self.page = Page::Settings;
            self.prefs.clear_notices();
        }
        let en = self.coach.settings.language == "en";
        self.sidebar(ctx, en);
        let mut request_exit = false;
        if self.page == Page::Settings {
            egui::TopBottomPanel::top("settings_header")
                .frame(
                    Frame::new()
                        .fill(BG)
                        .inner_margin(Margin {
                            left: 24,
                            right: 24,
                            top: 20,
                            bottom: 8,
                        }),
                )
                .show_separator_line(false)
                .show(ctx, |ui| {
                    self.prefs.settings_header(ui, en);
                });

            let show_footer = self.prefs.has_unsaved_changes(&self.coach)
                || !self.prefs.notice.is_empty()
                || !self.controls.warnings.is_empty()
                || (self.prefs.tab != preferences::SettingsTab::AiProfiles
                    && !self.coach.status.is_empty());
            if show_footer {
                egui::TopBottomPanel::bottom("settings_footer")
                    .frame(
                        Frame::new()
                            .fill(SIDEBAR)
                            .inner_margin(Margin::symmetric(24, 10))
                            .stroke(egui::Stroke::new(1.0_f32, theme::OUTLINE)),
                    )
                    .show_separator_line(false)
                    .show(ctx, |ui| {
                        self.prefs.settings_footer(
                            ui,
                            &mut self.coach,
                            &self.controls.warnings,
                            en,
                        );
                    });
            }

            egui::CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(BG)
                        .inner_margin(Margin {
                            left: 24,
                            right: 16,
                            top: 8,
                            bottom: 20,
                        }),
                )
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("settings-body", self.prefs.tab as u8))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.prefs.settings_body(
                                ui,
                                &mut self.coach,
                                &mut self.updater,
                                &mut self.bridge_outdated,
                                &mut request_exit,
                                en,
                            );
                        });
                });
        } else {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(BG).inner_margin(24))
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("work-area", self.page as u8))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.live_page(ui, en);
                            if !self.prefs.notice.is_empty() {
                                ui.separator();
                                ui.colored_label(GOLD, &self.prefs.notice);
                            }
                            if !self.coach.status.is_empty() {
                                ui.colored_label(MUTED, &self.coach.status);
                            }
                        });
                });
        }
        if request_exit {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
        if !self.replay && !self.smoke {
            let display_settings = self
                .hud_client
                .display_settings(&self.coach.settings, self.coach.spirenet_reset_flags());
            let reply = self.live.frame.as_deref().filter(|f| hud::integrated(f)).map(|frame| {
                self.hud_client.reply_with_context(
                    frame,
                    &self.coach.settings,
                    &self.coach.live_state,
                    self.coach.advice.as_ref(),
                    self.hidden_revision == Some(self.coach.scene_revision()),
                    self.selected_route.as_deref(),
                    self.coach.has_ai_explainer(),
                )
            });
            self.watch.push_outgoing(display_settings, reply);
        }
        if self.smoke {
            let waited = self.started.elapsed();
            if (self.frames >= 3
                && waited > Duration::from_millis(400)
                && (!self.replay || self.rendered_reward_options > 0))
                || waited > Duration::from_secs(8)
            {
                if let Some(path) = std::env::var_os("SPIREPILOT_SMOKE_REPORT")
                    .or_else(|| std::env::var_os("SPIRESMITH_SMOKE_REPORT"))
                {
                    let korean_font = ctx
                        .fonts(|f| f.has_glyphs(&egui::FontId::proportional(14.), "게임설정추천"));
                    let report = serde_json::json!({"frames": self.frames,
                        "bridge": self.live.status, "koreanFont": korean_font,
                        "screen": self.live.frame.as_ref().map(|v| &v["screen"]),
                        "renderedOptions": self.rendered_reward_options,
                        "recommendation": self.coach.advice.as_ref().and_then(|a| a.explanation.as_ref()).map(|e| &e.summary)});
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

pub(crate) fn show_spirenet_log_panel(
    ui: &mut egui::Ui,
    coach: &mut Coach,
    en: bool,
    max_height: f32,
) {
    style_kit::section_box(
        ui,
        tr(en, "SpireNet 서버 · 추론 로그", "SpireNet Server & Inference Logs"),
        FrameTone::Iron,
        |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let count = coach.spirenet_logs.len();
            let raw_path = coach.spirenet_log_path.display().to_string();
            let display_path = std::env::var("HOME")
                .ok()
                .filter(|h| !h.is_empty())
                .and_then(|h| raw_path.strip_prefix(&h).map(|rest| format!("~{rest}")))
                .unwrap_or(raw_path);
            ui.label(
                RichText::new(if en {
                    format!("{count} line(s) · {display_path}")
                } else {
                    format!("{count}줄 · {display_path}")
                })
                .size(11.5)
                .color(DIM),
            );
            ui.horizontal_wrapped(|ui| {
                if style_kit::ui_button(
                    ui,
                    tr(en, "복사", "Copy"),
                    FrameTone::Iron,
                    !coach.spirenet_logs.is_empty(),
                )
                .clicked()
                {
                    let all = coach
                        .spirenet_logs
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.ctx().copy_text(all);
                }
                if style_kit::ui_button(
                    ui,
                    tr(en, "지우기", "Clear"),
                    FrameTone::Iron,
                    !coach.spirenet_logs.is_empty(),
                )
                .clicked()
                {
                    coach.clear_spirenet_logs();
                }
                if style_kit::ui_button(
                    ui,
                    tr(en, "로그 파일 열기", "Open log file"),
                    FrameTone::Iron,
                    coach.spirenet_log_path.is_file(),
                )
                .clicked()
                {
                    let _ = open_local_path(&coach.spirenet_log_path);
                }
            });

            Frame::new()
                .fill(SIDEBAR)
                .stroke(egui::Stroke::new(1.0_f32, theme::OUTLINE))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("spirenet-log-scroll")
                        .max_height(max_height)
                        .stick_to_bottom(true)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if coach.spirenet_logs.is_empty() {
                                ui.label(theme::body_text(
                                    tr(
                                        en,
                                        "아직 수집된 SpireNet 로그가 없습니다. 서버가 시작되거나 게임에서 추론이 실행되면 실시간으로 표시됩니다.",
                                        "No SpireNet logs captured yet. Server startup and per-decision inference timings will appear here live.",
                                    ),
                                    12.0,
                                    DIM,
                                ));
                            } else {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                for line in &coach.spirenet_logs {
                                    let color = if line.contains("ERROR")
                                        || line.contains("WARNING")
                                        || line.contains("failed")
                                        || line.contains("FAIL")
                                    {
                                        CAUTION
                                    } else if line.starts_with("[infer]") {
                                        GOLD
                                    } else if line.contains("READY") || line.contains("loaded ") {
                                        POSITIVE
                                    } else {
                                        MUTED
                                    };
                                    ui.label(
                                        RichText::new(line)
                                            .font(egui::FontId::monospace(11.5))
                                            .color(color),
                                    );
                                }
                            }
                        });
                });
        },
    );
}

fn open_local_path(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]).arg(path);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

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
    coach::{Coach, LiveState},
    platform::{
        bridge::{live_snapshot_path, BridgeFeed, IpcServer},
        updater::{self, AppUpdater, UpdateState},
    },
    protocol::hud,
};
use art_cache::ArtCache;
use controls::{Command, Controls};
use eframe::egui::{
    self, Align, Frame, Layout, Margin, RichText, Stroke, ViewportBuilder, ViewportCommand,
    ViewportId,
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
    bevel_box, ui_divider, ui_header_button, ui_ledger_row, ui_nav_item_icon, ui_status_toggle,
    ui_visor_emblem, FrameTone, NavIcon,
};
use theme::{
    bold_font, mono_font, tr, BG, CAUTION, DIM, GOLD, HAIRLINE, INK, MUTED, POSITIVE, SIDEBAR,
    SURFACE,
};

pub fn run(replay_file: Option<std::path::PathBuf>) -> eframe::Result<()> {
    let viewport = ViewportBuilder::default()
        .with_title("Spire Visor")
        .with_inner_size([1160., 680.])
        .with_min_inner_size([780., 540.]);
    #[cfg(not(target_os = "macos"))]
    let viewport = viewport.with_icon(theme::icon());
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "Spire Visor",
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
    combat_hand_tab: bool,
    combat_metrics_detail: bool,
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
            || std::env::var_os("SPIRE_VISOR_REPLAY_FILE")
                .or_else(|| std::env::var_os("SPIREPILOT_REPLAY_FILE"))
                .or_else(|| std::env::var_os("SPIRESMITH_REPLAY_FILE"))
                .is_some();
        let smoke = std::env::var_os("SPIRE_VISOR_SMOKE")
            .or_else(|| std::env::var_os("SPIREPILOT_SMOKE"))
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
        let mut prefs = Preferences::new(&coach.settings);
        let controls = Controls::new(ctx, coach.settings.language == "en", smoke);
        let combat_metrics_detail = coach.settings.show_detailed_metrics;
        let mut page = Page::Live;
        if let Ok(initial) = std::env::var("SPIRE_VISOR_INITIAL_PAGE") {
            match initial.as_str() {
                "settings:general" => {
                    page = Page::Settings;
                    prefs.tab = preferences::SettingsTab::General;
                }
                "settings:codex" => {
                    page = Page::Settings;
                    prefs.tab = preferences::SettingsTab::CardTiers;
                }
                "settings:ai" => {
                    page = Page::Settings;
                    prefs.tab = preferences::SettingsTab::AiProfiles;
                }
                _ => {}
            }
        }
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
            page,
            selected_route: None,
            expanded_offer: None,
            hidden_revision: None,
            detail: false,
            combat_hand_tab: false,
            combat_metrics_detail,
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
            if let Some(pkt) = pending_obs.take() {
                self.coach.stage_spirenet_obs(pkt);
            }
            match (&live.frame, &self.live.frame) {
                (Some(frame), Some(old)) if Arc::ptr_eq(frame, old) => {}
                (Some(frame), _) => self.coach.update(frame),
                (None, _) => self.coach.clear(),
            }
            self.coach.ensure_spirenet_evaluated();
            if previous_scene != self.coach.scene_revision() {
                self.selected_route = None;
                self.expanded_offer = None;
                self.combat_hand_tab = false;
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
            self.coach.prepare_for_exit();
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        } else if self.updater.is_installing() {
            self.coach.prepare_for_exit();
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
            if self.updater.installing_timed_out(Duration::from_millis(2500)) {
                std::process::exit(0);
            }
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
        let top_inset: i8 = if cfg!(target_os = "macos") { 38 } else { 20 };
        egui::SidePanel::left("navigation")
            .exact_width(240.)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin {
                left: 18,
                right: 18,
                top: top_inset,
                bottom: 20,
            }))
            .show(ctx, |ui| {
                // Draw subtle right hairline along the sidebar edge
                let panel_rect = ui.max_rect().expand2(egui::vec2(18.0, 40.0));
                ui.painter().line_segment(
                    [
                        egui::pos2(panel_rect.right(), panel_rect.top()),
                        egui::pos2(panel_rect.right(), panel_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, HAIRLINE),
                );

                // Allow dragging the window from the frameless top titlebar area on macOS
                #[cfg(target_os = "macos")]
                {
                    let drag_rect = egui::Rect::from_min_size(
                        egui::pos2(panel_rect.left() + 80.0, panel_rect.top()),
                        egui::vec2(panel_rect.width() - 80.0, 32.0),
                    );
                    if ui
                        .interact(drag_rect, ui.id().with("sidebar_drag"), egui::Sense::drag())
                        .drag_started()
                    {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                }
                // Brand header matching mockup
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui_visor_emblem(ui, 28.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new("Spire Visor")
                                .font(bold_font(16.0))
                                .color(INK),
                        );
                        ui.label(
                            RichText::new(format!("v{}", updater::current_version()))
                                .font(mono_font(11.0))
                                .color(DIM),
                        );
                    });
                });
                ui.add_space(10.0);
                ui_divider(ui, FrameTone::Iron);
                ui.add_space(10.0);

                // Navigation rows with crisp vector icons
                ui.spacing_mut().item_spacing.y = 4.0;
                if ui_nav_item_icon(
                    ui,
                    tr(en, "실시간 판단", "Live"),
                    NavIcon::Live,
                    self.page == Page::Live,
                )
                .clicked()
                {
                    self.page = Page::Live;
                    self.prefs.clear_notices();
                }
                if ui_nav_item_icon(
                    ui,
                    tr(en, "설정", "Settings"),
                    NavIcon::Settings,
                    self.page == Page::Settings,
                )
                .clicked()
                {
                    self.page = Page::Settings;
                    self.prefs.clear_notices();
                }

                // Optional Update Banner or Bridge Status Card
                if self.updater.banner_visible() {
                    ui.add_space(14.0);
                    let mut start_download = false;
                    let mut start_install = false;
                    let mut retry_check = false;
                    let mut open_details = false;
                    let mut dismiss = false;
                    let banner_tone = if matches!(self.updater.state, UpdateState::Error(_)) {
                        FrameTone::Crimson
                    } else {
                        FrameTone::Gold
                    };
                    bevel_box(
                        ui,
                        banner_tone,
                        SURFACE,
                        false,
                        Margin::symmetric(12, 10),
                        None,
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            match &self.updater.state {
                                UpdateState::Available(info) => {
                                    // Brand header matching mockup
                ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(if en {
                                                format!("Update {}", info.tag)
                                            } else {
                                                format!("새 버전 {}", info.tag)
                                            })
                                            .font(bold_font(12.5))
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
                                            tr(en, "업데이트", "Update"),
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
                                        .size(12.0)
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
                                            format!("{} ready", info.tag)
                                        } else {
                                            format!("{} 설치 준비됨", info.tag)
                                        })
                                        .font(bold_font(12.0))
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
                                    // Brand header matching mockup
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            RichText::new(if en {
                                                format!("Installing v{version}…")
                                            } else {
                                                format!("v{version} 설치 중…")
                                            })
                                            .size(12.0)
                                            .color(GOLD),
                                        );
                                    });
                                }
                                UpdateState::Error(err) => {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(tr(en, "업데이트 실패", "Update failed"))
                                                .font(bold_font(12.5))
                                                .color(CAUTION),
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
                                    ui.label(theme::body_text(err, 11.5, MUTED));
                                    ui.horizontal_wrapped(|ui| {
                                        if style_kit::ui_button(
                                            ui,
                                            tr(en, "다시 시도", "Retry"),
                                            FrameTone::Iron,
                                            true,
                                        )
                                        .clicked()
                                        {
                                            retry_check = true;
                                        }
                                        if ui.small_button(tr(en, "상세", "Details")).clicked() {
                                            open_details = true;
                                        }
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
                    if retry_check {
                        self.updater.check(false);
                    }
                    if start_download && self.updater.download_and_install() {
                        self.coach.prepare_for_exit();
                        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                    }
                    if start_install && self.updater.install_ready() {
                        self.coach.prepare_for_exit();
                        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                    }
                } else if self.bridge_outdated && self.page != Page::Settings {
                    ui.add_space(14.0);
                    bevel_box(
                        ui,
                        FrameTone::Gold,
                        SURFACE,
                        false,
                        Margin::symmetric(12, 10),
                        None,
                        |ui| {
                            ui.label(
                                RichText::new(tr(en, "브리지 갱신 필요", "Bridge update needed"))
                                    .font(bold_font(12.0))
                                    .color(GOLD),
                            );
                            ui.add_space(4.0);
                            if style_kit::ui_button(
                                ui,
                                tr(en, "설정으로 이동", "Open Settings"),
                                FrameTone::Gold,
                                true,
                            )
                            .clicked()
                            {
                                self.prefs.tab = preferences::SettingsTab::General;
                                self.page = Page::Settings;
                            }
                        },
                    );
                } else if self.live.frame.is_none() && self.page == Page::Live {
                    ui.add_space(16.0);
                    bevel_box(
                        ui,
                        FrameTone::Gold,
                        SURFACE,
                        false,
                        Margin::symmetric(14, 10),
                        None,
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(
                                RichText::new(format!(
                                    "{} · v{}",
                                    tr(en, "브리지 준비됨", "Bridge ready"),
                                    updater::current_version()
                                ))
                                .font(bold_font(12.0))
                                .color(GOLD),
                            );
                            ui.label(
                                RichText::new(tr(
                                    en,
                                    "Steam 게임에 설치됨",
                                    "Installed in Steam game",
                                ))
                                .size(11.5)
                                .color(MUTED),
                            );
                            ui.label(
                                RichText::new(tr(en, "읽기 전용 · 안전 검증", "SHA-256 verified"))
                                    .font(mono_font(10.5))
                                    .color(POSITIVE),
                            );
                        },
                    );
                }

                // Bottom-anchored Connection & Metadata Footer (matching mockup cleanly)
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    let advice = self.coach.advice.as_ref();
                    let meta = advice.and_then(|a| a.meta.as_ref());
                    let rl = advice
                        .and_then(|a| a.rl.as_ref())
                        .filter(|r| r.coverage.is_supported());

                    let (mode_text, mode_color) = if self.replay {
                        ("Offline · Replay", CAUTION)
                    } else if advice.is_some_and(|a| a.explanation.is_some()) {
                        ("Live · RL + AI", GOLD)
                    } else if rl.is_some() {
                        ("Live · RL", POSITIVE)
                    } else if self.coach.has_fallback_advice() {
                        ("Live · AI", GOLD)
                    } else {
                        ("Live · RL", POSITIVE)
                    };

                    let scope = meta
                        .map(|m| m.applied_scope.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| self.coach.settings.codex_bracket.label(en));
                    let scope_col = if meta.is_some_and(|m| m.widened) {
                        CAUTION
                    } else {
                        MUTED
                    };

                    let engine_name = rl
                        .map(|r| r.engine_kind.label(en))
                        .or_else(|| advice.map(|a| a.source.as_str()).filter(|s| !s.is_empty()))
                        .unwrap_or_else(|| self.coach.settings.rl_engine.label(en));
                    let short_engine = if engine_name.contains("Spire Mentor") {
                        "Spire Mentor"
                    } else if engine_name.contains("SpireNet") {
                        "SpireNet v2.2"
                    } else {
                        engine_name
                    };

                    let latency_str = rl.map(|r| format!("{} ms", r.latency_ms));
                    let sample_str = meta
                        .map(|m| m.sample_note.as_str())
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            s.strip_prefix("n=")
                                .map(|n| format!("{n} runs"))
                                .unwrap_or_else(|| s.to_owned())
                        });

                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui_ledger_row(ui, tr(en, "모드", "Mode"), mode_text, mode_color);
                    if let Some(ref s) = sample_str {
                        ui_ledger_row(ui, tr(en, "표본", "Sample"), s, MUTED);
                    }
                    ui_ledger_row(ui, tr(en, "기준", "Scope"), scope, scope_col);
                    if let Some(ref lat) = latency_str {
                        ui_ledger_row(ui, tr(en, "지연", "Latency"), lat, GOLD);
                    }
                    ui_ledger_row(ui, tr(en, "엔진", "Engine"), short_engine, MUTED);
                    ui.add_space(6.0);

                    // Sub-line: Act · Floor · GameVersion or IPC status
                    let sub_line = self
                        .live
                        .frame
                        .as_deref()
                        .map(|f| {
                            let mut parts = Vec::new();
                            if let Some(act) = f["run"]["act"].as_i64() {
                                parts.push(if en {
                                    format!("Act {act}")
                                } else {
                                    format!("{act}막")
                                });
                            }
                            if let Some(floor) = f["run"]["floor"].as_i64() {
                                parts.push(if en {
                                    format!("Floor {floor}")
                                } else {
                                    format!("{floor}층")
                                });
                            }
                            if let Some(ver) = f["gameVersion"].as_str() {
                                parts.push(ver.to_owned());
                            }
                            parts.join(" · ")
                        })
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| {
                            tr(en, "IPC 대기 · localhost", "IPC listening · localhost").to_owned()
                        });
                    // Brand header matching mockup
                ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        ui.label(
                            RichText::new(&sub_line)
                                .font(theme::smart_font(&sub_line, 11.0))
                                .color(DIM),
                        );
                    });

                    // Connection indicator row
                    let is_coop = self
                        .live
                        .frame
                        .as_deref()
                        .is_some_and(crate::coach::is_multiplayer);
                    let players = self
                        .live
                        .frame
                        .as_deref()
                        .and_then(|f| f["run"]["players"].as_i64())
                        .unwrap_or(1);
                    let (dot_color, status_text) = match self.live.status.as_str() {
                        "Connected" if is_coop => (
                            POSITIVE,
                            if en {
                                format!("Co-op · {players} players")
                            } else {
                                format!("협동전 · {players}인")
                            },
                        ),
                        "Connected" => (
                            POSITIVE,
                            tr(en, "브리지 연결됨", "Bridge connected").to_owned(),
                        ),
                        "Replay" => (CAUTION, tr(en, "기록 재생 중", "Replay").to_owned()),
                        "Game disconnected" => {
                            (DIM, tr(en, "게임 연결 끊김", "Disconnected").to_owned())
                        }
                        "" | "Waiting for game" => {
                            (DIM, tr(en, "게임 대기 중", "Waiting for game").to_owned())
                        }
                        other => (MUTED, other.to_owned()),
                    };
                    // Brand header matching mockup
                ui.horizontal(|ui| {
                        let (dot, _) =
                            ui.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 3.5, dot_color);
                        ui.label(
                            RichText::new(status_text)
                                .font(bold_font(12.5))
                                .color(if self.live.frame.is_some() {
                                    INK
                                } else {
                                    MUTED
                                }),
                        );
                    });

                    ui.add_space(4.0);
                    ui_divider(ui, FrameTone::Iron);
                });
            });
    }

    fn live_header(&mut self, ui: &mut egui::Ui, en: bool) {
        let is_spirenet = self.coach.settings.rl_engine == crate::rl::RlEngineKind::SpireNet;
        let state_arc = self.live.frame.clone();
        let Some(state) = state_arc.as_deref() else {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(en, "실시간 세션", "Live Session"))
                        .font(bold_font(19.0))
                        .color(INK),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(tr(
                        en,
                        "대기 중 · Slay the Spire 2 실행을 기다리는 중",
                        "Idle · waiting for Slay the Spire 2",
                    ))
                    .size(12.5)
                    .color(DIM),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui_header_button(ui, tr(en, "설정", "Settings"), true).clicked() {
                        self.page = Page::Settings;
                    }
                    if is_spirenet {
                        let count = self.coach.spirenet_logs.len();
                        let label = if en {
                            format!("SpireNet Logs ({count})")
                        } else {
                            format!("SpireNet 로그 ({count})")
                        };
                        if ui_header_button(ui, &label, self.show_spirenet_logs).clicked() {
                            self.show_spirenet_logs = !self.show_spirenet_logs;
                        }
                    }
                });
            });
            return;
        };

        let run = &state["run"];
        let screen = state["screen"].as_str().unwrap_or("");
        let is_combat = screen == "combat";
        let in_combat = crate::coach::in_combat(state);
        let is_multiplayer = crate::coach::is_multiplayer(state);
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
        ) && state["options"].as_array().is_some_and(|o| !o.is_empty());

        let title = if is_combat {
            if let Some(turn) = run["turn"].as_i64() {
                if en {
                    format!("Combat · Turn {turn}")
                } else {
                    format!("전투 · {turn}턴")
                }
            } else {
                theme::screen_name(screen, en).to_owned()
            }
        } else {
            theme::screen_name(screen, en).to_owned()
        };

        let mut meta_parts = Vec::new();
        if let Some(name) = run["character"].as_str() {
            meta_parts.push(name.trim_start_matches("CHARACTER.").to_owned());
        }
        if !is_combat {
            if let (Some(act), Some(floor)) = (run["act"].as_i64(), run["floor"].as_i64()) {
                meta_parts.push(if en {
                    format!("Act {act} F{floor}")
                } else {
                    format!("{act}막 {floor}층")
                });
            }
        }
        if let Some(hp) = run["hp"].as_i64() {
            match run["maxHp"].as_i64() {
                Some(max_hp) => meta_parts.push(format!("{hp}/{max_hp} HP")),
                None => meta_parts.push(format!("{hp} HP")),
            }
        }
        if is_combat {
            if let Some(e) = run["energy"].as_i64() {
                let me = run["maxEnergy"].as_i64().unwrap_or(3);
                meta_parts.push(format!("{e}/{me} {}", tr(en, "에너지", "Energy")));
            }
            if let Some(b) = run["block"].as_i64() {
                meta_parts.push(format!("{b} {}", tr(en, "방어도", "Block")));
            }
        }
        if let Some(gold) = run["gold"].as_i64() {
            meta_parts.push(format!("{gold}g"));
        }
        if is_multiplayer {
            meta_parts.push(tr(en, "협동", "Co-op").to_owned());
        }

        ui.horizontal(|ui| {
            ui.label(RichText::new(title).font(bold_font(19.0)).color(INK));
            ui.add_space(8.0);
            let meta_joined = meta_parts.join(" · ");
            ui.label(
                RichText::new(&meta_joined)
                    .font(theme::smart_font(&meta_joined, 12.5))
                    .color(MUTED),
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                if is_decision && !(is_multiplayer && in_combat) {
                    let rl_enabled = self.coach.settings.rl_enabled;
                    let rl_active = self.coach.settings.rl_active_for(is_combat);
                    let coop_auto = self.coach.settings.coop_auto_ai;
                    let rl_supported = self
                        .coach
                        .advice
                        .as_ref()
                        .and_then(|a| a.rl.as_ref())
                        .is_some_and(|r| r.coverage.is_supported());

                    // Rightmost pill: Combat AI / AI Recs / Co-op Auto AI toggle
                    if is_multiplayer && !in_combat && self.coach.has_ai_explainer() {
                        let lbl = if coop_auto {
                            tr(en, "협동 자동 AI", "Co-op Auto AI")
                        } else {
                            tr(en, "협동 자동 AI 끔", "Co-op AI off")
                        };
                        if ui_status_toggle(ui, lbl, coop_auto).clicked() {
                            let next = !coop_auto;
                            match self.coach.set_coop_auto_ai(next) {
                                Ok(()) => self.prefs.draft.coop_auto_ai = next,
                                Err(e) => self.coach.status = e,
                            }
                        }
                    } else if is_combat {
                        let lbl = if rl_active {
                            tr(en, "전투 AI 켬", "Combat AI on")
                        } else {
                            tr(en, "전투 AI 끔", "Combat AI off")
                        };
                        if ui_status_toggle(ui, lbl, rl_active).clicked() {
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
                        let lbl = if rl_enabled {
                            tr(en, "AI 추천 켬", "AI Recs on")
                        } else {
                            tr(en, "AI 추천 끔", "AI Recs off")
                        };
                        if ui_status_toggle(ui, lbl, rl_enabled).clicked() {
                            let next = !rl_enabled;
                            match self.coach.set_rl_enabled(next) {
                                Ok(()) => self.prefs.draft.rl_enabled = next,
                                Err(e) => self.coach.status = e,
                            }
                        }
                    }

                    // Second pill: AI explain / Cancel / Retry / Setup AI
                    match &self.coach.live_state {
                        LiveState::Waiting => {
                            if ui_header_button(ui, tr(en, "취소", "Cancel"), true).clicked() {
                                self.coach.cancel_explain();
                            }
                            ui.spinner();
                        }
                        LiveState::Failed(_) => {
                            if ui_header_button(ui, tr(en, "다시 시도", "Retry"), true).clicked() {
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
                                let btn_lbl = if !rl_supported {
                                    if self.coach.has_fallback_advice() {
                                        tr(en, "AI 다시 추천", "Re-ask AI")
                                    } else {
                                        tr(en, "AI 직접 추천", "Ask AI")
                                    }
                                } else if has_exp {
                                    tr(en, "다시 설명", "Re-explain")
                                } else {
                                    tr(en, "AI 설명", "AI explain")
                                };
                                if ui_header_button(ui, btn_lbl, has_exp).clicked() {
                                    self.coach.request_explain();
                                }
                            } else if ui_header_button(
                                ui,
                                tr(en, "AI 설명 설정", "Setup AI"),
                                false,
                            )
                            .clicked()
                            {
                                self.prefs.tab = preferences::SettingsTab::AiProfiles;
                                self.page = Page::Settings;
                            }
                        }
                    }
                }

                if is_spirenet {
                    let count = self.coach.spirenet_logs.len();
                    let label = if en {
                        format!("Logs ({count})")
                    } else {
                        format!("로그 ({count})")
                    };
                    if ui_header_button(ui, &label, self.show_spirenet_logs).clicked() {
                        self.show_spirenet_logs = !self.show_spirenet_logs;
                    }
                }
            });
        });
    }

    fn live_page(&mut self, ui: &mut egui::Ui, en: bool) {
        let is_spirenet = self.coach.settings.rl_engine == crate::rl::RlEngineKind::SpireNet;
        let state_arc = self.live.frame.clone();
        let Some(state) = state_arc.as_deref() else {
            if live::show_waiting(ui, &self.coach, self.bridge_outdated, en) {
                self.prefs.tab = preferences::SettingsTab::General;
                self.page = Page::Settings;
            }
            if is_spirenet && self.show_spirenet_logs {
                ui.add_space(12.0);
                show_spirenet_log_panel(ui, &mut self.coach, en, 200.0);
            }
            return;
        };

        if is_spirenet && self.show_spirenet_logs {
            show_spirenet_log_panel(ui, &mut self.coach, en, 200.0);
            ui.add_space(10.0);
        }

        if self.coach.spireadvisor_conflict {
            bevel_box(
                ui,
                FrameTone::Gold,
                SURFACE,
                false,
                Margin::symmetric(14, 8),
                None,
                |ui| {
                    ui.colored_label(
                        CAUTION,
                        tr(
                            en,
                            "⚠ SpireAdvisor 모드가 동시에 로드됨 — 중복 오버레이 방지를 위해 한쪽만 켜두세요.",
                            "⚠ SpireAdvisor mod is also loaded — keep only one active to avoid duplicate overlays.",
                        ),
                    );
                },
            );
            ui.add_space(8.0);
        }

        if let LiveState::Failed(error) = &self.coach.live_state {
            bevel_box(
                ui,
                FrameTone::Crimson,
                SURFACE,
                false,
                Margin::symmetric(14, 8),
                None,
                |ui| {
                    ui.colored_label(
                        CAUTION,
                        format!("{} · {error}", tr(en, "AI 요청 실패", "AI request failed")),
                    );
                },
            );
            ui.add_space(8.0);
        }

        let screen = state["screen"].as_str().unwrap_or("");
        let has_explainer = self.coach.has_ai_explainer();

        if screen == "reward" {
            self.rendered_reward_options = reward::show_with_layout(
                ui,
                state,
                self.coach.advice.as_ref(),
                &mut self.art,
                en,
                &mut self.detail,
                &mut self.expanded_offer,
                true,
                has_explainer,
            );
        } else {
            live::show_screen_full(
                ui,
                state,
                self.coach.advice.as_ref(),
                &mut self.art,
                en,
                &mut self.detail,
                &mut self.selected_route,
                &mut self.expanded_offer,
                &mut self.combat_hand_tab,
                &mut self.combat_metrics_detail,
                true,
                has_explainer,
            );
        }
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
        let hdr_top: i8 = if cfg!(target_os = "macos") { 24 } else { 18 };
        if self.page == Page::Settings {
            egui::TopBottomPanel::top("settings_header")
                .frame(
                    Frame::new().fill(BG).inner_margin(Margin {
                        left: 28,
                        right: 28,
                        top: hdr_top,
                        bottom: 12,
                    }),
                )
                .show_separator_line(false)
                .show(ctx, |ui| {
                    self.prefs.settings_header(ui, en);
                    let r = ui.max_rect().expand2(egui::vec2(28.0, 12.0));
                    #[cfg(target_os = "macos")]
                    {
                        let drag_rect = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), 22.0));
                        if ui
                            .interact(drag_rect, ui.id().with("settings_hdr_drag"), egui::Sense::drag())
                            .drag_started()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                        }
                    }
                    ui.painter().line_segment(
                        [egui::pos2(r.left(), r.bottom()), egui::pos2(r.right(), r.bottom())],
                        Stroke::new(1.0_f32, HAIRLINE),
                    );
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
                            .inner_margin(Margin::symmetric(28, 12)),
                    )
                    .show_separator_line(false)
                    .show(ctx, |ui| {
                        let r = ui.max_rect().expand2(egui::vec2(28.0, 12.0));
                        ui.painter().line_segment(
                            [egui::pos2(r.left(), r.top()), egui::pos2(r.right(), r.top())],
                            Stroke::new(1.0_f32, HAIRLINE),
                        );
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
                    Frame::new().fill(BG).inner_margin(Margin {
                        left: 28,
                        right: 24,
                        top: 16,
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
            egui::TopBottomPanel::top("live_header")
                .frame(
                    Frame::new().fill(BG).inner_margin(Margin {
                        left: 28,
                        right: 28,
                        top: hdr_top,
                        bottom: 14,
                    }),
                )
                .show_separator_line(false)
                .show(ctx, |ui| {
                    self.live_header(ui, en);
                    let r = ui.max_rect().expand2(egui::vec2(28.0, 14.0));
                    #[cfg(target_os = "macos")]
                    {
                        let drag_rect = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), 18.0));
                        if ui
                            .interact(drag_rect, ui.id().with("live_hdr_drag"), egui::Sense::drag())
                            .drag_started()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                        }
                    }
                    ui.painter().line_segment(
                        [egui::pos2(r.left(), r.bottom()), egui::pos2(r.right(), r.bottom())],
                        Stroke::new(1.0_f32, HAIRLINE),
                    );
                });

            egui::CentralPanel::default()
                .frame(
                    Frame::new().fill(BG).inner_margin(Margin {
                        left: 28,
                        right: 24,
                        top: 16,
                        bottom: 20,
                    }),
                )
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("work-area", self.page as u8))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.live_page(ui, en);
                            if !self.prefs.notice.is_empty() {
                                ui.add_space(8.0);
                                ui.colored_label(GOLD, &self.prefs.notice);
                            }
                            if !self.coach.status.is_empty() {
                                ui.add_space(4.0);
                                ui.colored_label(MUTED, &self.coach.status);
                            }
                        });
                });
        }
        if request_exit {
            self.coach.prepare_for_exit();
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
        if !self.replay && !self.smoke {
            let display_settings = self
                .hud_client
                .display_settings(&self.coach.settings, self.coach.spirenet_reset_flags());
            let reply = self
                .live
                .frame
                .as_deref()
                .filter(|f| hud::integrated(f))
                .map(|frame| {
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
                if let Some(path) = std::env::var_os("SPIRE_VISOR_SMOKE_REPORT")
                    .or_else(|| std::env::var_os("SPIREPILOT_SMOKE_REPORT"))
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
                .font(mono_font(11.0))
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
                .stroke(Stroke::new(1.0_f32, HAIRLINE))
                .corner_radius(egui::CornerRadius::same(8))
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
                                            .font(mono_font(11.5))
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

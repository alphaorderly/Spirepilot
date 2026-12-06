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
    coach::{AutoMode, Coach},
    platform::bridge::{live_snapshot_path, BridgeFeed},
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
        let inbox = Arc::clone(&latest);
        let stopped = Arc::clone(&stop);
        let hud = Arc::new(Mutex::new(None::<Arc<Value>>));
        let outbox = Arc::clone(&hud);
        let display = Arc::new(Mutex::new(None::<Value>));
        let prefs = Arc::clone(&display);
        thread::spawn(move || {
            let path = live_snapshot_path();
            let mut writer = hud::Writer::new(path.with_file_name("hud-v2.json"));
            let mut settings_writer = hud::Writer::new(path.with_file_name("hud-settings-v2.json"));
            let mut hud_error = None;
            let mut feed = BridgeFeed::open(replay_file);
            let mut frame = None;
            let mut first = true;
            while !stopped.load(Ordering::Relaxed) {
                let changed = feed.poll();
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
                }
                thread::sleep(Duration::from_millis(if frame.is_some() {
                    70
                } else {
                    360
                }));
            }
        });
        Self { latest, stop, hud, display }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Desktop {
    watch: Watch,
    hud_client: hud::Client,
    live: Live,
    coach: Coach,
    prefs: Preferences,
    controls: Controls,
    art: ArtCache,
    page: Page,
    selected_route: Option<String>,
    expanded_offer: Option<String>,
    hidden_revision: Option<u64>,
    detail: bool,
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
        let mut coach = Coach::open(dir);
        coach.set_offline(replay || smoke);
        let prefs = Preferences::new(&coach.settings);
        let controls = Controls::new(ctx, coach.settings.language == "en", smoke);
        Self {
            watch: Watch::start(ctx.clone(), replay_file, replay, smoke),
            hud_client: hud::Client::new(),
            live: Live::default(),
            coach,
            prefs,
            controls,
            art: ArtCache::new(ctx.clone()),
            page: Page::Live,
            selected_route: None,
            expanded_offer: None,
            hidden_revision: None,
            detail: false,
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
        let incoming = self
            .watch
            .latest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(live) = incoming {
            let previous_scene = self.coach.scene_revision();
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
                        hud::HudAction::Cancel => self.coach.cancel_combat(),
                        hud::HudAction::SetCombatAutoMode(mode) => {
                            match self.coach.set_combat_auto_mode(mode) {
                                Ok(()) => self.prefs.draft.combat_auto_mode = mode,
                                Err(e) => self.coach.status = e,
                            }
                        }
                        hud::HudAction::Request { focus, force } => {
                            let is_map = live
                                .frame
                                .as_deref()
                                .is_some_and(|f| f["screen"] == "map");
                            if is_map {
                                self.coach.request_map_replan();
                            } else {
                                let retry = force
                                    || matches!(self.coach.live_state, crate::coach::LiveState::Failed(_));
                                self.coach
                                    .request_combat_with_focus(focus.as_deref(), retry);
                            }
                        }
                    }
                }
            }
            self.live = live;
        }
        self.coach.poll();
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
                // Brand header with Guiding Card emblem
                ui.horizontal(|ui| {
                    let (emblem_rect, _) =
                        ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                    paint_brand_emblem(ui.painter(), emblem_rect);
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("SPIREPILOT")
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
                        ("Offline · Replay", CAUTION)
                    } else if advice.is_some() {
                        ("Live · AI", GOLD)
                    } else {
                        ("Live", MUTED)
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
            if let (Some(act), Some(floor)) = (run["act"].as_i64(), run["floor"].as_i64()) {
                ui.label(RichText::new("|").color(DIM));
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
                ui.label(RichText::new("|").color(DIM));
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
                ui.label(RichText::new("|").color(DIM));
                if let Some(tex) = self.art.get("ui:gold") {
                    ui.image((tex.id(), egui::vec2(16., 16.)));
                }
                ui.label(RichText::new(format!("{gold}G")).size(13.5).color(GOLD));
            }
            if let Some(version) = state["gameVersion"].as_str() {
                ui.label(RichText::new("|").color(DIM));
                ui.label(RichText::new(version).size(12.5).color(DIM));
            }
        });
        ui_divider(ui, FrameTone::Iron);
        ui.add_space(6.0);
        use crate::coach::LiveState;
        let is_combat = screen == "combat";
        let has_teammates = state["allies"]
            .as_array()
            .is_some_and(|a| a.iter().filter(|x| x["isSelf"] != true).count() > 0 && a.len() > 1);
        if is_combat && self.coach.settings.ai_enabled && !matches!(self.coach.live_state, LiveState::NeedsSetup) {
            ui.horizontal_wrapped(|ui| {
                let mut focuses: Vec<(&str, &str, &str)> = vec![
                    ("balanced", "균형", "Balanced"),
                    ("defensive", "방어", "Safe"),
                    ("aggressive", "공세", "Kill"),
                ];
                if has_teammates {
                    focuses.push(("coop", "협동", "Co-op"));
                }
                for (code, ko, eng) in focuses {
                    let active = self.coach.combat_focus == code;
                    if style_kit::ui_tab_button(ui, tr(en, ko, eng), active).clicked() {
                        let had_briefing = self
                            .coach
                            .advice
                            .as_ref()
                            .and_then(|a| a.combat_plan.as_ref())
                            .is_some();
                        self.coach.combat_focus = code.to_owned();
                        if had_briefing || self.coach.live_state == LiveState::Waiting {
                            self.coach.request_combat_with_focus(Some(code), true);
                        }
                    }
                }
                ui.add_space(6.0);
                // Quick switch between automatic and manual briefings without opening settings.
                let mode = self.coach.settings.combat_auto_mode;
                let (mode_icon, label) = match mode {
                    AutoMode::Always => (Some(icons::UiIcon::AutoSync), tr(en, "자동", "Auto")),
                    AutoMode::Danger => (Some(icons::UiIcon::AutoSync), tr(en, "위험 시 자동", "Auto on danger")),
                    AutoMode::Manual => (Some(icons::UiIcon::ManualHand), tr(en, "수동", "Manual")),
                    AutoMode::Off => (None, tr(en, "AI 끔", "AI off")),
                };
                let next = match mode {
                    AutoMode::Always | AutoMode::Danger => AutoMode::Manual,
                    AutoMode::Manual | AutoMode::Off => AutoMode::Always,
                };
                if let Some(ic) = mode_icon {
                    icons::show(ui, ic, 15.0);
                }
                if style_kit::ui_tab_button(ui, label, mode.automatic())
                    .on_hover_text(tr(en, "클릭해서 자동/수동 전환", "Click to switch automatic/manual"))
                    .clicked()
                {
                    match self.coach.set_combat_auto_mode(next) {
                        Ok(()) => self.prefs.draft.combat_auto_mode = next,
                        Err(e) => self.coach.status = e,
                    }
                }
                if self.coach.strategy_pending() {
                    icons::show(ui, icons::UiIcon::AiStrategist, 16.0);
                    ui.label(RichText::new(tr(en, "전투 전략 수립 중…", "Planning the combat…")).color(MUTED));
                }
                match &self.coach.live_state {
                    LiveState::Idle if mode == AutoMode::Off => {}
                    LiveState::Waiting => {
                        ui.label(tr(en, "AI 브리핑 분석 중…", "Analyzing turn…"));
                        if let Some(tex) = icons::texture(ui.ctx(), icons::UiIcon::CloseX) {
                            if ui.add(egui::Button::image_and_text((tex.id(), egui::vec2(13., 13.)), tr(en, "취소", "Cancel"))).clicked() {
                                self.coach.cancel_combat();
                            }
                        } else if ui.button(tr(en, "취소", "Cancel")).clicked() {
                            self.coach.cancel_combat();
                        }
                    }
                    LiveState::CombatReady => {
                        if let Some(tex) = icons::texture(ui.ctx(), icons::UiIcon::AiStrategist) {
                            if ui.add(egui::Button::image_and_text((tex.id(), egui::vec2(15., 15.)), tr(en, "전략 브리핑", "Turn briefing"))).clicked() {
                                self.coach.request_combat_with_focus(None, false);
                            }
                        } else if ui.button(tr(en, "전략 브리핑", "Turn briefing")).clicked() {
                            self.coach.request_combat_with_focus(None, false);
                        }
                    }
                    LiveState::Failed(error) => {
                        ui.colored_label(
                            CAUTION,
                            format!("{} · {error}", tr(en, "AI 추천 실패", "AI request failed")),
                        );
                        if ui.button(tr(en, "다시 시도", "Retry")).clicked() {
                            self.coach.request_combat_with_focus(None, true);
                        }
                    }
                    LiveState::Idle => {
                        if let Some(tex) = icons::texture(ui.ctx(), icons::UiIcon::AutoSync) {
                            if ui.add(egui::Button::image_and_text((tex.id(), egui::vec2(14., 14.)), tr(en, "재분석", "Re-analyze"))).clicked() {
                                self.coach.request_combat_with_focus(None, true);
                            }
                        } else if ui.button(tr(en, "재분석", "Re-analyze")).clicked() {
                            self.coach.request_combat_with_focus(None, true);
                        }
                    }
                    LiveState::NeedsSetup => {}
                }
            });
            ui.add_space(4.0);
        } else {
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
                    if ui.button(tr(en, "전략 브리핑", "Turn briefing")).clicked() {
                        self.coach.request_combat();
                    }
                }
                LiveState::Waiting => {
                    if screen == "map" {
                        let msg = match self.coach.map_replan_reason() {
                            Some(reason) => format!(
                                "{} · {reason}",
                                tr(en, "AI 경로 재계산 중…", "Re-planning route…")
                            ),
                            None => tr(en, "AI 경로 계산 중…", "Planning route…").to_owned(),
                        };
                        ui.label(msg);
                    } else {
                        ui.label(tr(en, "AI 응답 대기 중…", "Waiting for AI…"));
                    }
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
                LiveState::Idle => {
                    let branching_map = screen == "map"
                        && self.coach.settings.ai_enabled
                        && !self.replay
                        && state["options"]
                            .as_array()
                            .is_some_and(|opts| {
                                opts.iter().filter(|o| o["enabled"] != false).count() >= 2
                            });
                    if branching_map {
                        ui.horizontal_wrapped(|ui| {
                            if let Some(tex) = icons::texture(ui.ctx(), icons::UiIcon::AutoSync) {
                                if ui
                                    .add(egui::Button::image_and_text(
                                        (tex.id(), egui::vec2(14., 14.)),
                                        tr(en, "경로 다시 계산", "Re-plan route"),
                                    ))
                                    .clicked()
                                {
                                    self.coach.request_map_replan();
                                }
                            } else if ui.button(tr(en, "경로 다시 계산", "Re-plan route")).clicked() {
                                self.coach.request_map_replan();
                            }
                            if self.coach.map_review_pending() {
                                ui.label(
                                    RichText::new(tr(
                                        en,
                                        "기존 경로 유지 확인 중…",
                                        "Verifying existing plan…",
                                    ))
                                    .size(12.5)
                                    .color(MUTED),
                                );
                            }
                        });
                        ui.add_space(4.0);
                    }
                }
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
                            Page::Settings => self.prefs.settings_hub(ui, &mut self.coach, en),
                        }
                        if !self.prefs.notice.is_empty() {
                            ui.separator();
                            ui.colored_label(GOLD, &self.prefs.notice);
                        }
                        let inline_status_tab = self.page == Page::Settings
                            && matches!(
                                self.prefs.tab,
                                preferences::SettingsTab::Codex
                                    | preferences::SettingsTab::AiProfiles
                            );
                        if !inline_status_tab && !self.coach.status.is_empty() {
                            ui.colored_label(MUTED, &self.coach.status);
                        }
                        if self.page == Page::Settings && !self.controls.warnings.is_empty() {
                            for warning in &self.controls.warnings {
                                ui.colored_label(GOLD, warning);
                            }
                        }
                    });
            });
        if !self.replay && !self.smoke {
            *self
                .watch
                .display
                .lock()
                .unwrap_or_else(|e| e.into_inner()) =
                Some(self.hud_client.display_settings(&self.coach.settings));
            let reply = self.live.frame.as_deref().filter(|f| hud::integrated(f)).map(|frame| {
                self.hud_client.reply_with_combat(
                    frame,
                    &self.coach.settings,
                    &self.coach.live_state,
                    self.coach.advice.as_ref(),
                    self.hidden_revision == Some(self.coach.scene_revision()),
                    self.selected_route.as_deref(),
                    &self.coach.combat_focus,
                    self.coach.strategy_pending(),
                )
            });
            *self.watch.hud.lock().unwrap_or_else(|e| e.into_inner()) = reply.map(Arc::new);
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

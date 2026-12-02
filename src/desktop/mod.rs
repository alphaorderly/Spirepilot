mod art_cache;
mod controls;
mod overlay;
mod platform;
mod preferences;
mod reward;
mod theme;

use crate::{bridge::BridgeFeed, coach::Coach};
use art_cache::{art_key, option_key, ArtCache};
use controls::{Command, Controls};
use eframe::egui::{
    self, Align, Frame, Layout, RichText, ViewportBuilder, ViewportCommand, ViewportId,
};
use platform::Bounds;
use preferences::Preferences;
use re_ui::{icons, list_item::LabelContent, UiExt as _};
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use theme::{tr, BG, GOLD, MUTED, SIDEBAR, SURFACE};

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: ViewportBuilder::default()
            .with_title("Spiresmith")
            .with_transparent(true)
            .with_inner_size([940., 660.])
            .with_min_inner_size([680., 460.])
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
    Profiles,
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
    hidden_decision: Option<String>,
    detail: bool,
    smoke: bool,
    replay: bool,
    started: Instant,
    frames: u32,
    overlay_frames: u32,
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
            hidden_decision: None,
            detail: false,
            smoke,
            replay,
            started: Instant::now(),
            frames: 0,
            overlay_frames: 0,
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
            let prev_id = self.coach.advice.as_ref().map(|a| a.id.clone());
            match (&live.frame, &self.live.frame) {
                (Some(frame), Some(old)) if Arc::ptr_eq(frame, old) => {}
                (Some(frame), _) => self.coach.update(frame),
                (None, _) => self.coach.clear(),
            }
            if prev_id.as_deref() != self.coach.advice.as_ref().map(|a| a.id.as_str()) {
                self.hidden_decision = None;
                self.selected_route = None;
            }
            self.live = live;
        }
        self.coach.poll();
        let can_route = self
            .coach
            .advice
            .as_ref()
            .is_some_and(|a| !a.routes.is_empty());
        self.controls.sync_shortcuts(
            !self.replay && self.live.bounds.is_some() && self.coach.settings.show_overlay,
            can_route,
        );
        for command in self.controls.pending() {
            match command {
                Command::Settings => self.page = Page::Settings,
                Command::History => self.page = Page::History,
                Command::Details => {
                    self.detail = !self.detail;
                    self.hidden_decision = None;
                }
                Command::Route => {
                    if let Some(advice) = &self.coach.advice {
                        if !advice.routes.is_empty() {
                            let current =
                                self.selected_route.as_deref().or(advice.choice.as_deref());
                            let next = advice
                                .routes
                                .iter()
                                .position(|r| Some(r.option_key.as_str()) == current)
                                .map(|i| (i + 1) % advice.routes.len())
                                .unwrap_or(0);
                            self.selected_route = Some(advice.routes[next].option_key.clone());
                        }
                    }
                }
                Command::Guide => {
                    if self.hidden_decision.is_some() {
                        self.hidden_decision = None;
                    } else {
                        self.hidden_decision = self.coach.advice.as_ref().map(|a| a.id.clone());
                    }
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
            .exact_width(154.)
            .resizable(false)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(15))
            .show(ctx, |ui| {
                ui.add_space(12.);
                ui.label(RichText::new("Spiresmith").strong().size(21.).color(GOLD));
                ui.add_space(21.);
                ui.list_item_scope("pages", |ui| {
                    for (page, k, e, icon) in [
                        (Page::Live, "런 코치", "Run coach", &icons::PLAY),
                        (
                            Page::History,
                            "선택 기록",
                            "Decision history",
                            &icons::VIEW_LOG,
                        ),
                        (
                            Page::Settings,
                            "게임 설정",
                            "Game settings",
                            &icons::SETTINGS,
                        ),
                        (Page::Profiles, "AI 프로필", "AI profiles", &icons::GROUP),
                    ] {
                        let content = LabelContent::new(tr(en, k, e)).with_icon(icon);
                        let mut item = ui.list_item().with_height(36.);
                        if self.page == page {
                            item = item
                                .selected(true)
                                .force_background(ui.visuals().selection.bg_fill);
                        }
                        if item.show_flat(ui, content).clicked() {
                            self.page = page;
                            self.prefs.notice.clear();
                        }
                    }
                });
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    let status = match self.live.status.as_str() {
                        "Connected" => tr(en, "게임 연결됨", "Game connected"),
                        "Replay" => tr(en, "기록 재생 중", "Replay"),
                        "Game disconnected" => tr(en, "게임 연결 끊김", "Game disconnected"),
                        "" | "Waiting for game" => tr(en, "게임 대기 중", "Waiting for game"),
                        s => s,
                    };
                    ui.colored_label(
                        if self.live.frame.is_some() {
                            GOLD
                        } else {
                            MUTED
                        },
                        status,
                    );
                });
            });
    }
    fn live_page(&mut self, ui: &mut egui::Ui, en: bool) {
        let Some(state) = self.live.frame.as_deref() else {
            ui.heading(tr(en, "런 코치", "Run coach"));
            ui.add_space(8.);
            ui.label(tr(en,"브리지를 설치하고 게임을 실행하면 현재 선택과 추천이 표시됩니다.",
                         "Install the bridge and start the game to see the current decision and recommendation."));
            if ui
                .button(tr(en, "게임 연결 설정", "Game connection settings"))
                .clicked()
            {
                self.page = Page::Settings;
            }
            return;
        };
        let run = &state["run"];
        let screen = state["screen"].as_str().unwrap_or("");
        ui.heading(theme::screen_name(screen, en));
        ui.horizontal_wrapped(|ui| {
            if let Some(name) = run["character"].as_str() {
                let id = name.trim_start_matches("CHARACTER.");
                if let Some(texture) = self.art.get(&format!("emblem:{id}")) {
                    ui.image((texture.id(), egui::vec2(25., 25.)));
                }
                ui.strong(id);
            }
            for (key, k, e) in [
                ("act", "막", "Act"),
                ("floor", "층", "Floor"),
                ("hp", "체력", "HP"),
                ("gold", "골드", "Gold"),
            ] {
                if let Some(n) = run[key].as_i64() {
                    ui.label(format!("{} {n}", tr(en, k, e)));
                }
            }
            if let Some(version) = state["gameVersion"].as_str() {
                ui.colored_label(MUTED, version);
            }
        });
        ui.separator();
        if screen == "reward" {
            reward::show(
                ui,
                state,
                self.coach.advice.as_ref(),
                None,
                &mut self.art,
                en,
                self.detail,
            );
            if self.coach.advice.is_some() {
                ui.checkbox(
                    &mut self.detail,
                    tr(en, "상세 근거 보기", "Show full reasoning"),
                );
            }
        } else if let Some(advice) = &self.coach.advice {
            Frame::new()
                .fill(SURFACE)
                .corner_radius(7)
                .inner_margin(14)
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 3.).max(40.));
                    overlay::advice_content(ui, advice, self.detail);
                });
            ui.checkbox(
                &mut self.detail,
                tr(en, "선택지별 상세 근거", "Show decision details"),
            );
            if !advice.routes.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    let active = self.selected_route.as_deref().or(advice.choice.as_deref());
                    let mut new = None;
                    for route in &advice.routes {
                        if ui
                            .selectable_label(active == Some(&route.option_key), &route.name)
                            .clicked()
                        {
                            new = Some(route.option_key.clone());
                        }
                    }
                    if let Some(key) = new {
                        self.selected_route = Some(key);
                    }
                });
            }
        } else {
            ui.label(tr(
                en,
                "선택할 수 있는 화면을 기다리는 중입니다.",
                "Waiting for a decision screen.",
            ));
        }
        if screen == "combat" {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                for (key, k, e) in [
                    ("turn", "턴", "Turn"),
                    ("energy", "에너지", "Energy"),
                    ("block", "방어도", "Block"),
                ] {
                    if let Some(value) = run[key].as_i64() {
                        ui.strong(format!("{} {value}", tr(en, k, e)));
                    }
                }
            });
            if let Some(enemies) = state["enemies"].as_array() {
                for enemy in enemies {
                    ui.horizontal_wrapped(|ui| {
                        let amount = enemy["damage"].as_i64();
                        let hits = enemy["hits"].as_i64().unwrap_or(1);
                        if let Some(d) = amount.filter(|&d| d > 0) {
                            let level = (1 + (d.saturating_mul(hits) / 6)).clamp(1, 5);
                            if let Some(texture) = self.art.get(&format!("intent:{level}")) {
                                ui.image((texture.id(), egui::vec2(22., 22.)));
                            }
                        }
                        ui.label(
                            enemy["name"]
                                .as_str()
                                .or(enemy["modelId"].as_str())
                                .unwrap_or("—"),
                        );
                        if let Some(hp) = enemy["hp"].as_i64() {
                            ui.colored_label(MUTED, format!("HP {hp}"));
                        }
                        let intent = enemy["intent"].as_str().unwrap_or("—");
                        if let Some(d) = amount {
                            ui.colored_label(GOLD, format!("{intent}  {d} × {hits}"));
                        } else {
                            ui.colored_label(MUTED, intent);
                        }
                    });
                }
            }
        }
        if let Some(options) = state["options"]
            .as_array()
            .filter(|o| screen != "reward" && !o.is_empty())
        {
            ui.separator();
            ui.strong(tr(en, "현재 선택지", "Current options"));
            for option in options {
                let enabled = option["enabled"].as_bool().unwrap_or(true);
                ui.add_enabled_ui(enabled, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(key) = art_key(run, option) {
                            if let Some(texture) = self.art.get(&key) {
                                ui.image((texture.id(), egui::vec2(32., 32.)));
                            }
                        }
                        let name = option["name"]
                            .as_str()
                            .or_else(|| option["id"].as_str())
                            .unwrap_or("—");
                        let recommended =
                            self.coach.advice.as_ref().and_then(|a| a.choice.as_deref())
                                == Some(option_key(option));
                        let label = ui.label(RichText::new(name).color(if recommended {
                            GOLD
                        } else {
                            theme::INK
                        }));
                        if let Some(desc) = option["description"].as_str().filter(|d| !d.is_empty())
                        {
                            label.on_hover_text(crate::coach::plain(desc));
                        }
                        if let Some(cost) = option["cost"].as_i64() {
                            ui.colored_label(MUTED, format!("{} {cost}", tr(en, "비용", "Cost")));
                        }
                    });
                });
            }
        }
        for (group, k, e) in [
            ("deck", "현재 덱", "Current deck"),
            ("relics", "보유 유물", "Relics"),
            ("potions", "보유 포션", "Potions"),
        ] {
            if let Some(items) = run[group].as_array().filter(|v| !v.is_empty()) {
                ui.collapsing(format!("{} ({})", tr(en, k, e), items.len()), |ui| {
                    for item in items.iter().filter(|v| !v.is_null()) {
                        ui.horizontal(|ui| {
                            if let Some(t) = art_key(run, item).and_then(|key| self.art.get(&key)) {
                                ui.image((t.id(), egui::vec2(26., 26.)));
                            }
                            let name = item["name"]
                                .as_str()
                                .or_else(|| item["id"].as_str())
                                .unwrap_or("—");
                            let label = ui.label(name);
                            if let Some(d) = item["description"].as_str() {
                                label.on_hover_text(crate::coach::plain(d));
                            }
                            if let Some(enchantment) = item["enchantment"].as_str() {
                                if let Some(icon) = self.art.get(&format!("enchant:{enchantment}"))
                                {
                                    ui.image((icon.id(), egui::vec2(16., 16.)))
                                        .on_hover_text(enchantment);
                                } else {
                                    ui.colored_label(MUTED, enchantment);
                                }
                            }
                        });
                    }
                });
            }
        }
        if let Some(caps) = state["capabilities"].as_array() {
            ui.collapsing(
                tr(en, "브리지 지원 기능", "Bridge capabilities"),
                |ui| {
                    ui.label(
                        caps.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" · "),
                    );
                    if let Some(errors) = state["diagnostics"].as_object() {
                        for (key, e) in errors {
                            ui.label(format!("{key} · {e}"));
                        }
                    }
                },
            );
        }
    }
    fn history(&mut self, ui: &mut egui::Ui, en: bool) {
        ui.heading(tr(en, "선택 기록 및 복기", "Decision history and review"));
        if self.coach.history.is_empty() {
            ui.label(tr(
                en,
                "선택 화면을 만나면 당시 추천이 여기에 저장됩니다.",
                "Recommendations are recorded when you encounter decision screens.",
            ));
            return;
        }
        if !self
            .coach
            .history
            .iter()
            .any(|r| r.id == self.selected_history)
        {
            self.selected_history = self.coach.history[0].id.clone();
        }
        let mut review = None;
        for row in &self.coach.history {
            let open = row.id == self.selected_history;
            ui.horizontal(|ui| {
                if ui.selectable_label(open, &row.title).clicked() {
                    self.selected_history = row.id.clone();
                }
                if row.review.is_some() {
                    ui.colored_label(GOLD, tr(en, "복기됨", "Reviewed"));
                }
            });
            if open {
                let is_reward = row.input["screen"] == "reward"
                    && row.input["options"]
                        .as_array()
                        .is_some_and(|o| !o.is_empty());
                if is_reward {
                    reward::history(ui, row, &mut self.art, en);
                } else {
                    Frame::new()
                        .fill(SURFACE)
                        .inner_margin(12)
                        .corner_radius(6)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(tr(en, "당시 추천", "At the time")).color(MUTED),
                            );
                            overlay::advice_content(ui, &row.advice, true);
                            if let Some(actual) = &row.actual {
                                ui.strong(format!(
                                    "{} · {actual}",
                                    tr(en, "실제 선택", "Actual choice")
                                ));
                            }
                            if let Some(result) = &row.review {
                                ui.separator();
                                ui.strong(tr(en, "복기 결과", "Review result"));
                                overlay::advice_content(ui, result, true);
                            }
                        });
                }
                if ui
                    .button(tr(
                        en,
                        "복기 프로필로 재분석",
                        "Analyze with review profile",
                    ))
                    .clicked()
                {
                    review = Some(row.id.clone());
                }
            }
        }
        if let Some(id) = review {
            self.prefs.notice = self
                .coach
                .request_review(&id)
                .map(|_| tr(en, "복기 요청 중…", "Review requested…").into())
                .unwrap_or_else(|e| e);
        }
    }
    fn show_overlay(&mut self, ctx: &egui::Context) {
        let (Some(state), Some(bounds), Some(advice)) = (
            self.live.frame.as_deref(),
            self.live.bounds,
            self.coach.advice.as_ref(),
        ) else {
            return;
        };
        let settings = &self.coach.settings;
        if !settings.show_overlay
            || !settings.show_guide
            || self.hidden_decision.as_deref() == Some(advice.id.as_str())
        {
            return;
        }
        let art = state["options"]
            .as_array()
            .and_then(|o| {
                o.iter()
                    .find(|v| Some(option_key(v)) == advice.choice.as_deref())
            })
            .and_then(|option| art_key(&state["run"], option))
            .and_then(|key| self.art.get(&key));
        let viewport = ViewportBuilder::default()
            .with_title(platform::OVERLAY_TITLE)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_active(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_mouse_passthrough(true)
            .with_position(bounds.origin / bounds.scale)
            .with_inner_size(bounds.size / bounds.scale);
        let id = ViewportId::from_hash_of("game-overlay");
        ctx.show_viewport_immediate(id, viewport, |view, kind| {
            if kind == egui::ViewportClass::Embedded {
                return;
            }
            platform::configure_overlay(bounds);
            overlay::draw(
                view,
                state,
                settings,
                Some(advice),
                self.detail,
                self.selected_route.as_deref(),
                art.as_ref(),
            );
            self.overlay_frames += 1;
        });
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
                            Page::Settings => self.prefs.settings(ui, &mut self.coach, en),
                            Page::Profiles => self.prefs.profiles(ui, &mut self.coach, en),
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
                && (!self.replay || self.overlay_frames > 0))
                || waited > Duration::from_secs(8)
            {
                if let Some(path) = std::env::var_os("SPIRESMITH_SMOKE_REPORT") {
                    let korean_font = ctx
                        .fonts(|f| f.has_glyphs(&egui::FontId::proportional(14.), "게임설정추천"));
                    let report = serde_json::json!({"frames": self.frames, "overlayFrames": self.overlay_frames,
                        "bridge": self.live.status, "koreanFont": korean_font,
                        "screen": self.live.frame.as_ref().map(|v| &v["screen"]),
                        "compared": self.coach.advice.as_ref().map(|a| a.options.len()),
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

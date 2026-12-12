//! AI settings tab: a sidebar of roles, provider keys and profiles beside the selected page.

use super::super::{
    icons::{self, UiIcon},
    style_kit::{
        bevel_box, item_card, section_box, section_box_with_meta, singleline_input, ui_bar_note,
        ui_button, ui_divider, ui_ledger_row, ui_sub_nav_item, ui_tab_button, ui_toggle_row,
        FrameTone, SubNavIndicator,
    },
    theme::{
        body_text, bold_font, mono_font, tr, CAUTION, DIM, GOLD, GOLD_STROKE, HAIRLINE, INK, MUTED,
        POSITIVE, SURFACE, SURFACE_ALT, SURFACE_ELEVATED,
    },
};
use super::Preferences;
use crate::coach::{Coach, Profile, ProfileConnection, PROVIDERS};
use crate::rl::{
    spirenet_weights::{
        discover_models, discover_spireadvisor_models_dir, find_catalog_model,
        find_character_model, models_dir as spirenet_models_dir, ModelSource, V22_CATALOG,
    },
    RlEngineKind, RlSearchMode, SpireNetDevice, SpireNetStatus, WeightStatus,
};
use eframe::egui::{self, ComboBox, RichText};

/// What the AI tab shows beside its sidebar. The selected profile lives in `Preferences::selected`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AiPage {
    Roles,
    Key(&'static str),
    Profile,
}

const SIDEBAR_WIDTH: f32 = 200.0;
const NARROW: f32 = 640.0;

fn provider_name(id: &str) -> &'static str {
    PROVIDERS
        .iter()
        .find(|(p, _)| *p == id)
        .map(|(_, name)| *name)
        .unwrap_or("?")
}

fn provider_keys_url(id: &str) -> Option<&'static str> {
    match id {
        "openai" => Some("https://platform.openai.com/api-keys"),
        "anthropic" => Some("https://console.anthropic.com/settings/keys"),
        "deepseek" => Some("https://platform.deepseek.com/api_keys"),
        "zai" => Some("https://open.bigmodel.cn/usercenter/apikeys"),
        _ => None,
    }
}

fn effort_label(value: &str, en: bool) -> &'static str {
    if en {
        return match value {
            "" => "Model default",
            "none" => "None",
            "minimal" => "Minimal",
            "low" => "Low",
            "medium" => "Medium",
            "high" => "High",
            "xhigh" => "Extra high",
            "max" => "Max",
            "enabled" => "Enabled",
            _ => "Custom",
        };
    }
    match value {
        "" => "모델 기본값",
        "none" => "없음",
        "minimal" => "최소",
        "low" => "낮음",
        "medium" => "보통",
        "high" => "높음",
        "xhigh" => "매우 높음",
        "max" => "최대",
        "enabled" => "사용",
        _ => "사용자 지정",
    }
}

fn thinking_label(value: &str, en: bool) -> &'static str {
    if en {
        return match value {
            "" => "Model default",
            "disabled" => "Disabled",
            "adaptive" => "Adaptive",
            "between_tools" => "Between tools",
            _ => "Custom",
        };
    }
    match value {
        "" => "모델 기본값",
        "disabled" => "끄기",
        "adaptive" => "자동 (Adaptive)",
        "between_tools" => "도구 호출 간",
        _ => "사용자 지정",
    }
}

impl Preferences {
    pub(super) fn ai_settings(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        if ui.available_width() < NARROW {
            self.ai_compact_nav(ui, coach, en);
            ui.add_space(6.0);
            ui_divider(ui, FrameTone::Iron);
            ui.add_space(6.0);
            self.ai_page(ui, coach, en);
            return;
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.vertical(|ui| {
                ui.set_width(SIDEBAR_WIDTH);
                bevel_box(
                    ui,
                    FrameTone::Iron,
                    SURFACE,
                    false,
                    egui::Margin::symmetric(12, 12),
                    None,
                    |ui| {
                        self.ai_sidebar(ui, coach, en);
                    },
                );
            });
            ui.vertical(|ui| self.ai_page(ui, coach, en));
        });
    }

    fn open_page(&mut self, page: AiPage, coach: &mut Coach) {
        if self.ai_page != page {
            self.ai_page = page;
            self.provider_key.clear();
            self.confirm_delete_provider_key = false;
            self.confirm_delete_profile = false;
            self.notice.clear();
            coach.models.clear();
            coach.clear_profile_test();
        }
    }

    fn create_new_profile(&mut self, coach: &mut Coach, en: bool) {
        let mut p = Profile::new();
        p.name = tr(en, "새 프로필", "New profile").into();
        let id = p.id.clone();
        self.draft.profiles.push(p);
        self.open_profile(id, coach);
    }

    /// Compact horizontal selector used on narrower windows instead of a tall vertical stack.
    fn ai_compact_nav(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal_wrapped(|ui| {
            if ui_tab_button(
                ui,
                tr(en, "RL 엔진 · AI 설명", "RL Engine & AI"),
                self.ai_page == AiPage::Roles,
            )
            .clicked()
            {
                self.open_page(AiPage::Roles, coach);
            }
            for (id, name) in PROVIDERS {
                let saved = coach.provider_has_key(id);
                let label = if saved {
                    format!("{name} · {}", tr(en, "등록됨", "Saved"))
                } else {
                    name.to_owned()
                };
                if ui_tab_button(ui, &label, self.ai_page == AiPage::Key(id)).clicked() {
                    self.open_page(AiPage::Key(id), coach);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr(en, "프로필", "Profiles"))
                    .size(12.5)
                    .color(DIM),
            );
            let mut open_id = None;
            for p in &self.draft.profiles {
                let is_active = p.id == self.draft.ai_profile;
                let selected = self.ai_page == AiPage::Profile && self.selected == p.id;
                let label = if is_active {
                    format!("{} ({})", p.name, tr(en, "활성", "Active"))
                } else {
                    p.name.clone()
                };
                if ui_tab_button(ui, &label, selected).clicked() {
                    open_id = Some(p.id.clone());
                }
            }
            if let Some(id) = open_id {
                self.open_profile(id, coach);
            }
            if ui_tab_button(ui, tr(en, "+ 추가", "+ New"), false).clicked() {
                self.create_new_profile(coach, en);
            }
        });
    }

    fn ai_sidebar(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        ui.spacing_mut().item_spacing.y = 4.0;
        if ui_sub_nav_item(
            ui,
            tr(en, "RL 엔진 · AI 설명", "RL Engine & AI"),
            None,
            None,
            self.ai_page == AiPage::Roles,
        )
        .clicked()
        {
            self.open_page(AiPage::Roles, coach);
        }

        ui.add_space(10.0);
        ui_divider(ui, FrameTone::Iron);
        ui.label(
            RichText::new(tr(en, "API 키", "API KEYS"))
                .font(mono_font(10.5))
                .color(DIM),
        );
        ui.add_space(2.0);
        for (id, name) in PROVIDERS {
            let saved = coach.provider_has_key(id);
            let leading = if saved {
                Some(SubNavIndicator::Check(POSITIVE))
            } else {
                Some(SubNavIndicator::Dash(DIM))
            };
            let badge = saved.then(|| tr(en, "등록됨", "Saved"));
            if ui_sub_nav_item(ui, name, leading, badge, self.ai_page == AiPage::Key(id)).clicked()
            {
                self.open_page(AiPage::Key(id), coach);
            }
        }

        ui.add_space(10.0);
        ui_divider(ui, FrameTone::Iron);
        ui.label(
            RichText::new(tr(en, "프로필", "PROFILES"))
                .font(mono_font(10.5))
                .color(DIM),
        );
        ui.add_space(2.0);

        let mut action = None;
        for p in &self.draft.profiles {
            let is_active = p.id == self.draft.ai_profile;
            let mut label = p.name.clone();
            if coach.settings.profile(&p.id).ok() != Some(p) {
                label.push_str(" •");
            }
            let selected = self.ai_page == AiPage::Profile && self.selected == p.id;
            let badge = is_active.then(|| tr(en, "활성", "Active"));
            let row = ui_sub_nav_item(ui, &label, None, badge, selected).on_hover_text(format!(
                "{} · {}{}",
                provider_name(&p.provider),
                p.model,
                if is_active {
                    tr(en, " (현재 AI 설명 프로필)", " (active AI profile)")
                } else {
                    ""
                }
            ));
            if row.clicked() {
                action = Some((p.id.clone(), false));
            }
            row.context_menu(|ui| {
                if ui.button(tr(en, "복제", "Duplicate")).clicked() {
                    action = Some((p.id.clone(), true));
                    ui.close_menu();
                }
            });
        }
        match action {
            Some((id, false)) => self.open_profile(id, coach),
            Some((id, true)) => {
                if let Some(mut p) = self.draft.profiles.iter().find(|p| p.id == id).cloned() {
                    p.id = Profile::new().id;
                    p.name = format!("{} ({})", p.name, tr(en, "사본", "copy"));
                    let copy = p.id.clone();
                    self.draft.profiles.push(p);
                    self.open_profile(copy, coach);
                }
            }
            None => {}
        }
        ui.add_space(6.0);
        if ui_button(
            ui,
            tr(en, "+ 새 프로필", "+ New profile"),
            FrameTone::Iron,
            true,
        )
        .clicked()
        {
            self.create_new_profile(coach, en);
        }
    }

    fn open_profile(&mut self, id: String, coach: &mut Coach) {
        if self.selected != id {
            coach.models.clear();
            coach.clear_profile_test();
        }
        self.select(id);
        self.open_page(AiPage::Profile, coach);
    }

    fn profile_combo(&mut self, ui: &mut egui::Ui, salt: &str, en: bool) {
        let current = self.draft.ai_profile.clone();
        let none = tr(en, "사용 안 함", "None");
        let shown = self
            .draft
            .profiles
            .iter()
            .find(|p| p.id == current)
            .map_or(none.to_owned(), |p| format!("{} · {}", p.name, p.model));
        let mut chosen = current.clone();
        ComboBox::from_id_salt(salt)
            .width(240.0)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for p in &self.draft.profiles {
                    ui.selectable_value(
                        &mut chosen,
                        p.id.clone(),
                        format!("{} · {}", p.name, p.model),
                    );
                }
            });
        if chosen != current {
            self.draft.ai_profile = chosen;
        }
    }

    fn ai_page(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        match self.ai_page {
            AiPage::Roles => self.roles_page(ui, coach, en),
            AiPage::Key(provider) => self.key_page(ui, coach, provider, en),
            AiPage::Profile => self.profile_page(ui, coach, en),
        }
    }

    fn roles_page(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        section_box_with_meta(
            ui,
            tr(en, "로컬 RL 엔진", "Local RL engine"),
            Some((
                tr(en, "오프라인 · API 비용 0원", "Offline · $0 API cost"),
                POSITIVE,
            )),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;

                // 2-up Engine Selector Cards matching `09-settings-ai.svg`
                let engine_cards = [
                    (
                        RlEngineKind::SpireMentor,
                        tr(en, "Spire Mentor (순수 Rust)", "Spire Mentor (Pure Rust)"),
                        tr(
                            en,
                            "GPU 0% · ~62 MB · 4–13 ms · PIMC MCTS",
                            "0% GPU · ~62 MB · 4–13 ms · PIMC MCTS",
                        ),
                    ),
                    (
                        RlEngineKind::SpireNet,
                        tr(en, "SpireNet v2.2 (고승률)", "SpireNet v2.2 (High-WR)"),
                        tr(
                            en,
                            "로컬 Python · V / 전투 후 HP · A10 91.8%",
                            "Local Python · V / Post-HP · 91.8% A10",
                        ),
                    ),
                ];
                let wide_cards = ui.available_width() >= 480.0;
                let mut draw_engine_card =
                    |ui: &mut egui::Ui, kind: RlEngineKind, title: &str, spec: &str| {
                        let selected = self.draft.rl_engine == kind;
                        let w = ui.available_width().max(180.0);
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(w, 56.0), egui::Sense::click());
                        if resp.clicked() {
                            self.draft.rl_engine = kind;
                        }
                        let p = ui.painter();
                        let r = egui::CornerRadius::same(8);
                        p.rect_filled(
                            rect,
                            r,
                            if selected {
                                SURFACE_ELEVATED
                            } else {
                                SURFACE_ALT
                            },
                        );
                        p.rect_stroke(
                            rect,
                            r,
                            egui::Stroke::new(
                                1.0_f32,
                                if selected || resp.hovered() {
                                    GOLD_STROKE
                                } else {
                                    HAIRLINE
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        p.circle_filled(
                            egui::pos2(rect.left() + 16.0, rect.top() + 20.0),
                            4.0,
                            if selected {
                                GOLD
                            } else {
                                egui::Color32::from_rgb(42, 52, 59)
                            },
                        );
                        p.text(
                            egui::pos2(rect.left() + 28.0, rect.top() + 20.0),
                            egui::Align2::LEFT_CENTER,
                            title,
                            bold_font(13.0),
                            if selected { INK } else { MUTED },
                        );
                        p.text(
                            egui::pos2(rect.left() + 28.0, rect.top() + 40.0),
                            egui::Align2::LEFT_CENTER,
                            spec,
                            mono_font(10.5),
                            if selected { MUTED } else { DIM },
                        );
                    };
                if wide_cards {
                    ui.columns(2, |cols| {
                        let (k0, t0, s0) = engine_cards[0];
                        let (k1, t1, s1) = engine_cards[1];
                        draw_engine_card(&mut cols[0], k0, t0, s0);
                        draw_engine_card(&mut cols[1], k1, t1, s1);
                    });
                } else {
                    for (k, t, s) in engine_cards {
                        draw_engine_card(ui, k, t, s);
                    }
                }

                // 2x2 Behavior Toggles
                ui.add_space(2.0);
                if ui.available_width() >= 480.0 {
                    ui.columns(2, |cols| {
                        ui_toggle_row(
                            &mut cols[0],
                            &mut self.draft.rl_enabled,
                            tr(en, "로컬 RL 추천 자동 실행", "Auto-run local RL recs"),
                            true,
                        );
                        ui_toggle_row(
                            &mut cols[0],
                            &mut self.draft.show_topbar_winrate,
                            tr(
                                en,
                                "상단 바 실시간 P(Win) 표시",
                                "Top-bar live P(Win) badge",
                            ),
                            true,
                        );
                        ui_toggle_row(
                            &mut cols[1],
                            &mut self.draft.combat_rl_enabled,
                            tr(en, "전투 중 RL 추천 사용", "Enable RL in combat"),
                            self.draft.rl_enabled,
                        );
                        ui_toggle_row(
                            &mut cols[1],
                            &mut self.draft.show_detailed_metrics,
                            tr(en, "상세 메트릭 기본 펼치기", "Expand detailed metrics"),
                            true,
                        );
                    });
                } else {
                    ui_toggle_row(
                        ui,
                        &mut self.draft.rl_enabled,
                        tr(en, "로컬 RL 추천 자동 실행", "Auto-run local RL recs"),
                        true,
                    );
                    ui_toggle_row(
                        ui,
                        &mut self.draft.combat_rl_enabled,
                        tr(en, "전투 중 RL 추천 사용", "Enable RL in combat"),
                        self.draft.rl_enabled,
                    );
                    ui_toggle_row(
                        ui,
                        &mut self.draft.show_topbar_winrate,
                        tr(
                            en,
                            "상단 바 실시간 P(Win) 표시",
                            "Top-bar live P(Win) badge",
                        ),
                        true,
                    );
                    ui_toggle_row(
                        ui,
                        &mut self.draft.show_detailed_metrics,
                        tr(en, "상세 메트릭 기본 펼치기", "Expand detailed metrics"),
                        true,
                    );
                }

                ui_divider(ui, FrameTone::Iron);

                match self.draft.rl_engine {
                    RlEngineKind::SpireMentor => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(tr(en, "탐색 모드", "Search mode")).color(MUTED),
                            );
                            for (mode, ko, eng) in [
                                (RlSearchMode::Fast, "즉시 (~10ms)", "Fast (~10ms)"),
                                (RlSearchMode::Balanced, "표준 (MCTS)", "Balanced (MCTS)"),
                                (RlSearchMode::Deep, "정밀 (깊은 탐색)", "Deep (Heavy MCTS)"),
                            ] {
                                if ui_tab_button(
                                    ui,
                                    tr(en, ko, eng),
                                    self.draft.rl_search_mode == mode,
                                )
                                .clicked()
                                {
                                    self.draft.rl_search_mode = mode;
                                }
                            }
                        });
                        let mode_desc = match self.draft.rl_search_mode {
                            RlSearchMode::Fast => tr(
                                en,
                                "신경망 정책/가치 헤드(Instinct)로 ~10ms 만에 즉시 추천합니다.",
                                "Instant ~10ms neural policy/value inference (Instinct).",
                            ),
                            RlSearchMode::Balanced => tr(
                                en,
                                "전투에서는 PIMC MCTS 탐색, 비전투에서는 즉시 추천을 사용합니다.",
                                "Uses PIMC MCTS search in combat and instant inference out of combat.",
                            ),
                            RlSearchMode::Deep => tr(
                                en,
                                "전투에서 더 깊은 PIMC 시뮬레이션으로 정밀한 턴 플랜을 탐색합니다.",
                                "Uses deeper PIMC simulations in combat for thorough turn planning.",
                            ),
                        };
                        ui.label(body_text(mode_desc, 12.5, MUTED));

                        ui_toggle_row(
                            ui,
                            &mut self.draft.rl_auto_update_weights,
                            tr(
                                en,
                                "앱 시작 시 최신 Spire Mentor 가중치 자동 확인 및 업데이트",
                                "Automatically check and update Spire Mentor weights on startup",
                            ),
                            true,
                        );

                        let status_line = match &coach.weight_status {
                            WeightStatus::Idle => (
                                MUTED,
                                tr(
                                    en,
                                    "설치된 로컬 가중치 없음 (자동 다운로드 또는 아래 버튼으로 받기)",
                                    "No local weights installed (auto-download or click below)",
                                )
                                .to_owned(),
                            ),
                            WeightStatus::Checking => (
                                MUTED,
                                tr(en, "최신 가중치 매니페스트 확인 중…", "Checking weight manifest…")
                                    .to_owned(),
                            ),
                            WeightStatus::Downloading {
                                net_id,
                                progress_pct,
                            } => (
                                POSITIVE,
                                if en {
                                    format!("Downloading {net_id}… {progress_pct}%")
                                } else {
                                    format!("{net_id} 가중치 다운로드 중… {progress_pct}%")
                                },
                            ),
                            WeightStatus::Ready {
                                installed_nets,
                                manifest_tag,
                            } => {
                                let tag = if manifest_tag.is_empty() {
                                    String::new()
                                } else {
                                    format!(" ({manifest_tag})")
                                };
                                let list = if installed_nets.is_empty() {
                                    "—".to_owned()
                                } else {
                                    installed_nets.join(", ")
                                };
                                (
                                    POSITIVE,
                                    if en {
                                        format!("Weights ready: {list}{tag}")
                                    } else {
                                        format!("가중치 준비됨: {list}{tag}")
                                    },
                                )
                            }
                            WeightStatus::Failed(err) => (
                                CAUTION,
                                if en {
                                    format!("Weight update failed: {err}")
                                } else {
                                    format!("가중치 업데이트 실패: {err}")
                                },
                            ),
                        };
                        let checking = matches!(
                            coach.weight_status,
                            WeightStatus::Checking | WeightStatus::Downloading { .. }
                        );
                        item_card(
                            ui,
                            FrameTone::Iron,
                            false,
                            egui::Margin::symmetric(12, 10),
                            |ui| {
                                ui.horizontal(|ui| {
                                    if checking {
                                        ui.spinner();
                                    }
                                    ui.label(body_text(status_line.1, 12.5, status_line.0));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui_button(
                                                ui,
                                                tr(en, "가중치 확인", "Check weights"),
                                                FrameTone::Iron,
                                                !checking,
                                            )
                                            .clicked()
                                            {
                                                coach.check_weight_updates();
                                            }
                                        },
                                    );
                                });
                            },
                        );
                    }
                    RlEngineKind::SpireNet => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(tr(en, "추론 장치", "Inference device")).color(MUTED),
                            );
                            for dev in SpireNetDevice::ALL {
                                if ui_tab_button(
                                    ui,
                                    dev.label(en),
                                    self.draft.spirenet_device == dev,
                                )
                                .clicked()
                                {
                                    self.draft.spirenet_device = dev;
                                }
                            }
                        });
                        if cfg!(target_os = "macos") {
                            ui.label(body_text(
                                tr(
                                    en,
                                    "macOS(Apple Silicon)에서는 단일 프레임 추론 시 'CPU 전용'이 모델 로딩(~0.3초 vs MPS ~4.7초) 및 응답 지연이 더 안정적일 수 있습니다.",
                                    "On Apple Silicon macOS, 'CPU only' often loads faster (~0.3s vs ~4.7s MPS) with lower single-frame sync overhead.",
                                ),
                                12.0,
                                DIM,
                            ));
                        }
                        let shared_path = discover_spireadvisor_models_dir();
                        let share_label = if let Some(ref p) = shared_path {
                            if en {
                                format!(
                                    "Reuse existing SpireAdvisor models folder ({})",
                                    p.display()
                                )
                            } else {
                                format!("기존 SpireAdvisor 모델 폴더 자동 공유 ({})", p.display())
                            }
                        } else {
                            tr(
                                en,
                                "기존 SpireAdvisor 모델 폴더 자동 공유 (설치 시 중복 다운로드 생략)",
                                "Automatically reuse existing SpireAdvisor models folder if installed",
                            )
                            .to_owned()
                        };
                        ui_toggle_row(
                            ui,
                            &mut self.draft.share_spireadvisor_models,
                            &share_label,
                            true,
                        );

                        if coach.spireadvisor_conflict {
                            ui_bar_note(
                                ui,
                                CAUTION,
                                tr(
                                    en,
                                    "게임에 SpireAdvisor 모드가 함께 로드되어 있습니다. 중복 오버레이/훅을 피하려면 둘 중 하나만 활성화하세요.",
                                    "SpireAdvisor mod is also loaded in-game. Disable one mod to avoid duplicate overlays.",
                                ),
                                CAUTION,
                            );
                        }

                        // Live SpireNet sidecar status
                        let (sn_color, sn_text, sn_spin) = match &coach.spirenet_status {
                            SpireNetStatus::Stopped => (
                                MUTED,
                                tr(
                                    en,
                                    "대기 중 (설정 저장 시 로컬 SpireNet 추론 서버가 자동 시작됩니다)",
                                    "Stopped (save settings to start the local SpireNet server)",
                                )
                                .to_owned(),
                                false,
                            ),
                            SpireNetStatus::Bootstrapping { stage } => (
                                POSITIVE,
                                if en {
                                    format!("Preparing SpireNet server: {stage}")
                                } else {
                                    format!("SpireNet 서버 준비 중: {stage}")
                                },
                                true,
                            ),
                            SpireNetStatus::NoModels { models_dir, .. } => (
                                CAUTION,
                                if en {
                                    format!("No .pt models found in {models_dir}. Download below.")
                                } else {
                                    format!("설치된 .pt 모델이 없습니다 ({models_dir}). 아래에서 내려받으세요.")
                                },
                                false,
                            ),
                            SpireNetStatus::Downloading {
                                character,
                                progress_pct,
                            } => (
                                POSITIVE,
                                if en {
                                    format!("Downloading {character} v2.2 model… {progress_pct}%")
                                } else {
                                    format!("{character} v2.2 모델 다운로드 중… {progress_pct}%")
                                },
                                true,
                            ),
                            SpireNetStatus::Ready {
                                port,
                                model_file,
                                device,
                                available_count,
                                shared_count,
                                ..
                            } => (
                                POSITIVE,
                                if en {
                                    format!(
                                        "Ready (port {port} · {device} · {model_file} · {available_count} model(s), {shared_count} shared)"
                                    )
                                } else {
                                    format!(
                                        "준비됨 (포트 {port} · {device} · {model_file} · 모델 {available_count}개, 공유 {shared_count}개)"
                                    )
                                },
                                false,
                            ),
                            SpireNetStatus::Failed { message, .. } => (
                                CAUTION,
                                if en {
                                    format!("SpireNet error: {message}")
                                } else {
                                    format!("SpireNet 오류: {message}")
                                },
                                false,
                            ),
                        };
                        ui.horizontal_wrapped(|ui| {
                            if sn_spin {
                                ui.spinner();
                            }
                            ui.label(body_text(sn_text, 13.0, sn_color));
                        });
                        let failed_same = matches!(
                            &coach.spirenet_status,
                            SpireNetStatus::Failed { message, .. }
                                if message == &coach.spirenet_download_note
                        );
                        if !coach.spirenet_downloading
                            && !coach.spirenet_download_note.is_empty()
                            && !failed_same
                        {
                            ui.label(body_text(&coach.spirenet_download_note, 12.0, POSITIVE));
                        }

                        let discovered =
                            discover_models(coach.data_dir(), self.draft.share_spireadvisor_models);
                        let missing_count = V22_CATALOG
                            .iter()
                            .filter(|entry| find_catalog_model(&discovered, entry).is_none())
                            .count();
                        ui.horizontal_wrapped(|ui| {
                            let (dl_label, dl_tone, dl_enabled) = if coach.spirenet_downloading {
                                (
                                    tr(en, "다운로드 중…", "Downloading…").to_owned(),
                                    FrameTone::Gold,
                                    false,
                                )
                            } else if missing_count == 0 {
                                (
                                    if en {
                                        format!(
                                            "All v2.2 models installed ({}/{})",
                                            V22_CATALOG.len(),
                                            V22_CATALOG.len()
                                        )
                                    } else {
                                        format!(
                                            "모든 v2.2 모델 설치됨 ({}/{})",
                                            V22_CATALOG.len(),
                                            V22_CATALOG.len()
                                        )
                                    },
                                    FrameTone::Iron,
                                    false,
                                )
                            } else {
                                (
                                    if en {
                                        format!("Download missing v2.2 models ({missing_count})")
                                    } else {
                                        format!(
                                            "미설치 모델 전체 다운로드 (v2.2 · {missing_count}개)"
                                        )
                                    },
                                    FrameTone::Gold,
                                    !coach.is_offline(),
                                )
                            };
                            if ui_button(ui, &dl_label, dl_tone, dl_enabled).clicked() {
                                coach.download_all_spirenet_models(
                                    self.draft.share_spireadvisor_models,
                                );
                            }
                            if ui_button(
                                ui,
                                tr(en, "서버 재시작", "Restart server"),
                                FrameTone::Iron,
                                coach.settings.rl_engine == RlEngineKind::SpireNet,
                            )
                            .clicked()
                            {
                                coach.restart_spirenet();
                            }
                        });

                        // Per-character v2.2 model inventory
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(if en {
                                format!(
                                    "Models folder: {}",
                                    spirenet_models_dir(coach.data_dir()).display()
                                )
                            } else {
                                format!(
                                    "모델 폴더: {}",
                                    spirenet_models_dir(coach.data_dir()).display()
                                )
                            })
                            .size(11.5)
                            .color(DIM),
                        );
                        for entry in &V22_CATALOG {
                            let found_v22 = find_catalog_model(&discovered, entry);
                            let has_older = found_v22.is_none()
                                && find_character_model(&discovered, entry.character).is_some();
                            item_card(
                                ui,
                                FrameTone::Iron,
                                false,
                                egui::Margin::symmetric(12, 7),
                                |ui| {
                                    ui.horizontal(|ui| {
                                        let name = if en { entry.label_en } else { entry.label_ko };
                                        ui.label(
                                            RichText::new(name).font(bold_font(12.5)).color(INK),
                                        );
                                        ui.label(
                                            RichText::new(entry.arch_label)
                                                .font(mono_font(11.0))
                                                .color(DIM),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| match found_v22 {
                                                Some(m)
                                                    if m.source
                                                        == ModelSource::SharedSpireAdvisor =>
                                                {
                                                    ui.colored_label(
                                                        POSITIVE,
                                                        tr(en, "v2.2 공유됨", "v2.2 Shared"),
                                                    );
                                                }
                                                Some(_) => {
                                                    ui.colored_label(
                                                        POSITIVE,
                                                        tr(en, "v2.2 설치됨", "v2.2 Installed"),
                                                    );
                                                }
                                                None => {
                                                    let label = if has_older {
                                                        if en {
                                                            format!(
                                                                "Update v2.2 (~{} MB)",
                                                                entry.approx_mb
                                                            )
                                                        } else {
                                                            format!(
                                                                "v2.2 업데이트 (~{} MB)",
                                                                entry.approx_mb
                                                            )
                                                        }
                                                    } else if en {
                                                        format!(
                                                            "Download (~{} MB)",
                                                            entry.approx_mb
                                                        )
                                                    } else {
                                                        format!(
                                                            "다운로드 (~{} MB)",
                                                            entry.approx_mb
                                                        )
                                                    };
                                                    if ui_button(
                                                        ui,
                                                        &label,
                                                        if has_older {
                                                            FrameTone::Gold
                                                        } else {
                                                            FrameTone::Iron
                                                        },
                                                        !coach.spirenet_downloading
                                                            && !coach.is_offline(),
                                                    )
                                                    .clicked()
                                                    {
                                                        coach.download_spirenet_character(
                                                            entry.character,
                                                        );
                                                    }
                                                    if has_older {
                                                        ui.colored_label(
                                                            CAUTION,
                                                            tr(en, "구버전", "Outdated"),
                                                        );
                                                    }
                                                }
                                            },
                                        );
                                    });
                                },
                            );
                        }
                    }
                }
            },
        );

        if self.draft.rl_engine == RlEngineKind::SpireNet {
            ui.add_space(12.0);
            super::super::show_spirenet_log_panel(ui, coach, en, 190.0);
        }

        ui.add_space(12.0);
        let ready = self
            .draft
            .profile(&self.draft.ai_profile)
            .is_ok_and(|p| coach.profile_has_key(p));
        let key_meta = if ready {
            (tr(en, "키 준비됨", "Key ready"), POSITIVE)
        } else {
            (tr(en, "키 미등록", "Key missing"), CAUTION)
        };
        section_box_with_meta(
            ui,
            tr(
                en,
                "AI 설명 · 멀티플레이 자동 추천",
                "AI explanation & co-op auto advice",
            ),
            Some(key_meta),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui_toggle_row(
                    ui,
                    &mut self.draft.ai_enabled,
                    tr(
                        en,
                        "수동 AI 설명·추천 사용 (Opt+Shift+R)",
                        "Enable manual AI explanation (Opt+Shift+R)",
                    ),
                    true,
                );
                ui_toggle_row(
                    ui,
                    &mut self.draft.coop_auto_ai,
                    tr(
                        en,
                        "멀티플레이(협동) 비전투 화면 자동 AI 추천",
                        "Co-op non-combat auto AI (rewards, shop, map, events)",
                    ),
                    self.draft.ai_enabled,
                );
                egui::Grid::new("ai_roles")
                    .num_columns(2)
                    .spacing([14., 8.])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            icons::show(ui, UiIcon::AiStrategist, 15.0);
                            ui.label(
                                RichText::new(tr(en, "활성 AI 프로필", "Active AI profile"))
                                    .size(12.5)
                                    .color(MUTED),
                            );
                        });
                        self.profile_combo(ui, "ai_profile", en);
                        ui.end_row();
                    });
                let shortcut_hint = if cfg!(target_os = "macos") {
                    "Option+Shift+R"
                } else {
                    "Alt+Shift+R"
                };
                let coop_desc = if en {
                    format!(
                        "Solo screens remain manual-only ({shortcut_hint}). Co-op disables combat AI and analyzes teammates' decks, relics, and potions on non-combat screens."
                    )
                } else {
                    format!(
                        "솔로 화면은 수동 호출({shortcut_hint})만 사용합니다. 협동전에서는 전투 AI를 끄고 아군 덱·유물·포션을 포함해 비전투 화면을 자동 분석합니다."
                    )
                };
                ui.label(body_text(coop_desc, 12.0, DIM));
                if self.draft.ai_enabled && !ready {
                    ui_bar_note(
                        ui,
                        CAUTION,
                        tr(
                            en,
                            "AI 프로필에 쓸 API 키가 없습니다. 왼쪽 API 키에서 저장하세요.",
                            "The AI profile has no API key. Save one under API keys.",
                        ),
                        CAUTION,
                    );
                }
            },
        );
    }

    fn key_page(&mut self, ui: &mut egui::Ui, coach: &mut Coach, provider: &'static str, en: bool) {
        let name = provider_name(provider);
        let saved = coach.provider_has_key(provider);
        let masked_preview = if saved {
            coach.masked_provider_key(provider)
        } else {
            None
        };
        let storage_display = coach.key_storage_display(&format!("{provider}.txt"));
        let users: Vec<String> = self
            .draft
            .key_users(provider)
            .iter()
            .map(|p| p.name.clone())
            .collect();
        section_box(
            ui,
            &format!("{name} {}", tr(en, "공용 API 키", "shared API key")),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui_ledger_row(
                    ui,
                    tr(en, "상태", "Status"),
                    if saved {
                        tr(en, "이 기기에 키 저장됨", "Key saved on this device")
                    } else {
                        tr(en, "저장된 키 없음", "No key saved")
                    },
                    if saved { POSITIVE } else { MUTED },
                );
                if let Some(preview) = &masked_preview {
                    ui_ledger_row(ui, tr(en, "등록된 키", "Saved key"), preview, INK);
                }
                let users_text = if users.is_empty() {
                    tr(en, "없음", "None").to_owned()
                } else {
                    users.join(", ")
                };
                ui_ledger_row(
                    ui,
                    tr(en, "사용 중인 프로필", "Used by"),
                    &users_text,
                    if users.is_empty() { DIM } else { MUTED },
                );
                ui_ledger_row(ui, tr(en, "저장 위치", "Storage"), &storage_display, MUTED);
                if let Some(url) = provider_keys_url(provider) {
                    ui.hyperlink_to(
                        RichText::new(format!(
                            "{name} {}",
                            tr(en, "API 키 발급 페이지 열기", "API keys dashboard")
                        ))
                        .color(GOLD),
                        url,
                    );
                }

                ui.add_space(4.0);
                let input = ui.add(
                    singleline_input(
                        &mut self.provider_key,
                        tr(en, "새 키를 붙여 넣으세요", "Paste a new key"),
                        f32::INFINITY,
                    )
                    .password(true),
                );
                if input.changed() {
                    coach.clear_profile_test();
                    self.confirm_delete_provider_key = false;
                }
                let busy = matches!(
                    coach.profile_connection,
                    ProfileConnection::Testing | ProfileConnection::FetchingModels
                );
                let mut probe = Profile::new();
                probe.provider = provider.into();
                probe.model = Profile::default_model(provider).into();
                ui.horizontal_wrapped(|ui| {
                    let typed = !self.provider_key.trim().is_empty();
                    if ui_button(ui, tr(en, "키 저장", "Save key"), FrameTone::Gold, typed)
                        .clicked()
                    {
                        self.notice = match coach.set_provider_key(provider, &self.provider_key) {
                            Ok(()) => {
                                self.provider_key.clear();
                                tr(en, "키를 저장했습니다.", "Key saved.").into()
                            }
                            Err(e) => e,
                        };
                    }
                    if ui_button(
                        ui,
                        tr(en, "연결 테스트", "Test connection"),
                        FrameTone::Iron,
                        !busy && (typed || saved),
                    )
                    .clicked()
                    {
                        let _ = coach.test_draft(&probe, &self.provider_key);
                    }
                    if saved {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = if self.confirm_delete_provider_key {
                                tr(en, "삭제 확인", "Confirm deletion")
                            } else {
                                tr(en, "키 삭제", "Delete key")
                            };
                            if ui_button(ui, label, FrameTone::Crimson, true).clicked() {
                                if self.confirm_delete_provider_key {
                                    self.confirm_delete_provider_key = false;
                                    self.notice = coach
                                        .set_provider_key(provider, "")
                                        .map(|_| {
                                            tr(en, "키를 삭제했습니다.", "Key deleted.").into()
                                        })
                                        .unwrap_or_else(|e| e);
                                } else {
                                    self.confirm_delete_provider_key = true;
                                }
                            }
                        });
                    }
                });
                if self.confirm_delete_provider_key && !users.is_empty() {
                    ui_bar_note(
                        ui,
                        CAUTION,
                        &format!(
                            "{} {}",
                            users.len(),
                            tr(
                                en,
                                "개 프로필이 이 키를 잃습니다.",
                                "profile(s) will lose this key."
                            )
                        ),
                        CAUTION,
                    );
                }
                connection_status(ui, coach, en);
            },
        );
    }

    fn profile_page(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        let Some(index) = self
            .draft
            .profiles
            .iter()
            .position(|p| p.id == self.selected)
        else {
            self.ai_page = AiPage::Roles;
            return;
        };
        let is_active_profile = self.draft.ai_profile == self.selected;
        let profile_dirty = coach.settings.profile(&self.selected).ok()
            != Some(&self.draft.profiles[index])
            || !self.key.trim().is_empty()
            || coach.settings.ai_profile != self.draft.ai_profile;
        let mut delete = false;
        let mut fetch_models = false;
        section_box(ui, tr(en, "프로필", "Profile"), FrameTone::Iron, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            // Active profile status / quick activation bar
            ui.horizontal_wrapped(|ui| {
                if is_active_profile {
                    icons::show(ui, UiIcon::AiStrategist, 16.0);
                    ui.label(
                        RichText::new(tr(
                            en,
                            "현재 활성 AI 설명 프로필입니다.",
                            "Currently active AI explanation profile.",
                        ))
                        .font(bold_font(13.0))
                        .color(GOLD),
                    );
                } else {
                    ui.label(
                        RichText::new(tr(
                            en,
                            "대기 프로필 (활성화하면 AI 설명에 사용됩니다)",
                            "Inactive profile (activate to use for AI explanations)",
                        ))
                        .size(12.5)
                        .color(MUTED),
                    );
                    if ui_button(
                        ui,
                        tr(en, "활성 프로필로 지정", "Set as active"),
                        FrameTone::Iron,
                        true,
                    )
                    .clicked()
                    {
                        self.draft.ai_profile = self.selected.clone();
                    }
                }
            });
            ui_divider(ui, FrameTone::Iron);

            let busy = matches!(
                coach.profile_connection,
                ProfileConnection::Testing | ProfileConnection::FetchingModels
            );
            let field_w = (ui.available_width() - 160.0).clamp(180.0, 380.0);
            let p = &mut self.draft.profiles[index];
            egui::Grid::new("profile_fields")
                .num_columns(2)
                .spacing([16., 10.])
                .show(ui, |ui| {
                    ui.label(RichText::new(tr(en, "이름", "Name")).color(MUTED));
                    ui.add(singleline_input(
                        &mut p.name,
                        tr(en, "프로필 이름", "Profile name"),
                        field_w,
                    ));
                    ui.end_row();

                    ui.label(RichText::new(tr(en, "제공자", "Provider")).color(MUTED));
                    let old = p.provider.clone();
                    ComboBox::from_id_salt("provider")
                        .width(180.0)
                        .selected_text(provider_name(&p.provider))
                        .show_ui(ui, |ui| {
                            for (id, name) in PROVIDERS {
                                ui.selectable_value(&mut p.provider, id.into(), name);
                            }
                        });
                    ui.end_row();
                    if old != p.provider {
                        p.key_ref.clear();
                        p.model = Profile::default_model(&p.provider).into();
                        p.thinking.clear();
                        p.effort.clear();
                        self.key.clear();
                        self.confirm_delete_key = false;
                        coach.models.clear();
                        coach.clear_profile_test();
                    }

                    let previous_model = p.model.clone();
                    ui.label(RichText::new(tr(en, "모델 ID", "Model ID")).color(MUTED));
                    ui.horizontal(|ui| {
                        let model_w = (field_w - 134.0).max(140.0);
                        ui.add(singleline_input(
                            &mut p.model,
                            tr(en, "예: gpt-5.4", "e.g. gpt-5.4"),
                            model_w,
                        ));
                        if ui_button(
                            ui,
                            tr(en, "모델 목록 조회", "Fetch models"),
                            FrameTone::Iron,
                            !busy,
                        )
                        .clicked()
                        {
                            fetch_models = true;
                        }
                    });
                    ui.end_row();

                    if !coach.models.is_empty() {
                        ui.label(
                            RichText::new(tr(en, "모델 목록", "Available models")).color(MUTED),
                        );
                        ComboBox::from_id_salt("remote_models")
                            .width(field_w)
                            .selected_text(tr(en, "모델 선택", "Choose model"))
                            .show_ui(ui, |ui| {
                                for model in &coach.models {
                                    ui.selectable_value(&mut p.model, model.clone(), model);
                                }
                            });
                        ui.end_row();
                    }

                    let efforts = p.efforts();
                    if previous_model != p.model && !efforts.contains(&p.effort.as_str()) {
                        p.effort.clear();
                    }
                    if !efforts.is_empty() {
                        ui.label(
                            RichText::new(tr(en, "추론 강도", "Reasoning effort")).color(MUTED),
                        );
                        ComboBox::from_id_salt("effort")
                            .width(180.0)
                            .selected_text(effort_label(&p.effort, en))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut p.effort,
                                    String::new(),
                                    effort_label("", en),
                                );
                                for &v in efforts {
                                    ui.selectable_value(
                                        &mut p.effort,
                                        v.into(),
                                        effort_label(v, en),
                                    );
                                }
                            });
                        ui.end_row();
                    }
                    if p.provider == "anthropic" {
                        ui.label(RichText::new(tr(en, "사고 모드", "Thinking mode")).color(MUTED));
                        ComboBox::from_id_salt("thinking")
                            .width(180.0)
                            .selected_text(thinking_label(&p.thinking, en))
                            .show_ui(ui, |ui| {
                                for v in ["", "disabled", "adaptive", "between_tools"] {
                                    ui.selectable_value(
                                        &mut p.thinking,
                                        v.into(),
                                        thinking_label(v, en),
                                    );
                                }
                            });
                        ui.end_row();
                    }
                    ui.label(
                        RichText::new(tr(en, "최대 응답 토큰", "Max output tokens")).color(MUTED),
                    );
                    ui.add(
                        egui::DragValue::new(&mut p.max_tokens)
                            .range(64..=16384)
                            .speed(64.),
                    );
                    ui.end_row();

                    ui.label(RichText::new(tr(en, "API 키", "API key")).color(MUTED));
                    let shared = p.key_ref.is_empty() || p.key_ref == p.provider;
                    let mut dedicated = !shared;
                    ui.horizontal_wrapped(|ui| {
                        let has_shared = coach.provider_has_key(&p.provider);
                        let shared_label = format!(
                            "{} {}{}",
                            tr(en, "공용", "Shared"),
                            provider_name(&p.provider),
                            if has_shared {
                                tr(en, " (등록됨)", " (saved)")
                            } else {
                                tr(en, " (미등록)", " (none)")
                            }
                        );
                        ui.radio_value(&mut dedicated, false, shared_label);
                        ui.radio_value(&mut dedicated, true, tr(en, "이 프로필 전용", "Dedicated"));
                    });
                    ui.end_row();
                    if dedicated == shared {
                        p.key_ref = if dedicated {
                            format!("{}-{}", p.provider, p.id)
                        } else {
                            String::new()
                        };
                        self.key.clear();
                        self.confirm_delete_key = false;
                        coach.clear_profile_test();
                    }
                });

            let edited = p.clone();
            if fetch_models {
                self.notice.clear();
                let _ = coach.list_draft(&edited, &self.key);
            }
            let dedicated = !(edited.key_ref.is_empty() || edited.key_ref == edited.provider);
            let saved_key = coach.profile_has_key(&edited);
            if dedicated {
                let input = ui.add(
                    singleline_input(
                        &mut self.key,
                        if saved_key {
                            tr(
                                en,
                                "전용 키 저장됨 · 바꿀 때만 입력",
                                "Dedicated key saved · enter only to replace",
                            )
                        } else {
                            tr(en, "전용 키 입력", "Enter a dedicated key")
                        },
                        f32::INFINITY,
                    )
                    .password(true),
                );
                if input.changed() {
                    coach.clear_profile_test();
                    self.confirm_delete_key = false;
                }
            } else if !saved_key {
                ui_bar_note(
                    ui,
                    CAUTION,
                    tr(
                        en,
                        "공용 키가 없습니다. 왼쪽 API 키에서 저장하세요.",
                        "No shared key yet. Save one under API keys.",
                    ),
                    CAUTION,
                );
            }

            let mut remove_key = false;
            ui_divider(ui, FrameTone::Iron);
            ui.horizontal_wrapped(|ui| {
                if ui_button(
                    ui,
                    tr(en, "프로필 저장", "Save profile"),
                    FrameTone::Gold,
                    profile_dirty,
                )
                .clicked()
                {
                    self.save(coach, en);
                }
                if ui_button(
                    ui,
                    tr(en, "연결 테스트", "Test connection"),
                    FrameTone::Iron,
                    !busy && (saved_key || !self.key.trim().is_empty()),
                )
                .clicked()
                {
                    self.notice.clear();
                    let _ = coach.test_draft(&edited, &self.key);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let deletable = self.draft.profiles.len() > 1;
                    let del_label = if self.confirm_delete_profile {
                        tr(en, "프로필 삭제 확인", "Confirm delete")
                    } else {
                        tr(en, "프로필 삭제", "Delete profile")
                    };
                    if ui_button(ui, del_label, FrameTone::Crimson, deletable).clicked() {
                        if self.confirm_delete_profile {
                            delete = true;
                            self.confirm_delete_profile = false;
                        } else {
                            self.confirm_delete_profile = true;
                        }
                    }
                    if dedicated && saved_key {
                        let label = if self.confirm_delete_key {
                            tr(en, "키 삭제 확인", "Confirm key delete")
                        } else {
                            tr(en, "전용 키 삭제", "Delete key")
                        };
                        if ui_button(ui, label, FrameTone::Crimson, true).clicked() {
                            remove_key = self.confirm_delete_key;
                            self.confirm_delete_key = !self.confirm_delete_key;
                        }
                    }
                });
            });
            if remove_key {
                coach.clear_profile_test();
                self.notice = coach
                    .remove_profile_key(&edited)
                    .map(|_| tr(en, "키를 삭제했습니다.", "Key deleted.").into())
                    .unwrap_or_else(|e| e);
            }
            connection_status(ui, coach, en);
        });
        if delete {
            let id = self.selected.clone();
            self.draft.profiles.retain(|p| p.id != id);
            let first = self.draft.profiles[0].id.clone();
            if self.draft.ai_profile == id {
                self.draft.ai_profile = first.clone();
            }
            self.notice = tr(
                en,
                "프로필을 지웠습니다. 하단 '설정 저장'을 눌러 반영하세요.",
                "Profile removed. Click Save settings below to apply.",
            )
            .into();
            self.select(first);
            self.ai_page = AiPage::Roles;
        }
    }
}

fn connection_status(ui: &mut egui::Ui, coach: &Coach, en: bool) {
    match &coach.profile_connection {
        ProfileConnection::Idle => {}
        ProfileConnection::Testing => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr(en, "AI 연결 테스트 중…", "Testing AI connection…"));
            });
        }
        ProfileConnection::FetchingModels => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr(en, "모델 목록 조회 중…", "Fetching model list…"));
            });
        }
        ProfileConnection::Finished(Ok(message)) => {
            ui.label(body_text(message, 13.0, POSITIVE));
        }
        ProfileConnection::Finished(Err(message)) => {
            ui.label(body_text(message, 13.0, CAUTION));
        }
    }
}

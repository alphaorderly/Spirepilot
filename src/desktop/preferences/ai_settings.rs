//! AI settings tab: a sidebar of roles, provider keys and profiles beside the selected page.

use super::super::{
    icons::{self, UiIcon},
    style_kit::{section_box, ui_bar_note, ui_button, ui_tab_button, FrameTone},
    theme::{tr, CAUTION, DIM, MUTED, POSITIVE},
};
use super::Preferences;
use crate::coach::{Coach, Profile, ProfileConnection, PROVIDERS};
use crate::rl::{
    spirenet_weights::{
        discover_models, discover_spireadvisor_models_dir, models_dir as spirenet_models_dir,
        ModelSource, V22_CATALOG,
    },
    RlEngineKind, RlSearchMode, SpireNetDevice, SpireNetStatus, WeightStatus,
};
use eframe::egui::{self, ComboBox, RichText, TextEdit};

/// What the AI tab shows beside its sidebar. The selected profile lives in `Preferences::selected`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AiPage {
    Roles,
    Key(&'static str),
    Profile,
}

const SIDEBAR_WIDTH: f32 = 220.0;
const NARROW: f32 = 640.0;

fn provider_name(id: &str) -> &'static str {
    PROVIDERS
        .iter()
        .find(|(p, _)| *p == id)
        .map(|(_, name)| *name)
        .unwrap_or("?")
}

impl Preferences {
    pub(super) fn ai_settings(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        if ui.available_width() < NARROW {
            self.ai_sidebar(ui, coach, en);
            ui.separator();
            self.ai_page(ui, coach, en);
            return;
        }
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(SIDEBAR_WIDTH);
                self.ai_sidebar(ui, coach, en);
            });
            ui.separator();
            ui.vertical(|ui| self.ai_page(ui, coach, en));
        });
    }

    fn open_page(&mut self, page: AiPage, coach: &mut Coach) {
        if self.ai_page != page {
            self.ai_page = page;
            self.provider_key.clear();
            self.confirm_delete_provider_key = false;
            self.notice.clear();
            coach.models.clear();
            coach.clear_profile_test();
        }
    }

    fn ai_sidebar(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let heading = |ui: &mut egui::Ui, text: &str| {
            ui.add_space(16.0);
            ui.label(RichText::new(text).size(12.5).color(DIM));
            ui.add_space(2.0);
        };
        if ui
            .selectable_label(
                self.ai_page == AiPage::Roles,
                tr(en, "RL 엔진 · AI 설명", "RL Engine & AI"),
            )
            .clicked()
        {
            self.open_page(AiPage::Roles, coach);
        }

        heading(ui, tr(en, "API 키", "API keys"));
        for (id, name) in PROVIDERS {
            let saved = coach.provider_has_key(id);
            let users = self.draft.key_users(id).len();
            let label = match (saved, users) {
                (true, 0) => name.to_string(),
                (true, n) => format!("{name} · {n}"),
                (false, _) => format!("– {name}"),
            };
            let text = RichText::new(label).color(if saved { POSITIVE } else { MUTED });
            let clicked = ui.horizontal(|ui| {
                if saved {
                    icons::show(ui, UiIcon::CheckMark, 13.0);
                }
                ui.selectable_label(self.ai_page == AiPage::Key(id), text).clicked()
            }).inner;
            if clicked {
                self.open_page(AiPage::Key(id), coach);
            }
        }

        ui.horizontal(|ui| {
            heading(ui, tr(en, "프로필", "Profiles"));
            if ui.small_button("+").on_hover_text(tr(en, "새 프로필", "New profile")).clicked() {
                let mut p = Profile::new();
                p.name = tr(en, "새 프로필", "New profile").into();
                let id = p.id.clone();
                self.draft.profiles.push(p);
                self.open_profile(id, coach);
            }
        });
        let mut action = None;
        for p in &self.draft.profiles {
            let is_active = p.id == self.draft.ai_profile;
            let mut label = p.name.clone();
            if coach.settings.profile(&p.id).ok() != Some(p) {
                label.push_str("  •");
            }
            let selected = self.ai_page == AiPage::Profile && self.selected == p.id;
            let row = ui.horizontal(|ui| {
                let r = ui
                    .selectable_label(selected, label)
                    .on_hover_text(format!("{} · {}", provider_name(&p.provider), p.model));
                if is_active {
                    icons::show(ui, UiIcon::AiStrategist, 14.0)
                        .on_hover_text(tr(en, "AI 설명 프로필", "AI explanation profile"));
                }
                r
            }).inner;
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
    }

    fn open_profile(&mut self, id: String, coach: &mut Coach) {
        if self.selected != id {
            coach.models.clear();
            coach.clear_profile_test();
        }
        self.select(id);
        self.open_page(AiPage::Profile, coach);
    }

    fn ai_page(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        match self.ai_page {
            AiPage::Roles => self.roles_page(ui, coach, en),
            AiPage::Key(provider) => self.key_page(ui, coach, provider, en),
            AiPage::Profile => self.profile_page(ui, coach, en),
        }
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
        ComboBox::from_id_salt(salt).selected_text(shown).show_ui(ui, |ui| {
            for p in &self.draft.profiles {
                ui.selectable_value(&mut chosen, p.id.clone(), format!("{} · {}", p.name, p.model));
            }
        });
        if chosen != current {
            self.draft.ai_profile = chosen;
        }
    }

    fn roles_page(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        section_box(
            ui,
            tr(en, "로컬 RL 엔진 (선택형)", "Local RL Engine"),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr(en, "엔진 선택", "Active engine")).color(MUTED));
                    for kind in RlEngineKind::ALL {
                        if ui_tab_button(ui, kind.label(en), self.draft.rl_engine == kind).clicked()
                        {
                            self.draft.rl_engine = kind;
                        }
                    }
                });
                let engine_desc = match self.draft.rl_engine {
                    RlEngineKind::SpireMentor => tr(
                        en,
                        "순수 Rust 내장 엔진(Python 불필요, RAM ~60MB, 4~13ms). 전투 PIMC MCTS 탐색·킬각·지도 전체 경로를 지원합니다.",
                        "Embedded pure-Rust engine (zero Python, ~60 MB RAM, 4-13 ms). Supports combat PIMC MCTS, lethal lines, and full map routes.",
                    ),
                    RlEngineKind::SpireNet => tr(
                        en,
                        "캐릭터별 20~28M 전용 모델(v2.2 / Calc6r6, A10 통합 91.8% 승률). 실시간 승률 P(Win), 국면 가치 V, 전투 후 예상 HP, 엔트로피를 제공합니다.",
                        "Per-character 20-28M specialist models (v2.2 / Calc6r6, 91.8% A10 aggregate WR). Provides live P(Win), state value V, post-combat HP, and entropy.",
                    ),
                };
                ui.label(RichText::new(engine_desc).size(12.5).color(MUTED));

                ui.checkbox(
                    &mut self.draft.rl_enabled,
                    tr(
                        en,
                        "로컬 RL 추천 자동 실행 (오프라인 · API 비용 0원)",
                        "Auto-run local RL recommendations (offline, zero API cost)",
                    ),
                );
                ui.add_enabled(
                    self.draft.rl_enabled,
                    egui::Checkbox::new(
                        &mut self.draft.combat_rl_enabled,
                        tr(
                            en,
                            "전투 중 RL 추천 사용 (끄면 보상·상점·지도 등 비전투만 추천)",
                            "Enable RL recommendations in combat (keeps non-combat on when off)",
                        ),
                    ),
                );
                ui.checkbox(
                    &mut self.draft.show_topbar_winrate,
                    tr(
                        en,
                        "게임 상단 바에 실시간 승률 P(Win) 상시 표시 (추천 꺼도 유지 가능)",
                        "Show live P(Win) badge in game top bar (can stay on when recommendations are off)",
                    ),
                );
                ui.checkbox(
                    &mut self.draft.show_detailed_metrics,
                    tr(
                        en,
                        "상세 메트릭(확률·Δlogit·V·엔트로피) 기본 펼치기",
                        "Expand detailed RL metrics (prob, Δlogit, V, entropy) by default",
                    ),
                );

                ui.separator();

                match self.draft.rl_engine {
                    RlEngineKind::SpireMentor => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(tr(en, "탐색 모드", "Search mode")).color(MUTED));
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
                        ui.label(RichText::new(mode_desc).size(12.5).color(MUTED));

                        ui.checkbox(
                            &mut self.draft.rl_auto_update_weights,
                            tr(
                                en,
                                "앱 시작 시 최신 Spire Mentor 가중치 자동 확인 및 업데이트",
                                "Automatically check and update Spire Mentor weights on startup",
                            ),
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
                        ui.horizontal_wrapped(|ui| {
                            if matches!(
                                coach.weight_status,
                                WeightStatus::Checking | WeightStatus::Downloading { .. }
                            ) {
                                ui.spinner();
                            }
                            ui.colored_label(status_line.0, status_line.1);
                        });
                        let checking = matches!(
                            coach.weight_status,
                            WeightStatus::Checking | WeightStatus::Downloading { .. }
                        );
                        if ui_button(
                            ui,
                            tr(en, "지금 가중치 업데이트 확인", "Check weight updates now"),
                            FrameTone::Iron,
                            !checking,
                        )
                        .clicked()
                        {
                            coach.check_weight_updates();
                        }
                    }
                    RlEngineKind::SpireNet => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(tr(en, "추론 장치", "Inference device")).color(MUTED));
                            for dev in SpireNetDevice::ALL {
                                if ui_tab_button(ui, dev.label(en), self.draft.spirenet_device == dev)
                                    .clicked()
                                {
                                    self.draft.spirenet_device = dev;
                                }
                            }
                        });
                        let shared_path = discover_spireadvisor_models_dir();
                        let share_label = if let Some(ref p) = shared_path {
                            if en {
                                format!("Reuse existing SpireAdvisor models folder ({})", p.display())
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
                        ui.checkbox(&mut self.draft.share_spireadvisor_models, share_label);

                        if coach.spireadvisor_conflict {
                            ui.colored_label(
                                CAUTION,
                                tr(
                                    en,
                                    "⚠ 게임에 SpireAdvisor 모드가 함께 로드되어 있습니다. 중복 오버레이/훅을 피하려면 둘 중 하나만 활성화하세요.",
                                    "⚠ SpireAdvisor mod is also loaded in-game. Disable one mod to avoid duplicate overlays.",
                                ),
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
                            ui.colored_label(sn_color, sn_text);
                        });

                        let discovered = discover_models(
                            coach.data_dir(),
                            self.draft.share_spireadvisor_models,
                        );
                        ui.horizontal_wrapped(|ui| {
                            if ui_button(
                                ui,
                                tr(en, "미설치 모델 전체 다운로드 (v2.2)", "Download all missing v2.2 models"),
                                FrameTone::Gold,
                                !coach.spirenet_downloading,
                            )
                            .clicked()
                            {
                                coach.download_all_spirenet_models();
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
                                format!("Models folder: {}", spirenet_models_dir(coach.data_dir()).display())
                            } else {
                                format!("모델 폴더: {}", spirenet_models_dir(coach.data_dir()).display())
                            })
                            .size(11.5)
                            .color(DIM),
                        );
                        for entry in &V22_CATALOG {
                            let found = discovered
                                .iter()
                                .find(|m| !m.is_dread && m.character.as_deref() == Some(entry.character));
                            ui.horizontal(|ui| {
                                let name = if en { entry.label_en } else { entry.label_ko };
                                ui.label(RichText::new(name).strong());
                                ui.label(RichText::new(entry.arch_label).size(12.0).color(DIM));
                                match found {
                                    Some(m) if m.source == ModelSource::SharedSpireAdvisor => {
                                        ui.colored_label(
                                            POSITIVE,
                                            tr(en, "SpireAdvisor 공유됨", "Shared (SpireAdvisor)"),
                                        );
                                    }
                                    Some(_) => {
                                        ui.colored_label(POSITIVE, tr(en, "설치됨", "Installed"));
                                    }
                                    None => {
                                        let label = if en {
                                            format!("Download (~{} MB)", entry.approx_mb)
                                        } else {
                                            format!("다운로드 (~{} MB)", entry.approx_mb)
                                        };
                                        if ui
                                            .add_enabled(
                                                !coach.spirenet_downloading,
                                                egui::Button::new(label).small(),
                                            )
                                            .clicked()
                                        {
                                            coach.download_spirenet_character(entry.character);
                                        }
                                    }
                                }
                            });
                        }
                    }
                }
            },
        );

        ui.add_space(12.0);
        section_box(
            ui,
            tr(
                en,
                "AI 설명 · 멀티플레이 자동 추천",
                "AI Explanation & Co-op Auto Advice",
            ),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.checkbox(
                    &mut self.draft.ai_enabled,
                    tr(en, "AI 설명·추천 사용", "Enable AI explanation & advice"),
                );
                ui.add_enabled(
                    self.draft.ai_enabled,
                    egui::Checkbox::new(
                        &mut self.draft.coop_auto_ai,
                        tr(
                            en,
                            "멀티플레이(협동) 비전투 화면에서 자동 AI 추천 (전투 제외)",
                            "Auto-run AI recommendations on co-op non-combat screens (excludes combat)",
                        ),
                    ),
                );
                egui::Grid::new("ai_roles")
                    .num_columns(2)
                    .spacing([14., 8.])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            icons::show(ui, UiIcon::AiStrategist, 16.0);
                            ui.label(tr(en, "AI 프로필", "AI Profile"));
                        });
                        self.profile_combo(ui, "ai_profile", en);
                        ui.end_row();
                    });
                ui.label(
                    RichText::new(tr(
                        en,
                        "솔로 화면에서는 버튼 또는 단축키(Opt/Alt+Shift+R)를 누를 때만 AI가 호출됩니다. 멀티플레이(협동)에서는 전투 AI 추천을 제공하지 않으며, 위 옵션을 켜면 아군의 덱·유물·포션·상태까지 함께 분석해 보상·상점·지도·이벤트·휴식 등 비전투 화면에서 AI가 자동으로 추천합니다(동일 화면 캐시·상점 묶음 추적으로 중복 호출 방지).",
                        "Solo screens remain manual-only (button or Alt/Opt+Shift+R). Co-op multiplayer disables combat AI and focuses on non-combat screens (rewards, shops, map, events, rest), incorporating teammates' decks, relics, potions, and status with caching and shop bundle tracking to avoid redundant calls.",
                    ))
                    .size(12.5)
                    .color(MUTED),
                );
                let ready = self
                    .draft
                    .profile(&self.draft.ai_profile)
                    .is_ok_and(|p| coach.profile_has_key(p));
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

        ui.add_space(8.0);
        if ui_button(
            ui,
            tr(en, "설정 저장", "Save settings"),
            FrameTone::Gold,
            true,
        )
        .clicked()
        {
            self.key.clear();
            self.save(coach, en);
        }
    }

    fn key_page(&mut self, ui: &mut egui::Ui, coach: &mut Coach, provider: &'static str, en: bool) {
        let name = provider_name(provider);
        let saved = coach.provider_has_key(provider);
        let users: Vec<String> = self.draft.key_users(provider).iter().map(|p| p.name.clone()).collect();
        section_box(ui, &format!("{name} {}", tr(en, "공용 API 키", "shared API key")), FrameTone::Iron, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(
                RichText::new(if saved { tr(en, "키 저장됨", "Key saved") } else { tr(en, "저장된 키 없음", "No key saved") })
                    .color(if saved { POSITIVE } else { MUTED }),
            );
            ui.label(
                RichText::new(if users.is_empty() {
                    tr(en, "이 키를 쓰는 프로필이 없습니다.", "No profile uses this key.").to_owned()
                } else {
                    format!("{}: {}", tr(en, "사용 중인 프로필", "Used by"), users.join(", "))
                })
                .size(12.5)
                .color(MUTED),
            );
            let input = ui.add(
                TextEdit::singleline(&mut self.provider_key)
                    .password(true)
                    .desired_width(f32::INFINITY)
                    .hint_text(tr(en, "새 키를 붙여 넣으세요", "Paste a new key")),
            );
            if input.changed() {
                coach.clear_profile_test();
                self.confirm_delete_provider_key = false;
            }
            let busy = matches!(coach.profile_connection, ProfileConnection::Testing | ProfileConnection::FetchingModels);
            let mut probe = Profile::new();
            probe.provider = provider.into();
            probe.model = Profile::default_model(provider).into();
            ui.horizontal_wrapped(|ui| {
                let typed = !self.provider_key.trim().is_empty();
                if ui_button(ui, tr(en, "키 저장", "Save key"), FrameTone::Gold, typed).clicked() {
                    self.notice = match coach.set_provider_key(provider, &self.provider_key) {
                        Ok(()) => {
                            self.provider_key.clear();
                            tr(en, "키를 저장했습니다.", "Key saved.").into()
                        }
                        Err(e) => e,
                    };
                }
                if ui_button(ui, tr(en, "연결 테스트", "Test connection"), FrameTone::Iron, !busy && (typed || saved)).clicked() {
                    let _ = coach.test_draft(&probe, &self.provider_key);
                }
                if saved {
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
                                .map(|_| tr(en, "키를 삭제했습니다.", "Key deleted.").into())
                                .unwrap_or_else(|e| e);
                        } else {
                            self.confirm_delete_provider_key = true;
                        }
                    }
                }
            });
            if self.confirm_delete_provider_key && !users.is_empty() {
                ui_bar_note(
                    ui,
                    CAUTION,
                    &format!(
                        "{} {}",
                        users.len(),
                        tr(en, "개 프로필이 이 키를 잃습니다.", "profile(s) will lose this key.")
                    ),
                    CAUTION,
                );
            }
            connection_status(ui, coach, en);
        });
    }

    fn profile_page(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        let Some(index) = self.draft.profiles.iter().position(|p| p.id == self.selected) else {
            self.ai_page = AiPage::Roles;
            return;
        };
        let mut delete = false;
        section_box(ui, tr(en, "프로필", "Profile"), FrameTone::Iron, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let p = &mut self.draft.profiles[index];
            egui::Grid::new("profile_fields").num_columns(2).spacing([14., 8.]).show(ui, |ui| {
                ui.label(tr(en, "이름", "Name"));
                ui.text_edit_singleline(&mut p.name);
                ui.end_row();
                ui.label(tr(en, "제공자", "Provider"));
                let old = p.provider.clone();
                ComboBox::from_id_salt("provider").selected_text(provider_name(&p.provider)).show_ui(ui, |ui| {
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
                ui.label(tr(en, "모델 ID", "Model ID"));
                ui.text_edit_singleline(&mut p.model);
                ui.end_row();
                if !coach.models.is_empty() {
                    ui.label(tr(en, "모델 목록", "Available models"));
                    ComboBox::from_id_salt("remote_models")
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
                    ui.label(tr(en, "추론 강도", "Reasoning effort"));
                    let default = tr(en, "모델 기본값", "Model default");
                    ComboBox::from_id_salt("effort")
                        .selected_text(if p.effort.is_empty() { default } else { &p.effort })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut p.effort, String::new(), default);
                            for &v in efforts {
                                ui.selectable_value(&mut p.effort, v.into(), v);
                            }
                        });
                    ui.end_row();
                }
                if p.provider == "anthropic" {
                    ui.label(tr(en, "사고 모드", "Thinking mode"));
                    let default = tr(en, "모델 기본값", "Model default");
                    ComboBox::from_id_salt("thinking")
                        .selected_text(if p.thinking.is_empty() { default } else { &p.thinking })
                        .show_ui(ui, |ui| {
                            for v in ["", "disabled", "adaptive", "between_tools"] {
                                ui.selectable_value(&mut p.thinking, v.into(), if v.is_empty() { default } else { v });
                            }
                        });
                    ui.end_row();
                }
                ui.label(tr(en, "최대 응답 토큰", "Max output tokens"));
                ui.add(egui::DragValue::new(&mut p.max_tokens).range(64..=16384).speed(64.));
                ui.end_row();

                ui.label(tr(en, "API 키", "API key"));
                let shared = p.key_ref.is_empty() || p.key_ref == p.provider;
                let mut dedicated = !shared;
                ui.horizontal(|ui| {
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
                    p.key_ref = if dedicated { format!("{}-{}", p.provider, p.id) } else { String::new() };
                    self.key.clear();
                    self.confirm_delete_key = false;
                    coach.clear_profile_test();
                }
            });

            let edited = p.clone();
            let dedicated = !(edited.key_ref.is_empty() || edited.key_ref == edited.provider);
            let saved_key = coach.profile_has_key(&edited);
            if dedicated {
                let input = ui.add(
                    TextEdit::singleline(&mut self.key)
                        .password(true)
                        .desired_width(f32::INFINITY)
                        .hint_text(if saved_key {
                            tr(en, "전용 키 저장됨 · 바꿀 때만 입력", "Dedicated key saved · enter only to replace")
                        } else {
                            tr(en, "전용 키 입력", "Enter a dedicated key")
                        }),
                );
                if input.changed() {
                    coach.clear_profile_test();
                    self.confirm_delete_key = false;
                }
            } else if !saved_key {
                ui_bar_note(
                    ui,
                    CAUTION,
                    tr(en, "공용 키가 없습니다. 왼쪽 API 키에서 저장하세요.", "No shared key yet. Save one under API keys."),
                    CAUTION,
                );
            }

            let busy = matches!(coach.profile_connection, ProfileConnection::Testing | ProfileConnection::FetchingModels);
            let mut remove_key = false;
            ui.horizontal_wrapped(|ui| {
                if ui_button(ui, tr(en, "프로필 저장", "Save profile"), FrameTone::Gold, true).clicked() {
                    self.save(coach, en);
                }
                if ui_button(ui, tr(en, "모델 목록 조회", "Fetch models"), FrameTone::Iron, !busy).clicked() {
                    self.notice.clear();
                    let _ = coach.list_draft(&edited, &self.key);
                }
                if ui_button(ui, tr(en, "연결 테스트", "Test connection"), FrameTone::Iron, !busy).clicked() {
                    self.notice.clear();
                    let _ = coach.test_draft(&edited, &self.key);
                }
                if dedicated && saved_key {
                    let label = if self.confirm_delete_key {
                        tr(en, "키 삭제 확인", "Confirm deletion")
                    } else {
                        tr(en, "전용 키 삭제", "Delete dedicated key")
                    };
                    if ui_button(ui, label, FrameTone::Crimson, true).clicked() {
                        remove_key = self.confirm_delete_key;
                        self.confirm_delete_key = !self.confirm_delete_key;
                    }
                }
                let deletable = self.draft.profiles.len() > 1;
                if ui_button(ui, tr(en, "프로필 삭제", "Delete profile"), FrameTone::Crimson, deletable).clicked() {
                    delete = true;
                }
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
                "프로필을 지웠습니다. 저장해야 반영됩니다.",
                "Profile removed. Save to apply.",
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
            ui.colored_label(POSITIVE, message);
        }
        ProfileConnection::Finished(Err(message)) => {
            ui.colored_label(CAUTION, message);
        }
    }
}

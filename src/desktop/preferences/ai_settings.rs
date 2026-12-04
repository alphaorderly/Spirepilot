//! AI settings tab: a sidebar of roles, provider keys and profiles beside the selected page.

use super::super::{
    icons::{self, UiIcon},
    style_kit::{section_box, ui_bar_note, ui_button, ui_tab_button, FrameTone},
    theme::{tr, CAUTION, DIM, MUTED, POSITIVE},
};
use super::Preferences;
use crate::coach::{AutoMode, Coach, Profile, ProfileConnection, PROVIDERS};
use eframe::egui::{self, ComboBox, RichText, TextEdit};

/// What the AI tab shows beside its sidebar. The selected profile lives in `Preferences::selected`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AiPage {
    Roles,
    Key(&'static str),
    Profile,
}

const SIDEBAR_WIDTH: f32 = 210.0;
const NARROW: f32 = 620.0;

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
        if !self.notice.is_empty() {
            ui.label(RichText::new(&self.notice).color(MUTED));
        }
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
        let heading = |ui: &mut egui::Ui, text: &str| {
            ui.add_space(6.0);
            ui.label(RichText::new(text).size(12.5).color(DIM));
        };
        if ui
            .selectable_label(
                self.ai_page == AiPage::Roles,
                tr(en, "역할 · 자동 실행", "Roles & automation"),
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
            let is_live = p.id == self.draft.live_profile;
            let is_analysis = p.id == self.draft.analysis_profile;
            let mut label = p.name.clone();
            if coach.settings.profile(&p.id).ok() != Some(p) {
                label.push_str("  •");
            }
            let selected = self.ai_page == AiPage::Profile && self.selected == p.id;
            let row = ui.horizontal(|ui| {
                let r = ui
                    .selectable_label(selected, label)
                    .on_hover_text(format!("{} · {}", provider_name(&p.provider), p.model));
                if is_live {
                    icons::show(ui, UiIcon::AiRealtime, 14.0)
                        .on_hover_text(tr(en, "실시간 프로필", "Realtime profile"));
                }
                if is_analysis {
                    icons::show(ui, UiIcon::AiStrategist, 14.0)
                        .on_hover_text(tr(en, "분석 프로필", "Analysis profile"));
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

    fn profile_combo(&mut self, ui: &mut egui::Ui, salt: &str, optional: bool, en: bool) {
        let analysis = salt == "analysis";
        let current = if analysis {
            self.draft.analysis_profile.clone()
        } else {
            self.draft.live_profile.clone()
        };
        let none = tr(en, "사용 안 함", "None");
        let shown = self
            .draft
            .profiles
            .iter()
            .find(|p| p.id == current)
            .map_or(none.to_owned(), |p| format!("{} · {}", p.name, p.model));
        let mut chosen = current.clone();
        ComboBox::from_id_salt(salt).selected_text(shown).show_ui(ui, |ui| {
            if optional {
                ui.selectable_value(&mut chosen, String::new(), none);
            }
            for p in &self.draft.profiles {
                ui.selectable_value(&mut chosen, p.id.clone(), format!("{} · {}", p.name, p.model));
            }
        });
        if chosen != current {
            if analysis {
                self.draft.analysis_profile = chosen;
            } else {
                self.draft.live_profile = chosen;
            }
        }
    }

    fn roles_page(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        section_box(ui, tr(en, "AI 역할", "AI roles"), FrameTone::Iron, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.checkbox(&mut self.draft.ai_enabled, tr(en, "AI 추천 사용", "Enable AI recommendations"));
            egui::Grid::new("ai_roles").num_columns(2).spacing([14., 8.]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    icons::show(ui, UiIcon::AiRealtime, 16.0);
                    ui.label(tr(en, "실시간", "Realtime"));
                });
                self.profile_combo(ui, "realtime", false, en);
                ui.end_row();
                ui.horizontal(|ui| {
                    icons::show(ui, UiIcon::AiStrategist, 16.0);
                    ui.label(tr(en, "분석", "Analysis"));
                });
                self.profile_combo(ui, "analysis", true, en);
                ui.end_row();
            });
            ui.label(
                RichText::new(tr(
                    en,
                    "실시간 프로필은 매 턴 브리핑을, 분석 프로필은 전투 전체 전략을 맡습니다. 실시간에는 빠른 모델, 분석에는 똑똑한 모델을 고르세요.",
                    "Realtime briefs each turn; analysis plans the whole combat. Pick a fast model for realtime and a strong one for analysis.",
                ))
                .size(12.5)
                .color(MUTED),
            );
            let has_analysis = !self.draft.analysis_profile.is_empty();
            ui.add_enabled(
                has_analysis,
                egui::Checkbox::new(
                    &mut self.draft.decisions_use_analysis,
                    tr(
                        en,
                        "지도·보상·상점·이벤트 결정도 분석 프로필로",
                        "Also use analysis for map, reward, shop and event decisions",
                    ),
                ),
            );
            let live_ready = self
                .draft
                .profile(&self.draft.live_profile)
                .is_ok_and(|p| coach.profile_has_key(p));
            if self.draft.ai_enabled && !live_ready {
                ui_bar_note(
                    ui,
                    CAUTION,
                    tr(
                        en,
                        "실시간 프로필에 쓸 API 키가 없습니다. 왼쪽 API 키에서 저장하세요.",
                        "The realtime profile has no API key. Save one under API keys.",
                    ),
                    CAUTION,
                );
            }
        });

        ui.add_space(10.0);
        section_box(ui, tr(en, "전투 자동 실행", "Combat automation"), FrameTone::Iron, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal_wrapped(|ui| {
                for (mode, ko, eng) in [
                    (AutoMode::Always, "자동", "Automatic"),
                    (AutoMode::Danger, "위험할 때만", "On danger"),
                    (AutoMode::Manual, "수동", "Manual"),
                    (AutoMode::Off, "끔", "Off"),
                ] {
                    if ui_tab_button(ui, tr(en, ko, eng), self.draft.combat_auto_mode == mode).clicked() {
                        self.draft.combat_auto_mode = mode;
                    }
                }
            });
            let explain = match self.draft.combat_auto_mode {
                AutoMode::Always => tr(en, "매 턴 시작에 브리핑하고, 계획이 깨지면 알아서 다시 분석합니다.", "Briefs every turn and re-briefs when the plan breaks."),
                AutoMode::Danger => tr(en, "위험한 턴에만 자동으로 브리핑합니다. 나머지는 버튼으로 요청합니다.", "Briefs automatically only on dangerous turns; otherwise use the button."),
                AutoMode::Manual => tr(en, "버튼을 눌렀을 때만 AI를 부릅니다.", "Calls the AI only when you press the button."),
                AutoMode::Off => tr(en, "전투 중 AI를 부르지 않습니다. 로컬 계산과 통계만 표시합니다.", "No AI calls in combat. Local analysis and statistics only."),
            };
            ui.label(RichText::new(explain).size(12.5).color(MUTED));
            let off = self.draft.combat_auto_mode == AutoMode::Off;
            egui::CollapsingHeader::new(tr(en, "세부 설정", "Details"))
                .id_salt("auto_details")
                .show(ui, |ui| {
                    ui.add_enabled_ui(!off, |ui| {
                        ui.checkbox(
                            &mut self.draft.auto_strategy,
                            tr(en, "전투 시작·적 합류 시 분석 프로필로 전투 전략 수립", "Plan the combat with the analysis profile at start and when enemies join"),
                        );
                        ui.checkbox(
                            &mut self.draft.combat_auto_continue,
                            tr(en, "드로우로 새 카드를 뽑으면 다시 분석", "Re-brief after drawing new cards"),
                        );
                        ui.checkbox(
                            &mut self.draft.auto_reanalyze_allies,
                            tr(en, "멀티플레이: 아군 행동으로 계획이 깨지면 다시 분석", "Multiplayer: re-brief when ally actions break the plan"),
                        );
                        ui.horizontal(|ui| {
                            ui.label(tr(en, "턴당 자동 호출", "Automatic calls per turn"));
                            ui.add(egui::DragValue::new(&mut self.draft.auto_turn_budget).range(0..=10));
                            ui.label(tr(en, "전투당 전략 호출", "Strategy calls per combat"));
                            ui.add(egui::DragValue::new(&mut self.draft.auto_combat_budget).range(0..=10));
                        });
                    });
                });
        });

        ui.add_space(8.0);
        if ui_button(ui, tr(en, "설정 저장", "Save settings"), FrameTone::Gold, true).clicked() {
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
            if self.draft.live_profile == id {
                self.draft.live_profile = first.clone();
            }
            if self.draft.analysis_profile == id {
                self.draft.analysis_profile.clear();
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

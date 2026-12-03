use super::{
    style_kit::{
        bevel_box, section_box, ui_bar_note, ui_button, ui_divider, ui_ledger_row, ui_tab_button,
        FrameTone,
    },
    theme::{bold_font, tr, CAUTION, GOLD, INK, MUTED, POSITIVE, SURFACE_ALT},
};
use crate::coach::{Coach, Profile, Settings};
use eframe::egui::{self, ComboBox, Margin, RichText, TextEdit};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Codex,
    AiProfiles,
}

pub struct Preferences {
    pub draft: Settings,
    pub tab: SettingsTab,
    selected: String,
    key: String,
    confirm_delete_key: bool,
    codex_key: String,
    confirm_delete_codex_key: bool,
    legacy: String,
    pub notice: String,
}

impl Preferences {
    pub fn new(current: &Settings) -> Self {
        let mut draft = current.clone();
        draft.position = draft.normalized_position().to_owned();
        Self {
            draft,
            tab: SettingsTab::General,
            selected: current.live_profile.clone(),
            key: String::new(),
            confirm_delete_key: false,
            codex_key: String::new(),
            confirm_delete_codex_key: false,
            legacy: String::new(),
            notice: String::new(),
        }
    }
    fn select(&mut self, id: String) {
        if self.selected != id {
            self.selected = id;
            self.key.clear();
            self.confirm_delete_key = false;
        }
    }
    fn save(&mut self, coach: &mut Coach, en: bool) -> bool {
        let key = if self.key.trim().is_empty() {
            None
        } else {
            Some(self.key.trim())
        };
        match coach.apply_settings(self.draft.clone(), &self.selected, key) {
            Ok(()) => {
                self.key.clear();
                self.notice = tr(en, "설정을 저장했습니다.", "Settings saved.").into();
                true
            }
            Err(err) => {
                self.notice = err;
                false
            }
        }
    }

    pub fn settings_hub(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        ui.label(
            RichText::new(tr(en, "설정", "Settings"))
                .font(bold_font(24.0))
                .color(INK),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            for (tab, ko, eng) in [
                (SettingsTab::General, "일반 · 오버레이", "General & Overlay"),
                (SettingsTab::Codex, "Spire Codex API", "Spire Codex API"),
                (SettingsTab::AiProfiles, "AI 프로필", "AI Profiles"),
            ] {
                if ui_tab_button(ui, tr(en, ko, eng), self.tab == tab).clicked() {
                    self.tab = tab;
                    self.notice.clear();
                }
            }
        });
        ui_divider(ui, FrameTone::Iron);
        ui.add_space(8.0);
        match self.tab {
            SettingsTab::General => self.settings_general(ui, coach, en),
            SettingsTab::Codex => self.settings_codex(ui, coach, en),
            SettingsTab::AiProfiles => self.profiles(ui, coach, en),
        }
    }

    fn settings_general(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        section_box(
            ui,
            tr(en, "언어 및 인게임 오버레이", "Language & In-Game Overlay"),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr(en, "언어", "Language")).color(MUTED));
                    for (code, label) in [("ko", "한국어"), ("en", "English")] {
                        if ui_tab_button(ui, label, self.draft.language == code).clicked() {
                            self.draft.language = code.to_owned();
                        }
                    }
                });

                ui.checkbox(
                    &mut self.draft.show_overlay,
                    tr(en, "게임 오버레이 표시", "Show game overlay"),
                );
                ui.checkbox(
                    &mut self.draft.show_guide,
                    tr(en, "런 코치 가이드 표시", "Show run coach guide"),
                );

                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr(en, "가이드 기준 위치", "Guide anchor")).color(MUTED));
                    for (key, ko, eng) in [
                        ("bottom-left", "좌측 하단", "Bottom-left"),
                        ("bottom-right", "우측 하단", "Bottom-right"),
                        ("top-left", "좌측 상단", "Top-left"),
                        ("top-right", "우측 상단", "Top-right"),
                    ] {
                        if ui_tab_button(ui, tr(en, ko, eng), self.draft.position == key).clicked() {
                            self.draft.position = key.to_owned();
                        }
                    }
                });

                ui.add(
                    egui::Slider::new(&mut self.draft.font_size, 12.0..=24.0)
                        .step_by(1.0)
                        .text(tr(en, "오버레이 글자 크기", "Overlay text size")),
                );

                bevel_box(
                    ui,
                    FrameTone::Gold,
                    SURFACE_ALT,
                    false,
                    Margin::symmetric(12, 8),
                    Some(tr(en, "미리보기", "PREVIEW")),
                    |ui| {
                        ui.label(
                            RichText::new(tr(
                                en,
                                "이번 보상에 맞는 카드를 비교합니다. · 관측 승률 58.4%",
                                "Compare the offered cards. · PICK WR 58.4%",
                            ))
                            .font(bold_font(self.draft.font_size))
                            .color(GOLD),
                        );
                    },
                );

                ui.add_space(4.0);
                if ui_button(
                    ui,
                    tr(en, "설정 저장", "Save settings"),
                    FrameTone::Gold,
                    true,
                )
                .clicked()
                {
                    self.save(coach, en);
                }
            },
        );

        ui.add_space(10.0);
        section_box(
            ui,
            tr(en, "게임 브리지 연결", "Game Bridge Connection"),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                if ui_button(
                    ui,
                    tr(
                        en,
                        "Steam 게임에 브리지 설치 / 갱신",
                        "Install / update bridge in Steam game",
                    ),
                    FrameTone::Iron,
                    true,
                )
                .clicked()
                {
                    self.notice = match crate::game::install_bridge() {
                        Ok(path) => format!(
                            "{} · {path}",
                            tr(
                                en,
                                "설치했습니다. 게임을 다시 시작하세요.",
                                "Installed. Restart the game."
                            )
                        ),
                        Err(e) => e,
                    };
                }
                ui_bar_note(
                    ui,
                    MUTED,
                    tr(
                        en,
                        "게임을 종료한 상태에서 설치한 뒤 게임의 모드 사용 설정을 확인하세요.",
                        "Install while the game is closed, then enable mods in the game.",
                    ),
                    MUTED,
                );
            },
        );

        ui.add_space(10.0);
        section_box(
            ui,
            tr(en, "전역 단축키", "Global Shortcuts"),
            FrameTone::Iron,
            |ui| {
                let modifiers = if cfg!(target_os = "macos") {
                    "Opt + Shift +"
                } else {
                    "Alt + Shift +"
                };
                for (key, ko, eng) in [
                    ("R", "내 차례에 전투 연계 요청", "Request combat plan on your turn"),
                    ("G", "이번 가이드 표시 전환", "Toggle this guide"),
                    ("D", "다음 페이지 / 상세 근거 전환", "Next page / toggle details"),
                    ("C", "선택 기록 및 복기", "Open decision history"),
                ] {
                    ui_ledger_row(ui, &format!("{modifiers} {key}"), tr(en, ko, eng), INK);
                }
            },
        );

        ui.add_space(10.0);
        bevel_box(
            ui,
            FrameTone::Iron,
            SURFACE_ALT,
            false,
            Margin::symmetric(14, 10),
            None,
            |ui| {
                ui.collapsing(
                    RichText::new(tr(
                        en,
                        "이전 Spiresmith 데이터 가져오기",
                        "Import previous Spiresmith data",
                    ))
                    .font(bold_font(13.5))
                    .color(INK),
                    |ui| {
                        ui.label(
                            RichText::new(tr(
                                en,
                                "설정과 선택 기록이 든 이전 데이터 폴더",
                                "Previous data folder containing settings and decisions",
                            ))
                            .color(MUTED),
                        );
                        ui.add(TextEdit::singleline(&mut self.legacy).desired_width(f32::INFINITY));
                        ui.add_space(4.0);
                        if ui_button(
                            ui,
                            tr(en, "가져오기", "Import"),
                            FrameTone::Iron,
                            !self.legacy.trim().is_empty(),
                        )
                        .clicked()
                        {
                            let path = self.legacy.trim().trim_matches('"');
                            match coach.import_legacy(Path::new(path)) {
                                Ok(()) => {
                                    *self = Self::new(&coach.settings);
                                    self.notice = tr(
                                        en,
                                        "이전 데이터를 가져왔습니다.",
                                        "Imported previous data.",
                                    )
                                    .into();
                                }
                                Err(e) => self.notice = e,
                            }
                        }
                    },
                );
                ui.collapsing(
                    RichText::new(tr(en, "글꼴 라이선스", "Font license"))
                        .font(bold_font(13.5))
                        .color(INK),
                    |ui| {
                        ui.label(
                            RichText::new(include_str!(
                                "../../assets/fonts/LICENSE-GyeonggiBatang.txt"
                            ))
                            .size(12.5)
                            .color(MUTED),
                        );
                    },
                );
            },
        );
    }

    fn settings_codex(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        let has_codex = coach.codex_has_key();
        section_box(
            ui,
            tr(en, "Spire Codex API 키", "Spire Codex API Key"),
            if has_codex {
                FrameTone::Gold
            } else {
                FrameTone::Iron
            },
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui_ledger_row(
                    ui,
                    "STATUS",
                    if has_codex {
                        tr(en, "등록됨 · X-API-Key 적용", "Active · X-API-Key enabled")
                    } else {
                        tr(en, "미등록 · 공개 API 사용", "Not set · Public API")
                    },
                    if has_codex { POSITIVE } else { CAUTION },
                );
                ui_ledger_row(
                    ui,
                    "LIMIT",
                    if has_codex {
                        tr(en, "계정 버킷 (기본 분당 60회+)", "Account bucket (60+/min)")
                    } else {
                        tr(en, "IP 기준 분당 15회", "15/min per endpoint (IP)")
                    },
                    MUTED,
                );
                ui_ledger_row(ui, "STORAGE", "spiresmith-keys/spire-codex.txt", MUTED);

                ui.add_space(4.0);
                ui.add(
                    TextEdit::singleline(&mut self.codex_key)
                        .password(true)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr(
                            en,
                            "spire-codex.com 프로필에서 발급한 API 키 입력",
                            "Enter API key from spire-codex.com profile",
                        )),
                );
                ui.horizontal_wrapped(|ui| {
                    if ui_button(
                        ui,
                        tr(en, "키 저장 / 교체", "Save / replace key"),
                        FrameTone::Gold,
                        !self.codex_key.trim().is_empty(),
                    )
                    .clicked()
                    {
                        match coach.set_codex_key(&self.codex_key) {
                            Ok(()) => {
                                self.codex_key.clear();
                                self.confirm_delete_codex_key = false;
                                self.notice = tr(
                                    en,
                                    "Spire Codex API 키를 저장했습니다.",
                                    "Spire Codex API key saved.",
                                )
                                .into();
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                    if ui_button(
                        ui,
                        tr(en, "연결 테스트", "Test connection"),
                        FrameTone::Iron,
                        true,
                    )
                    .clicked()
                    {
                        self.notice = coach
                            .test_codex_connection(&self.codex_key)
                            .map(|_| {
                                tr(en, "Spire Codex 연결 확인 중…", "Testing Spire Codex…").into()
                            })
                            .unwrap_or_else(|e| e);
                    }
                    if has_codex
                        && ui_button(
                            ui,
                            if self.confirm_delete_codex_key {
                                tr(en, "키 삭제 확인", "Confirm deletion")
                            } else {
                                tr(en, "키 삭제", "Delete key")
                            },
                            FrameTone::Crimson,
                            true,
                        )
                        .clicked()
                    {
                        if self.confirm_delete_codex_key {
                            self.confirm_delete_codex_key = false;
                            self.codex_key.clear();
                            self.notice = coach
                                .remove_codex_key()
                                .map(|_| {
                                    tr(
                                        en,
                                        "Spire Codex API 키를 삭제했습니다. 공개 API로 전환됩니다.",
                                        "Spire Codex API key removed. Switched to public API.",
                                    )
                                    .into()
                                })
                                .unwrap_or_else(|e| e);
                        } else {
                            self.confirm_delete_codex_key = true;
                        }
                    }
                });
            },
        );
    }

    pub fn profiles(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        section_box(
            ui,
            tr(en, "AI 추천 역할 설정", "AI Recommendation Roles"),
            FrameTone::Iron,
            |ui| {
                ui.checkbox(
                    &mut self.draft.ai_enabled,
                    tr(en, "AI 추천 사용", "Enable AI recommendations"),
                );
                ui.add_space(4.0);
                for (live, ko, eng) in [
                    (true, "플레이 프로필", "Live profile"),
                    (false, "복기 프로필", "Review profile"),
                ] {
                    let target = if live {
                        &mut self.draft.live_profile
                    } else {
                        &mut self.draft.review_profile
                    };
                    let list = &self.draft.profiles;
                    let selected = list
                        .iter()
                        .find(|p| &p.id == target)
                        .map(|p| p.name.as_str())
                        .unwrap_or("—");
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr(en, ko, eng)).color(MUTED));
                        ComboBox::from_id_salt(("role", live))
                            .selected_text(selected)
                            .show_ui(ui, |ui| {
                                for profile in list {
                                    ui.selectable_value(target, profile.id.clone(), &profile.name);
                                }
                            });
                    });
                }
            },
        );

        ui.add_space(10.0);
        let name = self
            .draft
            .profiles
            .iter()
            .find(|p| p.id == self.selected)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let mut selection = self.selected.clone();

        section_box(
            ui,
            tr(en, "프로필 편집", "Edit Profile"),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal_wrapped(|ui| {
                    ComboBox::from_id_salt("edit_profile")
                        .selected_text(name)
                        .show_ui(ui, |ui| {
                            for profile in &self.draft.profiles {
                                ui.selectable_value(
                                    &mut selection,
                                    profile.id.clone(),
                                    &profile.name,
                                );
                            }
                        });
                    if ui_button(ui, tr(en, "새 프로필", "New"), FrameTone::Iron, true).clicked() {
                        let mut p = Profile::new();
                        p.name = tr(en, "새 프로필", "New profile").into();
                        selection = p.id.clone();
                        self.draft.profiles.push(p);
                    }
                    if ui_button(ui, tr(en, "복제", "Duplicate"), FrameTone::Iron, true).clicked() {
                        if let Some(mut p) = self
                            .draft
                            .profiles
                            .iter()
                            .find(|p| p.id == selection)
                            .cloned()
                        {
                            p.id = Profile::new().id;
                            p.name = format!("{} ({})", p.name, tr(en, "사본", "copy"));
                            selection = p.id.clone();
                            self.draft.profiles.push(p);
                        }
                    }
                    if ui_button(
                        ui,
                        tr(en, "삭제", "Delete"),
                        FrameTone::Crimson,
                        self.draft.profiles.len() > 1,
                    )
                    .clicked()
                    {
                        self.draft.profiles.retain(|p| p.id != selection);
                        let first = self.draft.profiles[0].id.clone();
                        if self.draft.live_profile == selection {
                            self.draft.live_profile = first.clone();
                        }
                        if self.draft.review_profile == selection {
                            self.draft.review_profile = first.clone();
                        }
                        selection = first;
                    }
                });
                if self.selected != selection {
                    coach.models.clear();
                }
                self.select(selection);
                let Some(p) = self
                    .draft
                    .profiles
                    .iter_mut()
                    .find(|p| p.id == self.selected)
                else {
                    return;
                };

                egui::Grid::new("profile_fields")
                    .num_columns(2)
                    .spacing([14., 8.])
                    .show(ui, |ui| {
                        ui.label(tr(en, "이름", "Name"));
                        ui.text_edit_singleline(&mut p.name);
                        ui.end_row();
                        ui.label(tr(en, "제공자", "Provider"));
                        let old = p.provider.clone();
                        ComboBox::from_id_salt("provider")
                            .selected_text(&p.provider)
                            .show_ui(ui, |ui| {
                                for (id, name) in [
                                    ("openai", "OpenAI"),
                                    ("anthropic", "Anthropic"),
                                    ("deepseek", "DeepSeek"),
                                    ("zai", "Z.ai"),
                                ] {
                                    ui.selectable_value(&mut p.provider, id.into(), name);
                                }
                            });
                        ui.end_row();
                        if old != p.provider {
                            p.key_ref.clear();
                            p.model = match p.provider.as_str() {
                                "openai" => "gpt-6-luna",
                                "deepseek" => "deepseek-flash",
                                "zai" => "glm-5.3-flash",
                                _ => "claude-haiku-5-5",
                            }
                            .into();
                            p.thinking.clear();
                            p.effort.clear();
                            self.key.clear();
                            self.confirm_delete_key = false;
                            coach.models.clear();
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
                            ComboBox::from_id_salt("effort")
                                .selected_text(if p.effort.is_empty() {
                                    tr(en, "모델 기본값", "Model default")
                                } else {
                                    &p.effort
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut p.effort,
                                        String::new(),
                                        tr(en, "모델 기본값", "Model default"),
                                    );
                                    for &v in efforts {
                                        ui.selectable_value(&mut p.effort, v.into(), v);
                                    }
                                });
                            ui.end_row();
                        }
                        if p.provider == "anthropic" {
                            ui.label(tr(en, "사고 모드", "Thinking mode"));
                            ComboBox::from_id_salt("thinking")
                                .selected_text(if p.thinking.is_empty() {
                                    tr(en, "모델 기본값", "Model default")
                                } else {
                                    &p.thinking
                                })
                                .show_ui(ui, |ui| {
                                    for v in ["", "disabled", "adaptive", "between_tools"] {
                                        ui.selectable_value(
                                            &mut p.thinking,
                                            v.into(),
                                            if v.is_empty() {
                                                tr(en, "모델 기본값", "Model default")
                                            } else {
                                                v
                                            },
                                        );
                                    }
                                });
                            ui.end_row();
                        }
                        ui.label(tr(en, "최대 응답 토큰", "Max output tokens"));
                        ui.add(
                            egui::DragValue::new(&mut p.max_tokens)
                                .range(64..=16384)
                                .speed(64.),
                        );
                        ui.end_row();
                    });

                let mut separate = !p.key_ref.is_empty() && p.key_ref != p.provider;
                if ui
                    .checkbox(
                        &mut separate,
                        tr(
                            en,
                            "이 프로필 전용 API 키",
                            "Use a separate key for this profile",
                        ),
                    )
                    .changed()
                {
                    p.key_ref = if separate {
                        format!("{}-{}", p.provider, p.id)
                    } else {
                        String::new()
                    };
                    self.key.clear();
                    self.confirm_delete_key = false;
                }
                let edited = p.clone();
                let saved_key = coach.profile_has_key(&edited);
                ui.label(
                    RichText::new(if saved_key {
                        tr(en, "API 키 저장됨", "API key saved")
                    } else {
                        tr(en, "API 키", "API key")
                    })
                    .color(if saved_key { POSITIVE } else { MUTED }),
                );
                ui.add(
                    TextEdit::singleline(&mut self.key)
                        .password(true)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr(
                            en,
                            "새 키를 입력할 때만 작성",
                            "Enter only to replace the key",
                        )),
                );

                let mut fetch = false;
                let mut test = false;
                let mut remove = false;
                let mut save = false;
                ui.horizontal_wrapped(|ui| {
                    save = ui_button(
                        ui,
                        tr(en, "프로필 저장", "Save profile"),
                        FrameTone::Gold,
                        true,
                    )
                    .clicked();
                    fetch = ui_button(
                        ui,
                        tr(en, "모델 목록 조회", "Fetch models"),
                        FrameTone::Iron,
                        true,
                    )
                    .clicked();
                    test = ui_button(
                        ui,
                        tr(en, "연결 테스트", "Test connection"),
                        FrameTone::Iron,
                        true,
                    )
                    .clicked();
                    if saved_key
                        && ui_button(
                            ui,
                            if self.confirm_delete_key {
                                tr(en, "키 삭제 확인", "Confirm deletion")
                            } else {
                                tr(en, "키 삭제", "Delete key")
                            },
                            FrameTone::Crimson,
                            true,
                        )
                        .clicked()
                    {
                        if self.confirm_delete_key {
                            remove = true;
                        } else {
                            self.confirm_delete_key = true;
                        }
                    }
                });
                if remove {
                    self.confirm_delete_key = false;
                    self.notice = coach
                        .remove_profile_key(&edited)
                        .map(|_| tr(en, "키를 삭제했습니다.", "Key deleted.").into())
                        .unwrap_or_else(|e| e);
                }
                if save {
                    self.save(coach, en);
                }
                if fetch || test {
                    let result = if fetch {
                        coach.list_draft(&edited, &self.key)
                    } else {
                        coach.test_draft(&edited, &self.key)
                    };
                    self.notice = result
                        .map(|_| tr(en, "요청 중…", "Request in progress…").into())
                        .unwrap_or_else(|e| e);
                }
            },
        );
    }
}

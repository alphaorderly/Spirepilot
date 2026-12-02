use super::theme::{tr, GOLD, MUTED};
use crate::coach::{Coach, Profile, Settings};
use eframe::egui::{self, Button, ComboBox, RichText, TextEdit};
use std::path::Path;

pub struct Preferences {
    pub draft: Settings,
    selected: String,
    key: String,
    confirm_delete_key: bool,
    legacy: String,
    pub notice: String,
}

impl Preferences {
    pub fn new(current: &Settings) -> Self {
        Self {
            draft: current.clone(),
            selected: current.live_profile.clone(),
            key: String::new(),
            confirm_delete_key: false,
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
    pub fn settings(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        ui.heading(tr(en, "게임 설정", "Game settings"));
        ui.add_space(5.);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(en, "언어", "Language"));
            ui.selectable_value(&mut self.draft.language, "ko".to_string(), "한국어");
            ui.selectable_value(&mut self.draft.language, "en".to_string(), "English");
        });
        ui.separator();
        ui.checkbox(
            &mut self.draft.show_overlay,
            tr(en, "게임 오버레이 표시", "Show game overlay"),
        );
        ui.checkbox(
            &mut self.draft.show_guide,
            tr(en, "런 코치 가이드 표시", "Show run coach guide"),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(en, "가이드 위치", "Guide position"));
            for (key, k, e) in [
                ("left", "왼쪽", "Left"),
                ("right", "오른쪽", "Right"),
                ("bottom", "아래", "Bottom"),
            ] {
                ui.selectable_value(&mut self.draft.position, key.to_owned(), tr(en, k, e));
            }
        });
        ui.add(
            egui::Slider::new(&mut self.draft.font_size, 12.0..=24.0)
                .step_by(1.)
                .text(tr(en, "글자 크기", "Text size")),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(en, "미리보기", "Preview"));
            ui.label(
                RichText::new(tr(
                    en,
                    "이번 보상에 맞는 카드를 비교합니다.",
                    "Compare the cards in this reward.",
                ))
                .size(self.draft.font_size)
                .color(GOLD),
            );
        });
        ui.add_space(5.);
        if ui.button(tr(en, "설정 저장", "Save settings")).clicked() {
            self.save(coach, en);
        }
        ui.separator();
        ui.heading(tr(en, "게임 연결", "Game connection"));
        if ui
            .button(tr(
                en,
                "Steam 게임에 브리지 설치 / 갱신",
                "Install / update bridge in Steam game",
            ))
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
        ui.label(
            RichText::new(tr(
                en,
                "게임을 종료한 상태에서 설치한 뒤 게임의 모드 사용 설정을 확인하세요.",
                "Install while the game is closed, then enable mods in the game.",
            ))
            .color(MUTED),
        );
        ui.collapsing(
            tr(
                en,
                "이전 Spiresmith 데이터 가져오기",
                "Import previous Spiresmith data",
            ),
            |ui| {
                ui.label(tr(
                    en,
                    "설정과 선택 기록이 든 이전 데이터 폴더",
                    "Previous data folder containing settings and decisions",
                ));
                ui.add(TextEdit::singleline(&mut self.legacy).desired_width(f32::INFINITY));
                if ui
                    .add_enabled(
                        !self.legacy.trim().is_empty(),
                        Button::new(tr(en, "가져오기", "Import")),
                    )
                    .clicked()
                {
                    let path = self.legacy.trim().trim_matches('"');
                    match coach.import_legacy(Path::new(path)) {
                        Ok(()) => {
                            *self = Self::new(&coach.settings);
                            self.notice =
                                tr(en, "이전 데이터를 가져왔습니다.", "Imported previous data.")
                                    .into();
                        }
                        Err(e) => self.notice = e,
                    }
                }
            },
        );
        ui.collapsing(tr(en, "글꼴 라이선스", "Font license"), |ui| {
            ui.label(include_str!("../../assets/fonts/OFL.txt"));
        });
        ui.collapsing(tr(en, "전역 단축키", "Global shortcuts"), |ui| {
            let modifiers = if cfg!(target_os = "macos") {
                "⌥ ⇧"
            } else {
                "Alt + Shift +"
            };
            for (key, k, e) in [
                ("G", "이번 가이드 표시 전환", "Toggle this guide"),
                ("D", "상세 근거 표시 전환", "Toggle details"),
                ("C", "선택 기록 및 복기", "Open decision history"),
                ("R", "다음 지도 경로", "Next map route"),
            ] {
                ui.horizontal(|ui| {
                    ui.monospace(format!("{modifiers} {key}"));
                    ui.label(tr(en, k, e));
                });
            }
        });
    }
    pub fn profiles(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        ui.heading(tr(en, "AI 프로필", "AI profiles"));
        ui.checkbox(
            &mut self.draft.ai_enabled,
            tr(en, "AI 추천 사용", "Enable AI recommendations"),
        );
        for (live, k, e) in [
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
                ui.label(tr(en, k, e));
                ComboBox::from_id_salt(("role", live))
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for profile in list {
                            ui.selectable_value(target, profile.id.clone(), &profile.name);
                        }
                    });
            });
        }
        ui.separator();
        let name = self
            .draft
            .profiles
            .iter()
            .find(|p| p.id == self.selected)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let mut selection = self.selected.clone();
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("edit_profile")
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for profile in &self.draft.profiles {
                        ui.selectable_value(&mut selection, profile.id.clone(), &profile.name);
                    }
                });
            if ui.button(tr(en, "새 프로필", "New")).clicked() {
                let mut p = Profile::new();
                p.name = tr(en, "새 프로필", "New profile").into();
                selection = p.id.clone();
                self.draft.profiles.push(p);
            }
            if ui.button(tr(en, "복제", "Duplicate")).clicked() {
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
            if ui
                .add_enabled(
                    self.draft.profiles.len() > 1,
                    Button::new(tr(en, "삭제", "Delete")),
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
        ui.label(if saved_key {
            tr(en, "API 키 저장됨", "API key saved")
        } else {
            tr(en, "API 키", "API key")
        });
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
            save = ui.button(tr(en, "프로필 저장", "Save profile")).clicked();
            fetch = ui
                .button(tr(en, "모델 목록 조회", "Fetch model list"))
                .clicked();
            test = ui
                .button(tr(en, "연결 테스트", "Test connection"))
                .clicked();
            if saved_key
                && ui
                    .button(if self.confirm_delete_key {
                        tr(en, "키 삭제 확인", "Confirm key deletion")
                    } else {
                        tr(en, "키 삭제", "Delete key")
                    })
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
    }
}

use super::{
    style_kit::{
        bevel_box, section_box, ui_bar_note, ui_button, ui_divider, ui_ledger_row, ui_tab_button,
        FrameTone,
    },
    theme::{bold_font, tr, GOLD, INK, MUTED, SURFACE_ALT},
};
#[cfg(test)]
use crate::coach::CodexBracket;
use crate::coach::{Coach, Settings};
use eframe::egui::{self, Margin, RichText, TextEdit};
use std::path::Path;

mod ai_settings;
mod codex;
mod tier_packs;
pub use ai_settings::AiPage;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    CardTiers,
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
    tier_share_input: String,
    tier_pack_name: String,
    tier_pack_author: String,
    tier_pack_version: String,
    tier_pack_text: String,
    tier_pack_file: String,
    confirm_delete_pack: Option<String>,
    pub notice: String,
    /// Page shown beside the AI tab's sidebar.
    pub ai_page: AiPage,
    provider_key: String,
    confirm_delete_provider_key: bool,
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
            tier_share_input: String::new(),
            tier_pack_name: String::new(),
            tier_pack_author: String::new(),
            tier_pack_version: String::new(),
            tier_pack_text: String::new(),
            tier_pack_file: String::new(),
            confirm_delete_pack: None,
            notice: String::new(),
            ai_page: AiPage::Roles,
            provider_key: String::new(),
            confirm_delete_provider_key: false,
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
                (SettingsTab::CardTiers, "카드 티어", "Card Tiers"),
                (SettingsTab::Codex, "Spire Codex API", "Spire Codex API"),
                (SettingsTab::AiProfiles, "AI", "AI"),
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
            SettingsTab::CardTiers => self.settings_card_tiers(ui, coach, en),
            SettingsTab::Codex => self.settings_codex(ui, coach, en),
            SettingsTab::AiProfiles => self.ai_settings(ui, coach, en),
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
                    self.notice = match crate::platform::game::install_bridge() {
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
                    ("R", "전투 브리핑 요청 · 재분석 · 취소", "Request / re-analyze / cancel combat briefing"),
                    ("1–4", "전투 성향 전환 (균형·방어·공세·협동)", "Switch combat focus (Balanced / Safe / Kill / Co-op)"),
                    ("T", "전투 대안 플랜 / 지도 대안 경로 전환", "Toggle alternative combat plan / map route"),
                    ("D", "다음 페이지 / 상세 근거 전환", "Next page / toggle details"),
                    ("V", "통합 덱 인스펙터 열기/닫기 (내 덱 · 아군 덱)", "Toggle unified deck inspector (my deck & allies)"),
                    ("G", "이번 가이드 표시 전환", "Toggle this guide"),
                    ("M", "솔로 전투 중 멀티플레이어 파티 바 미리보기", "Preview multiplayer party bar in solo combat"),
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
                        "이전 Spiresmith / Spirepilot 설정 가져오기",
                        "Import previous Spiresmith / Spirepilot settings",
                    ))
                    .font(bold_font(13.5))
                    .color(INK),
                    |ui| {
                        ui.label(
                            RichText::new(tr(
                                en,
                                "이전 설정이 들어 있는 폴더",
                                "Folder containing your previous settings",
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
                                        "이전 설정을 가져왔습니다.",
                                        "Imported previous settings.",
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
                                "../../../assets/fonts/LICENSE-GyeonggiBatang.txt"
                            ))
                            .size(12.5)
                            .color(MUTED),
                        );
                    },
                );
            },
        );
    }

}

#[cfg(test)]
mod tests;

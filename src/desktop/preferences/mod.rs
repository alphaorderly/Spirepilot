use super::{
    style_kit::{
        bevel_box, section_box, ui_bar_note, ui_button, ui_divider, ui_shortcut_row, ui_tab_button,
        FrameTone,
    },
    theme::{bold_font, tr, CAUTION, DIM, GOLD, INK, MUTED, POSITIVE, SURFACE_ALT},
};
#[cfg(test)]
use crate::coach::CodexBracket;
use crate::{
    coach::{Coach, Settings},
    platform::updater::{self, AppUpdater, UpdateState},
};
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
    bridge_notice: Option<Result<String, String>>,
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
            selected: current.ai_profile.clone(),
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
            bridge_notice: None,
            ai_page: AiPage::Roles,
            provider_key: String::new(),
            confirm_delete_provider_key: false,
        }
    }
    pub fn clear_notices(&mut self) {
        self.notice.clear();
        self.bridge_notice = None;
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
                self.notice = tr(en, "설정을 저장했습니다", "Settings saved").into();
                true
            }
            Err(err) => {
                self.notice = err;
                false
            }
        }
    }

    pub fn settings_hub(
        &mut self,
        ui: &mut egui::Ui,
        coach: &mut Coach,
        updater: &mut AppUpdater,
        bridge_outdated: &mut bool,
        request_exit: &mut bool,
        en: bool,
    ) {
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
                    self.clear_notices();
                }
            }
        });
        ui_divider(ui, FrameTone::Iron);
        ui.add_space(8.0);
        match self.tab {
            SettingsTab::General => {
                self.settings_general(ui, coach, updater, bridge_outdated, request_exit, en)
            }
            SettingsTab::CardTiers => self.settings_card_tiers(ui, coach, en),
            SettingsTab::Codex => self.settings_codex(ui, coach, en),
            SettingsTab::AiProfiles => self.ai_settings(ui, coach, en),
        }
    }

    fn settings_general(
        &mut self,
        ui: &mut egui::Ui,
        coach: &mut Coach,
        updater: &mut AppUpdater,
        bridge_outdated: &mut bool,
        request_exit: &mut bool,
        en: bool,
    ) {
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
                    Margin::symmetric(16, 12),
                    Some(tr(en, "미리보기", "Preview")),
                    |ui| {
                        ui.label(
                            RichText::new(tr(
                                en,
                                "이번 보상에 맞는 카드를 비교합니다 · 관측 승률 58.4%",
                                "Compare the offered cards · Pick WR 58.4%",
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

        ui.add_space(12.0);
        section_box(
            ui,
            tr(en, "게임 브리지 연결", "Game Bridge Connection"),
            if *bridge_outdated {
                FrameTone::Gold
            } else {
                FrameTone::Iron
            },
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                if *bridge_outdated {
                    ui_bar_note(
                        ui,
                        CAUTION,
                        tr(
                            en,
                            "새 앱 버전에 포함된 게임 브리지로 갱신할 수 있습니다. 게임을 종료한 뒤 아래 버튼을 눌러 주세요.",
                            "A newer bundled game bridge is available. Close the game and click below to update it.",
                        ),
                        CAUTION,
                    );
                }
                if ui_button(
                    ui,
                    tr(
                        en,
                        "Steam 게임에 브리지 설치 / 갱신",
                        "Install / update bridge in Steam game",
                    ),
                    if *bridge_outdated {
                        FrameTone::Gold
                    } else {
                        FrameTone::Iron
                    },
                    true,
                )
                .clicked()
                {
                    self.bridge_notice = Some(match crate::platform::game::install_bridge() {
                        Ok(path) => {
                            *bridge_outdated = false;
                            Ok(format!(
                                "{} · {path}",
                                tr(
                                    en,
                                    "설치했습니다. 게임을 다시 시작하세요",
                                    "Installed — restart the game"
                                )
                            ))
                        }
                        Err(e) => Err(e),
                    });
                }
                if let Some(result) = &self.bridge_notice {
                    match result {
                        Ok(msg) => ui_bar_note(ui, POSITIVE, msg, POSITIVE),
                        Err(err) => ui_bar_note(ui, CAUTION, err, CAUTION),
                    }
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

        ui.add_space(12.0);
        self.settings_app_update(ui, coach, updater, request_exit, en);

        ui.add_space(12.0);
        section_box(
            ui,
            tr(en, "전역 단축키", "Global Shortcuts"),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let primary_mod = if cfg!(target_os = "macos") { "Opt" } else { "Alt" };
                for (key, ko, eng) in [
                    ("R", "AI 설명·추천 요청 / 취소 (전투·비전투 공용)", "Request or cancel AI advice (all screens)"),
                    ("T", "전투 대안 플랜 / 지도 대안 경로 전환", "Toggle alternative combat plan or map route"),
                    ("D", "다음 페이지 / 상세 근거 전환", "Next page or toggle details"),
                    ("V", "통합 덱 인스펙터 열기 / 닫기 (내 덱 · 아군 덱)", "Toggle unified deck inspector (self & allies)"),
                    ("G", "이번 가이드 표시 전환", "Toggle this guide"),
                    ("M", "솔로 전투 중 멀티플레이어 파티 바 미리보기", "Preview multiplayer party bar in solo combat"),
                ] {
                    ui_shortcut_row(ui, &[primary_mod, "Shift", key], tr(en, ko, eng));
                }
            },
        );

        ui.add_space(12.0);
        bevel_box(
            ui,
            FrameTone::Iron,
            SURFACE_ALT,
            false,
            Margin::symmetric(16, 12),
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

    fn settings_app_update(
        &mut self,
        ui: &mut egui::Ui,
        coach: &mut Coach,
        updater: &mut AppUpdater,
        request_exit: &mut bool,
        en: bool,
    ) {
        let tone = match updater.state {
            UpdateState::Available(_)
            | UpdateState::Downloading { .. }
            | UpdateState::ReadyToInstall { .. }
            | UpdateState::Installing { .. } => FrameTone::Gold,
            _ => FrameTone::Iron,
        };
        section_box(
            ui,
            tr(en, "앱 자동 업데이트", "App Auto-Update"),
            tone,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let cur_ver = updater::current_version();
                let sha = updater::short_sha();
                let version_label = if sha.is_empty() {
                    format!("{}: v{cur_ver}", tr(en, "현재 버전", "Current version"))
                } else {
                    format!(
                        "{}: v{cur_ver} ({sha})",
                        tr(en, "현재 버전", "Current version")
                    )
                };
                ui.label(RichText::new(version_label).font(bold_font(13.5)).color(INK));

                let mut auto_check = self.draft.app_auto_update;
                if ui
                    .checkbox(
                        &mut auto_check,
                        tr(
                            en,
                            "앱 시작 시 GitHub 릴리즈 자동 확인",
                            "Automatically check GitHub Releases on startup",
                        ),
                    )
                    .changed()
                {
                    self.draft.app_auto_update = auto_check;
                    if let Err(err) = coach.set_app_auto_update(auto_check) {
                        self.notice = err;
                    }
                }

                let mut trigger_check = false;
                let mut trigger_download = false;
                let mut trigger_install = false;
                let mut open_url: Option<String> = None;

                match &updater.state {
                    UpdateState::Idle => {
                        ui.label(
                            RichText::new(tr(
                                en,
                                "GitHub 최신 릴리즈를 확인해 새 버전을 원클릭으로 설치합니다.",
                                "Checks the latest GitHub Release for one-click verified updates.",
                            ))
                            .size(12.5)
                            .color(MUTED),
                        );
                    }
                    UpdateState::Checking { .. } => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(tr(
                                    en,
                                    "최신 릴리즈 확인 중…",
                                    "Checking for updates…",
                                ))
                                .color(MUTED),
                            );
                        });
                    }
                    UpdateState::UpToDate { latest } => {
                        ui.label(
                            RichText::new(if en {
                                format!("Spirepilot is up to date (v{latest}).")
                            } else {
                                format!("최신 버전입니다 (v{latest}).")
                            })
                            .color(POSITIVE),
                        );
                    }
                    UpdateState::Available(info) => {
                        ui.label(
                            RichText::new(if en {
                                format!("New version available: {}", info.tag)
                            } else {
                                format!("새 버전을 사용할 수 있습니다: {}", info.tag)
                            })
                            .font(bold_font(14.0))
                            .color(GOLD),
                        );
                        if !info.notes.is_empty() {
                            bevel_box(
                                ui,
                                FrameTone::Iron,
                                SURFACE_ALT,
                                false,
                                Margin::symmetric(12, 10),
                                Some(tr(en, "변경 사항", "Release notes")),
                                |ui| {
                                    let preview: String = info
                                        .notes
                                        .lines()
                                        .take(10)
                                        .collect::<Vec<_>>()
                                        .join("\n");
                                    ui.label(RichText::new(preview).size(12.5).color(MUTED));
                                },
                            );
                        }
                        ui.horizontal_wrapped(|ui| {
                            let primary_label = if info.asset.is_some() {
                                tr(en, "업데이트 다운로드 및 설치", "Download & Install Update")
                            } else {
                                tr(en, "릴리즈 페이지 열기", "Open Release Page")
                            };
                            if ui_button(ui, primary_label, FrameTone::Gold, true).clicked() {
                                trigger_download = true;
                            }
                            if ui_button(
                                ui,
                                tr(en, "릴리즈 노트 보기", "View Release Notes"),
                                FrameTone::Iron,
                                true,
                            )
                            .clicked()
                            {
                                open_url = Some(info.release_url.clone());
                            }
                        });
                    }
                    UpdateState::Downloading {
                        info,
                        downloaded,
                        total,
                        percent,
                    } => {
                        let progress_text = if *total > 0 {
                            let dl_mb = (*downloaded as f64) / (1024.0 * 1024.0);
                            let tot_mb = (*total as f64) / (1024.0 * 1024.0);
                            if en {
                                format!(
                                    "Downloading {}… {:.1} / {:.1} MB ({}%)",
                                    info.tag, dl_mb, tot_mb, percent
                                )
                            } else {
                                format!(
                                    "{} 다운로드 중… {:.1} / {:.1} MB ({}%)",
                                    info.tag, dl_mb, tot_mb, percent
                                )
                            }
                        } else if en {
                            format!("Downloading {}… {}%", info.tag, percent)
                        } else {
                            format!("{} 다운로드 중… {}%", info.tag, percent)
                        };
                        ui.label(RichText::new(progress_text).color(GOLD));
                        ui.add(
                            egui::ProgressBar::new((*percent as f32) / 100.0)
                                .desired_height(8.0)
                                .show_percentage(),
                        );
                    }
                    UpdateState::ReadyToInstall { info, .. } => {
                        ui.label(
                            RichText::new(if en {
                                format!("{} downloaded and verified.", info.tag)
                            } else {
                                format!("{} 다운로드 및 무결성 검증을 완료했습니다.", info.tag)
                            })
                            .color(POSITIVE),
                        );
                        if ui_button(
                            ui,
                            tr(en, "설치 후 재시작", "Install & Restart"),
                            FrameTone::Gold,
                            true,
                        )
                        .clicked()
                        {
                            trigger_install = true;
                        }
                    }
                    UpdateState::Installing { version } => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(if en {
                                    format!("Installing v{version} and restarting…")
                                } else {
                                    format!("v{version} 설치 및 재시작 중…")
                                })
                                .color(GOLD),
                            );
                        });
                    }
                    UpdateState::ManualReady { version, path } => {
                        ui.label(
                            RichText::new(if en {
                                format!(
                                    "Verified v{version} downloaded to: {}",
                                    path.display()
                                )
                            } else {
                                format!(
                                    "검증된 v{version} 파일이 다운로드되었습니다: {}",
                                    path.display()
                                )
                            })
                            .color(POSITIVE),
                        );
                    }
                    UpdateState::Error(err) => {
                        ui.label(
                            RichText::new(format!(
                                "{}: {err}",
                                tr(en, "업데이트 오류", "Update error")
                            ))
                            .color(CAUTION),
                        );
                    }
                }

                ui.horizontal_wrapped(|ui| {
                    if ui_button(
                        ui,
                        tr(en, "업데이트 확인", "Check for updates"),
                        FrameTone::Iron,
                        !updater.busy(),
                    )
                    .clicked()
                    {
                        trigger_check = true;
                    }
                    if ui
                        .small_button(
                            RichText::new(tr(en, "GitHub 릴리즈", "GitHub Releases"))
                                .color(DIM),
                        )
                        .clicked()
                    {
                        open_url = Some(format!(
                            "https://github.com/{}/releases",
                            updater::REPO
                        ));
                    }
                });

                if trigger_check {
                    updater.check(false);
                }
                if trigger_download {
                    updater.download_and_install();
                }
                if trigger_install && updater.install_ready() {
                    *request_exit = true;
                }
                if let Some(url) = open_url {
                    if let Err(err) = updater::open_external_url(&url) {
                        self.notice = err;
                    }
                }
            },
        );
    }

}

#[cfg(test)]
mod tests;

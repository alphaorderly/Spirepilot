use super::{
    style_kit::{
        bevel_box, item_card, section_box, section_box_with_meta, singleline_input,
        two_column_split_with, ui_bar_note, ui_button, ui_shortcut_chip, ui_tab_button,
        ui_toggle_row, FrameTone,
    },
    theme::{
        body_text, bold_font, mono_font, tr, BG, CAUTION, DIM, GOLD, INK, MUTED, POSITIVE,
        SURFACE_ALT,
    },
};
#[cfg(test)]
use crate::coach::CodexBracket;
use crate::{
    coach::{Coach, Settings},
    platform::updater::{self, AppUpdater, UpdateState},
};
use eframe::egui::{self, Margin, RichText};
use std::path::Path;

mod ai_settings;
mod codex;
mod tier_packs;
pub use ai_settings::AiPage;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    CardTiers,
    AiProfiles,
}

pub struct Preferences {
    pub draft: Settings,
    pub tab: SettingsTab,
    selected: String,
    key: String,
    confirm_delete_key: bool,
    confirm_delete_profile: bool,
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
            confirm_delete_profile: false,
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

    pub fn has_unsaved_changes(&self, coach: &Coach) -> bool {
        let mut current = coach.settings.clone();
        current.position = current.normalized_position().to_owned();
        self.draft != current || !self.key.trim().is_empty()
    }

    pub fn discard_changes(&mut self, coach: &Coach) {
        let mut current = coach.settings.clone();
        current.position = current.normalized_position().to_owned();
        self.draft = current;
        self.key.clear();
        self.confirm_delete_key = false;
        self.confirm_delete_profile = false;
        if !self.draft.profiles.iter().any(|p| p.id == self.selected) {
            self.selected = self.draft.ai_profile.clone();
        }
    }

    fn select(&mut self, id: String) {
        if self.selected != id {
            self.selected = id;
            self.key.clear();
            self.confirm_delete_key = false;
            self.confirm_delete_profile = false;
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
                self.confirm_delete_profile = false;
                self.notice = tr(en, "설정을 저장했습니다.", "Settings saved.").into();
                true
            }
            Err(err) => {
                self.notice = err;
                false
            }
        }
    }

    pub fn settings_header(&mut self, ui: &mut egui::Ui, en: bool) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(en, "설정", "Settings"))
                    .font(bold_font(20.0))
                    .color(INK),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let shortcut = if cfg!(target_os = "macos") {
                    "⌘,"
                } else {
                    "Ctrl+,"
                };
                ui.label(RichText::new(shortcut).font(mono_font(12.0)).color(DIM));
            });
        });
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (tab, ko, eng) in [
                (SettingsTab::General, "일반 · 오버레이", "General & Overlay"),
                (
                    SettingsTab::CardTiers,
                    "카드 티어 · Codex",
                    "Card Tiers & Codex",
                ),
                (SettingsTab::AiProfiles, "AI · RL 엔진", "AI & RL Engine"),
            ] {
                if ui_tab_button(ui, tr(en, ko, eng), self.tab == tab).clicked() {
                    self.tab = tab;
                    self.clear_notices();
                }
            }
        });
    }

    pub fn settings_body(
        &mut self,
        ui: &mut egui::Ui,
        coach: &mut Coach,
        updater: &mut AppUpdater,
        bridge_outdated: &mut bool,
        request_exit: &mut bool,
        en: bool,
    ) {
        match self.tab {
            SettingsTab::General => {
                self.settings_general(ui, coach, updater, bridge_outdated, request_exit, en)
            }
            SettingsTab::CardTiers => self.settings_card_tiers(ui, coach, en),
            SettingsTab::AiProfiles => self.ai_settings(ui, coach, en),
        }
    }

    pub fn settings_footer(
        &mut self,
        ui: &mut egui::Ui,
        coach: &mut Coach,
        warnings: &[String],
        en: bool,
    ) {
        let dirty = self.has_unsaved_changes(coach);
        if dirty {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(tr(
                        en,
                        "저장되지 않은 변경 사항이 있습니다.",
                        "You have unsaved changes.",
                    ))
                    .font(bold_font(13.0))
                    .color(GOLD),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                    if ui_button(ui, tr(en, "되돌리기", "Discard"), FrameTone::Iron, true).clicked()
                    {
                        self.discard_changes(coach);
                        self.notice =
                            tr(en, "변경 사항을 되돌렸습니다.", "Changes discarded.").into();
                    }
                });
            });
        }
        if !self.notice.is_empty() {
            ui.label(body_text(&self.notice, 12.5, GOLD));
        }
        if self.tab != SettingsTab::AiProfiles && !coach.status.is_empty() {
            ui.label(body_text(&coach.status, 12.5, MUTED));
        }
        for warning in warnings {
            ui.label(body_text(warning, 12.5, CAUTION));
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
        two_column_split_with(
            ui,
            660.0,
            0.55,
            16.0,
            self,
            |ui, prefs| {
                // Left: Language & In-Game Overlay + Global Shortcuts
                section_box(
                    ui,
                    tr(en, "언어 및 인게임 오버레이", "Language & in-game overlay"),
                    FrameTone::Iron,
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr(en, "언어", "Language"))
                                    .size(12.5)
                                    .color(MUTED),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    for (code, label) in [("en", "English"), ("ko", "한국어")] {
                                        if ui_tab_button(ui, label, prefs.draft.language == code)
                                            .clicked()
                                        {
                                            prefs.draft.language = code.to_owned();
                                        }
                                    }
                                },
                            );
                        });

                        ui_toggle_row(
                            ui,
                            &mut prefs.draft.show_overlay,
                            tr(en, "게임 오버레이 표시", "Show game overlay"),
                            true,
                        );
                        ui_toggle_row(
                            ui,
                            &mut prefs.draft.show_guide,
                            tr(en, "런 코치 가이드 표시", "Show run coach guide"),
                            true,
                        );

                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(tr(en, "가이드 기준 위치", "Guide anchor"))
                                    .size(12.5)
                                    .color(MUTED),
                            );
                            for (key, ko, eng) in [
                                ("bottom-left", "좌하단", "Bottom-L"),
                                ("bottom-right", "우하단", "Bottom-R"),
                                ("top-left", "좌상단", "Top-L"),
                                ("top-right", "우상단", "Top-R"),
                            ] {
                                if ui_tab_button(ui, tr(en, ko, eng), prefs.draft.position == key)
                                    .clicked()
                                {
                                    prefs.draft.position = key.to_owned();
                                }
                            }
                        });

                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr(en, "오버레이 글자 크기", "Overlay text size"))
                                    .size(12.5)
                                    .color(MUTED),
                            );
                            ui.add(
                                egui::Slider::new(&mut prefs.draft.font_size, 12.0..=24.0)
                                    .step_by(1.0)
                                    .show_value(false),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!("{:.0} px", prefs.draft.font_size))
                                            .font(mono_font(12.0))
                                            .color(INK),
                                    );
                                },
                            );
                        });

                        ui.add_space(2.0);
                        bevel_box(
                            ui,
                            FrameTone::Gold,
                            BG,
                            false,
                            Margin::symmetric(14, 10),
                            None,
                            |ui| {
                                ui.label(
                                    RichText::new(tr(en, "미리보기", "PREVIEW"))
                                        .font(mono_font(10.5))
                                        .color(DIM),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(tr(
                                        en,
                                        "이번 보상에 맞는 카드를 비교합니다 · 관측 승률 58.4%",
                                        "Compare the offered cards · Pick WR 58.4%",
                                    ))
                                    .font(bold_font(prefs.draft.font_size))
                                    .color(GOLD),
                                );
                            },
                        );
                    },
                );

                ui.add_space(14.0);
                let mod_hint = if cfg!(target_os = "macos") {
                    "Fixed · Option + Shift + Key"
                } else {
                    "Fixed · Alt + Shift + Key"
                };
                section_box_with_meta(
                    ui,
                    tr(en, "전역 단축키", "Global shortcuts"),
                    Some((mod_hint, DIM)),
                    FrameTone::Iron,
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        let rows = [
                            (
                                ("R", "AI 설명 / 취소", "AI explain / cancel", true),
                                ("V", "통합 덱 인스펙터", "Unified deck inspector", false),
                            ),
                            (
                                ("T", "전투·지도 대안 전환", "Alt combat line / route", false),
                                ("G", "인게임 가이드 전환", "Toggle in-game guide", false),
                            ),
                            (
                                ("D", "상세 / 다음 페이지", "Details / next page", false),
                                (
                                    "M",
                                    "협동 파티 바 미리보기",
                                    "Preview co-op party bar",
                                    false,
                                ),
                            ),
                        ];
                        for (left_item, right_item) in rows {
                            ui.columns(2, |cols| {
                                ui_shortcut_chip(
                                    &mut cols[0],
                                    left_item.0,
                                    tr(en, left_item.1, left_item.2),
                                    left_item.3,
                                );
                                ui_shortcut_chip(
                                    &mut cols[1],
                                    right_item.0,
                                    tr(en, right_item.1, right_item.2),
                                    right_item.3,
                                );
                            });
                        }
                    },
                );
            },
            |ui, prefs| {
                // Right: Bridge Connection + App Auto-Update + Data & License
                let bridge_meta = if *bridge_outdated {
                    (tr(en, "갱신 필요", "Update needed"), GOLD)
                } else {
                    (tr(en, "설치됨", "Installed"), POSITIVE)
                };
                section_box_with_meta(
                    ui,
                    tr(en, "게임 브리지 연결", "Game bridge connection"),
                    Some(bridge_meta),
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
                            FrameTone::Gold,
                            true,
                        )
                        .clicked()
                        {
                            prefs.bridge_notice =
                                Some(match crate::platform::game::install_bridge() {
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
                        if let Some(result) = &prefs.bridge_notice {
                            match result {
                                Ok(msg) => ui_bar_note(ui, POSITIVE, msg, POSITIVE),
                                Err(err) => ui_bar_note(ui, CAUTION, err, CAUTION),
                            }
                        }
                        ui.label(body_text(
                            tr(
                                en,
                                "게임을 종료한 상태에서 설치한 뒤 게임의 모드 사용 설정을 확인하세요.",
                                "Install while the game is closed, then enable mods in the game.",
                            ),
                            12.0,
                            MUTED,
                        ));
                    },
                );

                ui.add_space(14.0);
                prefs.settings_app_update(ui, coach, updater, request_exit, en);

                ui.add_space(14.0);
                section_box(
                    ui,
                    tr(en, "데이터 및 라이선스", "Data & license"),
                    FrameTone::Iron,
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        item_card(ui, FrameTone::Iron, false, Margin::symmetric(12, 8), |ui| {
                            ui.collapsing(
                                RichText::new(tr(
                                    en,
                                    "이전 Spirepilot / Spiresmith 설정 가져오기",
                                    "Import Spirepilot / Spiresmith settings",
                                ))
                                .size(12.5)
                                .color(INK),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = 6.0;
                                    ui.label(body_text(
                                        tr(
                                            en,
                                            "이전 설정이 들어 있는 폴더를 선택하거나 경로를 입력하세요.",
                                            "Choose or paste the folder containing your previous settings.",
                                        ),
                                        12.0,
                                        MUTED,
                                    ));
                                    let hint = if cfg!(target_os = "macos") {
                                        tr(
                                            en,
                                            "예: ~/Library/Application Support/spirepilot",
                                            "e.g. ~/Library/Application Support/spirepilot",
                                        )
                                    } else {
                                        tr(
                                            en,
                                            "예: C:\\Users\\...\\AppData\\Roaming\\spirepilot",
                                            "e.g. C:\\Users\\...\\AppData\\Roaming\\spirepilot",
                                        )
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        ui.add(singleline_input(&mut prefs.legacy, hint, 180.0));
                                        if ui_button(
                                            ui,
                                            tr(en, "찾아보기", "Browse"),
                                            FrameTone::Iron,
                                            true,
                                        )
                                        .clicked()
                                        {
                                            if let Some(picked) = pick_native_folder(tr(
                                                en,
                                                "이전 설정 폴더 선택",
                                                "Select previous settings folder",
                                            )) {
                                                prefs.legacy = picked;
                                            }
                                        }
                                        if ui_button(
                                            ui,
                                            tr(en, "가져오기", "Import"),
                                            FrameTone::Gold,
                                            !prefs.legacy.trim().is_empty(),
                                        )
                                        .clicked()
                                        {
                                            let path = prefs.legacy.trim().trim_matches('"');
                                            match coach.import_legacy(Path::new(path)) {
                                                Ok(()) => {
                                                    *prefs = Self::new(&coach.settings);
                                                    prefs.notice = tr(
                                                        en,
                                                        "이전 설정을 가져왔습니다.",
                                                        "Imported previous settings.",
                                                    )
                                                    .into();
                                                }
                                                Err(e) => prefs.notice = e,
                                            }
                                        }
                                    });
                                },
                            );
                        });

                        item_card(ui, FrameTone::Iron, false, Margin::symmetric(12, 8), |ui| {
                            ui.collapsing(
                                RichText::new(tr(
                                    en,
                                    "글꼴 라이선스 (GyeonggiBatang)",
                                    "Font license (GyeonggiBatang)",
                                ))
                                .size(12.5)
                                .color(MUTED),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = 6.0;
                                    ui.label(body_text(
                                        include_str!(
                                            "../../../assets/fonts/LICENSE-GyeonggiBatang.txt"
                                        ),
                                        12.0,
                                        MUTED,
                                    ));
                                    ui.hyperlink_to(
                                        RichText::new(tr(
                                            en,
                                            "경기도 공식 배포 서체 안내 열기",
                                            "Open official Gyeonggi font page",
                                        ))
                                        .color(GOLD),
                                        "https://www.gg.go.kr/contents/contents.do?ciIdx=679&menuId=2457",
                                    );
                                },
                            );
                        });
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
        let cur_ver = updater::current_version();
        let sha = updater::short_sha();
        let ver_meta = if sha.is_empty() {
            format!("v{cur_ver}")
        } else {
            format!("v{cur_ver} ({sha})")
        };
        section_box_with_meta(
            ui,
            tr(en, "앱 자동 업데이트", "App auto-update"),
            Some((&ver_meta, MUTED)),
            tone,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;

                let mut auto_check = self.draft.app_auto_update;
                if ui_toggle_row(
                    ui,
                    &mut auto_check,
                    tr(
                        en,
                        "앱 시작 시 GitHub 릴리즈 자동 확인",
                        "Check GitHub Releases on startup",
                    ),
                    true,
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
                        ui.label(body_text(
                            tr(
                                en,
                                "GitHub 최신 릴리즈를 확인해 새 버전을 원클릭으로 설치합니다.",
                                "Checks the latest GitHub Release for one-click verified updates.",
                            ),
                            12.5,
                            MUTED,
                        ));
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
                                format!("Spire Visor is up to date (v{latest}).")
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
                                    let preview: String =
                                        info.notes.lines().take(10).collect::<Vec<_>>().join("\n");
                                    ui.label(body_text(preview, 12.5, MUTED));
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
                        ui.label(body_text(
                            if en {
                                format!("Verified v{version} downloaded to: {}", path.display())
                            } else {
                                format!(
                                    "검증된 v{version} 파일이 다운로드되었습니다: {}",
                                    path.display()
                                )
                            },
                            12.5,
                            POSITIVE,
                        ));
                    }
                    UpdateState::Error(err) => {
                        ui.label(body_text(
                            format!("{}: {err}", tr(en, "업데이트 오류", "Update error")),
                            12.5,
                            CAUTION,
                        ));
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
                    if ui_button(
                        ui,
                        tr(en, "GitHub 릴리즈", "GitHub Releases"),
                        FrameTone::Iron,
                        true,
                    )
                    .clicked()
                    {
                        open_url = Some(format!("https://github.com/{}/releases", updater::REPO));
                    }
                });

                if trigger_check {
                    updater.check(false);
                }
                if trigger_download && updater.download_and_install() {
                    *request_exit = true;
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

pub(super) fn pick_native_folder(prompt: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let escaped = prompt.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("POSIX path of (choose folder with prompt \"{escaped}\")");
        let out = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
            .ok()?;
        if out.status.success() {
            let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !path.is_empty() {
                return Some(path);
            }
        }
        None
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = prompt;
        None
    }
}

pub(super) fn pick_native_file(prompt: &str, extensions: &[&str]) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let escaped = prompt.replace('\\', "\\\\").replace('"', "\\\"");
        let type_clause = if extensions.is_empty() {
            String::new()
        } else {
            let list = extensions
                .iter()
                .map(|ext| format!("\"{ext}\""))
                .collect::<Vec<_>>()
                .join(", ");
            format!(" of type {{{list}}}")
        };
        let script = format!("POSIX path of (choose file{type_clause} with prompt \"{escaped}\")");
        let out = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
            .ok()?;
        if out.status.success() {
            let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !path.is_empty() {
                return Some(path);
            }
        }
        None
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (prompt, extensions);
        None
    }
}

#[cfg(test)]
mod tests;

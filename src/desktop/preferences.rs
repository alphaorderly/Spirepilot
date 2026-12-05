use super::{
    style_kit::{
        bevel_box, section_box, ui_bar_note, ui_button, ui_divider, ui_ledger_row, ui_tab_button,
        FrameTone,
    },
    theme::{bold_font, tr, CAUTION, GOLD, INK, MUTED, POSITIVE, SURFACE_ALT},
};
use crate::coach::{
    sample_tier_pack_template, Coach, CodexBracket, CodexConnection, Settings, TierDisplayMode,
    TierImportState,
};
use eframe::egui::{self, Margin, RichText, TextEdit};
use std::path::Path;

mod ai_settings;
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

    fn format_import_notice(name: &str, report: &crate::coach::ImportReport, en: bool) -> String {
        let mut msg = if en {
            format!("Saved '{name}' ({} cards matched).", report.matched)
        } else {
            format!("'{name}' 저장 및 적용 완료 ({}장 매칭).", report.matched)
        };
        if !report.unmatched.is_empty() {
            let preview: Vec<&str> = report.unmatched.iter().take(4).map(String::as_str).collect();
            let suffix = if report.unmatched.len() > 4 { "…" } else { "" };
            msg.push_str(&if en {
                format!(
                    " Unmatched ({}): {}{suffix}",
                    report.unmatched.len(),
                    preview.join(", ")
                )
            } else {
                format!(
                    " 미인식 ({}건): {}{suffix}",
                    report.unmatched.len(),
                    preview.join(", ")
                )
            });
        }
        msg
    }

    fn settings_card_tiers(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        if self.draft.active_tier_pack != coach.settings.active_tier_pack
            && matches!(coach.tier_import, TierImportState::Finished(Ok(_)))
        {
            self.draft.active_tier_pack = coach.settings.active_tier_pack.clone();
            self.draft.tier_display = coach.settings.tier_display;
        }

        section_box(
            ui,
            tr(
                en,
                "Spire Codex 통계 기준 (승천 · 숙련도)",
                "Spire Codex Stats Bracket (Ascension & Skill)",
            ),
            FrameTone::Gold,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal_wrapped(|ui| {
                    for bracket in CodexBracket::ALL {
                        if ui_tab_button(
                            ui,
                            bracket.label(en),
                            self.draft.codex_bracket == bracket,
                        )
                        .clicked()
                        {
                            self.draft.codex_bracket = bracket;
                            self.save(coach, en);
                        }
                    }
                });
                ui_bar_note(ui, GOLD, self.draft.codex_bracket.description(en), INK);
                ui_bar_note(
                    ui,
                    MUTED,
                    tr(
                        en,
                        "멀티플레이어 런에서는 승률 구간 대신 해당 인원수의 A10 통계를 사용하며, 표본이 적은 카드는 패치 변경 이력을 확인한 뒤 이전 패치 합산으로 폴백합니다.",
                        "In co-op runs, win-rate brackets fall back to party-size A10 stats. Cards with thin patch samples fall back across patches only after verifying patch changelogs.",
                    ),
                    MUTED,
                );

                ui_divider(ui, FrameTone::Iron);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr(en, "티어 표시 방식", "Tier display mode")).color(MUTED),
                    );
                    for mode in TierDisplayMode::ALL {
                        if ui_tab_button(ui, mode.label(en), self.draft.tier_display == mode)
                            .clicked()
                        {
                            self.draft.tier_display = mode;
                            self.save(coach, en);
                        }
                    }
                });
            },
        );

        ui.add_space(10.0);
        let packs: Vec<_> = coach.tier_packs().to_vec();
        section_box(
            ui,
            tr(en, "커스텀 티어 팩", "Custom Tier Packs"),
            if !coach.settings.active_tier_pack.is_empty() {
                FrameTone::Gold
            } else {
                FrameTone::Iron
            },
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui_bar_note(
                    ui,
                    MUTED,
                    tr(
                        en,
                        "개인용 티어리스트나 Spire Codex 공유 티어리스트를 로컬에 저장해 통계와 나란히 비교할 수 있습니다. 패치 버전이 기록된 팩은 게임 업데이트로 변경된 카드를 자동으로 보류 표시합니다.",
                        "Keep personal or Spire Codex shared tier lists locally to compare alongside live stats. Packs with a game patch tag automatically flag cards changed in newer patches.",
                    ),
                    MUTED,
                );

                if packs.is_empty() {
                    ui.label(
                        RichText::new(tr(
                            en,
                            "저장된 커스텀 티어 팩이 없습니다. 아래에서 공유 링크나 텍스트/JSON으로 추가하세요.",
                            "No custom tier packs saved yet. Import a shared link or paste text/JSON below.",
                        ))
                        .color(MUTED),
                    );
                } else {
                    for pack in &packs {
                        let active = coach.settings.active_tier_pack == pack.id;
                        bevel_box(
                            ui,
                            if active {
                                FrameTone::Gold
                            } else {
                                FrameTone::Iron
                            },
                            SURFACE_ALT,
                            false,
                            Margin::symmetric(12, 8),
                            None,
                            |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(&pack.name)
                                            .font(bold_font(14.0))
                                            .color(if active { GOLD } else { INK }),
                                    );
                                    let mut meta = vec![if en {
                                        format!("{} cards", pack.card_count)
                                    } else {
                                        format!("{}장", pack.card_count)
                                    }];
                                    if !pack.author.is_empty() {
                                        meta.push(pack.author.clone());
                                    }
                                    if !pack.game_version.is_empty() {
                                        meta.push(pack.game_version.clone());
                                    }
                                    if !pack.updated_at.is_empty() {
                                        meta.push(pack.updated_at.clone());
                                    }
                                    ui.label(
                                        RichText::new(meta.join(" · ")).size(12.5).color(MUTED),
                                    );
                                });
                                if !pack.source_url.is_empty() {
                                    ui.hyperlink_to(
                                        tr(en, "원본 출처 열기", "Open source"),
                                        &pack.source_url,
                                    );
                                }
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    if ui_button(
                                        ui,
                                        if active {
                                            tr(en, "적용 해제", "Deactivate")
                                        } else {
                                            tr(en, "적용", "Activate")
                                        },
                                        if active {
                                            FrameTone::Iron
                                        } else {
                                            FrameTone::Gold
                                        },
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.draft.active_tier_pack = if active {
                                            String::new()
                                        } else {
                                            pack.id.clone()
                                        };
                                        if !active
                                            && self.draft.tier_display == TierDisplayMode::CodexOnly
                                        {
                                            self.draft.tier_display = TierDisplayMode::Both;
                                        }
                                        self.save(coach, en);
                                    }
                                    if !pack.codex_share_id.is_empty()
                                        && ui_button(
                                            ui,
                                            tr(en, "다시 불러오기", "Refresh"),
                                            FrameTone::Iron,
                                            coach.tier_import != TierImportState::Fetching,
                                        )
                                        .clicked()
                                    {
                                        self.notice.clear();
                                        coach.import_codex_shared_tierlist(&pack.codex_share_id);
                                    }
                                    let confirming =
                                        self.confirm_delete_pack.as_deref() == Some(&pack.id);
                                    if ui_button(
                                        ui,
                                        if confirming {
                                            tr(en, "삭제 확인", "Confirm delete")
                                        } else {
                                            tr(en, "삭제", "Delete")
                                        },
                                        FrameTone::Crimson,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        if confirming {
                                            self.confirm_delete_pack = None;
                                            match coach.delete_tier_pack(&pack.id) {
                                                Ok(()) => {
                                                    self.draft.active_tier_pack =
                                                        coach.settings.active_tier_pack.clone();
                                                    self.notice = tr(
                                                        en,
                                                        "커스텀 티어 팩을 삭제했습니다.",
                                                        "Deleted custom tier pack.",
                                                    )
                                                    .into();
                                                }
                                                Err(e) => self.notice = e,
                                            }
                                        } else {
                                            self.confirm_delete_pack = Some(pack.id.clone());
                                        }
                                    }
                                });
                            },
                        );
                    }
                }
            },
        );

        ui.add_space(10.0);
        section_box(
            ui,
            tr(en, "티어 팩 가져오기", "Import Tier Pack"),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(
                    RichText::new(tr(
                        en,
                        "1. Spire Codex 공유 티어리스트 불러오기",
                        "1. Import Spire Codex Shared Tier List",
                    ))
                    .font(bold_font(13.5))
                    .color(INK),
                );
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        TextEdit::singleline(&mut self.tier_share_input)
                            .desired_width(ui.available_width().max(180.0) - 120.0)
                            .hint_text(tr(
                                en,
                                "공유 URL 또는 share ID 입력",
                                "Paste shared URL or share ID",
                            )),
                    );
                    if resp.changed() {
                        coach.clear_tier_import();
                    }
                    if ui_button(
                        ui,
                        tr(en, "불러오기", "Fetch"),
                        FrameTone::Gold,
                        !self.tier_share_input.trim().is_empty()
                            && coach.tier_import != TierImportState::Fetching,
                    )
                    .clicked()
                    {
                        self.notice.clear();
                        coach.import_codex_shared_tierlist(&self.tier_share_input);
                    }
                });
                match &coach.tier_import {
                    TierImportState::Idle => {}
                    TierImportState::Fetching => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tr(
                                en,
                                "공유 티어리스트 불러오는 중…",
                                "Fetching shared tier list…",
                            ));
                        });
                    }
                    TierImportState::Finished(Ok(msg)) => {
                        ui.colored_label(POSITIVE, msg);
                    }
                    TierImportState::Finished(Err(msg)) => {
                        ui.colored_label(CAUTION, msg);
                    }
                }

                ui_divider(ui, FrameTone::Iron);
                ui.label(
                    RichText::new(tr(
                        en,
                        "2. 텍스트 / JSON 직접 붙여넣기",
                        "2. Paste Text or JSON",
                    ))
                    .font(bold_font(13.5))
                    .color(INK),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.tier_pack_name)
                            .desired_width(180.0)
                            .hint_text(tr(en, "팩 이름 (예: 내 참고 티어)", "Pack name")),
                    );
                    ui.add(
                        TextEdit::singleline(&mut self.tier_pack_author)
                            .desired_width(130.0)
                            .hint_text(tr(en, "작성자 (선택)", "Author (optional)")),
                    );
                    ui.add(
                        TextEdit::singleline(&mut self.tier_pack_version)
                            .desired_width(110.0)
                            .hint_text(tr(en, "패치 (예: v0.114.0)", "Patch (e.g. v0.114.0)")),
                    );
                });
                ui.add(
                    TextEdit::multiline(&mut self.tier_pack_text)
                        .desired_rows(5)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr(
                            en,
                            "S: Battle Trance, Ashen Strike - 메모\n또는 표준 JSON 붙여넣기",
                            "S: Battle Trance, Ashen Strike - note\nor paste standard JSON",
                        )),
                );
                ui.horizontal_wrapped(|ui| {
                    if ui_button(
                        ui,
                        tr(en, "저장 및 적용", "Save & Activate"),
                        FrameTone::Gold,
                        !self.tier_pack_text.trim().is_empty(),
                    )
                    .clicked()
                    {
                        match coach.import_tier_pack_text(
                            &self.tier_pack_text,
                            &self.tier_pack_name,
                            &self.tier_pack_author,
                            &self.tier_pack_version,
                        ) {
                            Ok((summary, report)) => {
                                self.draft.active_tier_pack =
                                    coach.settings.active_tier_pack.clone();
                                self.draft.tier_display = coach.settings.tier_display;
                                self.notice =
                                    Self::format_import_notice(&summary.name, &report, en);
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                    if ui_button(
                        ui,
                        tr(en, "예시 채우기", "Fill example"),
                        FrameTone::Iron,
                        true,
                    )
                    .clicked()
                    {
                        if self.tier_pack_name.trim().is_empty() {
                            self.tier_pack_name =
                                tr(en, "내 참고 티어", "My Reference Tiers").into();
                        }
                        self.tier_pack_text = sample_tier_pack_template(en).into();
                    }
                });

                ui_divider(ui, FrameTone::Iron);
                ui.label(
                    RichText::new(tr(
                        en,
                        "3. 로컬 JSON / TXT 파일에서 가져오기",
                        "3. Import from Local JSON / TXT File",
                    ))
                    .font(bold_font(13.5))
                    .color(INK),
                );
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.tier_pack_file)
                            .desired_width(ui.available_width().max(180.0) - 120.0)
                            .hint_text(tr(
                                en,
                                "티어 팩 파일 경로 (.json 또는 .txt)",
                                "Path to tier pack file (.json or .txt)",
                            )),
                    );
                    if ui_button(
                        ui,
                        tr(en, "파일 가져오기", "Import file"),
                        FrameTone::Iron,
                        !self.tier_pack_file.trim().is_empty(),
                    )
                    .clicked()
                    {
                        let path = self.tier_pack_file.trim().trim_matches('"');
                        match coach.import_tier_pack_file(Path::new(path)) {
                            Ok((summary, report)) => {
                                self.draft.active_tier_pack =
                                    coach.settings.active_tier_pack.clone();
                                self.draft.tier_display = coach.settings.tier_display;
                                self.tier_pack_file.clear();
                                self.notice =
                                    Self::format_import_notice(&summary.name, &report, en);
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                });
            },
        );
    }

    fn settings_codex(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        let saved_key = coach.codex_has_key();
        let has_codex = matches!(saved_key, Ok(true));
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
                    match &saved_key {
                        Ok(true) => tr(en, "이 기기에 키 저장됨", "Key saved on this device"),
                        Ok(false) => tr(
                            en,
                            "저장된 키 없음 · 공개 API 사용",
                            "No saved key · public API",
                        ),
                        Err(_) => tr(en, "저장된 키 읽기 실패", "Could not read saved key"),
                    },
                    if has_codex { POSITIVE } else { CAUTION },
                );
                ui_ledger_row(
                    ui,
                    "LIMIT",
                    tr(
                        en,
                        "키 없이 분당 15회 · 유효한 등록 키로 분당 60회 이상",
                        "15/min without a key, 60+/min with a valid key (per endpoint)",
                    ),
                    MUTED,
                );
                ui_ledger_row(ui, "STORAGE", "spirepilot-keys/spire-codex.txt", MUTED);
                ui.hyperlink_to(
                    tr(
                        en,
                        "Spire Codex에서 키 발급·사용 내역 확인",
                        "Manage keys and view usage on Spire Codex",
                    ),
                    "https://spire-codex.com/profile",
                );

                ui.add_space(4.0);
                let input = ui.add(
                    TextEdit::singleline(&mut self.codex_key)
                        .password(true)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr(
                            en,
                            "sk-codex-로 시작하는 키 입력",
                            "Enter a key starting with sk-codex-",
                        )),
                );
                if input.changed() {
                    coach.clear_codex_test();
                    self.notice.clear();
                    self.confirm_delete_codex_key = false;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui_button(
                        ui,
                        tr(en, "키 저장 및 연결 확인", "Save key and test"),
                        FrameTone::Gold,
                        !self.codex_key.trim().is_empty(),
                    )
                    .clicked()
                    {
                        match coach.save_codex_key_and_test(&self.codex_key) {
                            Ok(()) => {
                                self.codex_key.clear();
                                self.confirm_delete_codex_key = false;
                                self.notice.clear();
                            }
                            Err(e) => {
                                coach.clear_codex_test();
                                self.notice = e;
                            }
                        }
                    }
                    if ui_button(
                        ui,
                        if !self.codex_key.trim().is_empty() {
                            tr(en, "저장 전 연결 확인", "Test without saving")
                        } else if matches!(saved_key, Ok(false)) {
                            tr(en, "공개 API 연결 확인", "Test public API")
                        } else {
                            tr(en, "저장된 키로 연결 확인", "Test with saved key")
                        },
                        FrameTone::Iron,
                        coach.codex_connection != CodexConnection::Checking,
                    )
                    .clicked()
                    {
                        self.notice.clear();
                        coach.test_codex_connection(&self.codex_key);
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
                            self.notice = coach
                                .remove_codex_key()
                                .map(|_| {
                                    self.codex_key.clear();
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
                match &coach.codex_connection {
                    CodexConnection::Idle => {}
                    CodexConnection::Checking => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tr(en, "연결 확인 중…", "Testing connection…"));
                        });
                    }
                    CodexConnection::Finished(Ok(message)) => {
                        ui.colored_label(INK, message);
                    }
                    CodexConnection::Finished(Err(message)) => {
                        ui.colored_label(CAUTION, message);
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{epaint::Shape, Event, PointerButton, Pos2, Rect};
    use std::collections::HashMap;

    fn click(pos: Pos2) -> Vec<Event> {
        let mut events = vec![Event::PointerMoved(pos)];
        for pressed in [true, false] {
            events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        events
    }

    #[test]
    fn pasted_codex_key_can_be_tested_before_saving() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().into());
        coach.settings.language = "en".into();
        coach.set_offline(true);
        let mut prefs = Preferences::new(&coach.settings);
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let mut render = |events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(720., 520.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| prefs.settings_codex(ui, &mut coach, true));
            })
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5)),
                _ => None,
            })
            .collect::<HashMap<_, _>>()
        };
        let initial = render(vec![]);
        render(click(initial["Enter a key starting with sk-codex-"]));
        let draft = render(vec![Event::Paste("sk-codex-ui-test".into())]);
        let preview = render(click(draft["Test without saving"]));
        assert!(preview.contains_key("Connection testing is unavailable in offline mode."));
        let path = dir.path().join("spirepilot-keys/spire-codex.txt");
        assert!(!path.exists());
        render(click(preview["Save key and test"]));
        let saved = render(vec![]);
        assert!(saved.contains_key("Key saved on this device"));
        assert!(saved.contains_key("Test with saved key"));
        assert!(!saved.contains_key("Testing connection…"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "sk-codex-ui-test");
    }

    #[test]
    fn card_tiers_tab_updates_bracket_and_imports_custom_pack() {
        let dir = tempfile::tempdir().unwrap();
        let mut coach = Coach::open(dir.path().into());
        coach.settings.language = "en".into();
        coach.set_offline(true);
        let mut prefs = Preferences::new(&coach.settings);
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let render = |prefs: &mut Preferences, coach: &mut Coach, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(760., 980.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| prefs.settings_card_tiers(ui, coach, true));
            })
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5)),
                _ => None,
            })
            .collect::<HashMap<_, _>>()
        };

        let initial = render(&mut prefs, &mut coach, vec![]);
        render(&mut prefs, &mut coach, click(initial["A10 WR 50%+"]));
        assert_eq!(coach.settings.codex_bracket, CodexBracket::Wr50);

        let after_bracket = render(&mut prefs, &mut coach, vec![]);
        render(&mut prefs, &mut coach, click(after_bracket["Fill example"]));
        let filled = render(&mut prefs, &mut coach, vec![]);
        render(&mut prefs, &mut coach, click(filled["Save & Activate"]));
        assert_eq!(coach.tier_packs().len(), 1);
        assert_eq!(coach.settings.active_tier_pack, "my-reference-tiers");
        assert!(prefs.notice.contains("cards matched"));
    }
}

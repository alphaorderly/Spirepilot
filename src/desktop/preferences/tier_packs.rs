use super::super::{
    style_kit::{
        item_card, section_box, section_box_with_meta, singleline_input, two_column_split_with,
        ui_bar_note, ui_button, ui_divider, ui_pill_badge, ui_tab_button, FrameTone,
    },
    theme::{
        body_text, bold_font, mono_font, tr, CAUTION, DIM, GOLD, INK, MUTED, POSITIVE,
        POSITIVE_STROKE, POSITIVE_TINT,
    },
};
use super::{pick_native_file, Preferences};
use crate::coach::{
    sample_tier_pack_template, Coach, CodexBracket, TierDisplayMode, TierImportState,
};
use eframe::egui::{self, Margin, RichText, TextEdit};
use std::path::Path;

impl Preferences {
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

    pub(super) fn settings_card_tiers(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        if self.draft.active_tier_pack != coach.settings.active_tier_pack
            && matches!(coach.tier_import, TierImportState::Finished(Ok(_)))
        {
            self.draft.active_tier_pack = coach.settings.active_tier_pack.clone();
            self.draft.tier_display = coach.settings.tier_display;
        }

        let mut shared = (self, coach);
        two_column_split_with(
            ui,
            680.0,
            0.59,
            16.0,
            &mut shared,
            |ui, (prefs, coach)| {
                prefs.settings_card_tiers_left(ui, coach, en);
            },
            |ui, (prefs, coach)| {
                // Right column: Spire Codex API Key
                prefs.settings_codex(ui, coach, en);
            },
        );
    }

    fn settings_card_tiers_left(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
                // Left column: Spire Codex Stats Bracket + Custom Tier Packs + Import
                section_box_with_meta(
                    ui,
                    tr(
                        en,
                        "Spire Codex 통계 기준 (승천 · 숙련도)",
                        "Spire Codex stats bracket",
                    ),
                    Some((tr(en, "자동 저장", "Auto-saved"), POSITIVE)),
                    FrameTone::Iron,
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
                        ui.label(body_text(
                            tr(
                                en,
                                "멀티플레이어 런에서는 승률 구간 대신 해당 인원수의 A10 통계를 사용하며, 표본이 적은 카드는 패치 변경 이력을 확인한 뒤 이전 패치 합산으로 폴백합니다.",
                                "Co-op runs auto-fallback to party-size A10 stats; thin patches verify changelogs before widening.",
                            ),
                            11.5,
                            DIM,
                        ));

                        ui_divider(ui, FrameTone::Iron);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(tr(en, "티어 표시 방식", "Tier display"))
                                    .size(12.5)
                                    .color(MUTED),
                            );
                            for mode in TierDisplayMode::ALL {
                                if ui_tab_button(
                                    ui,
                                    mode.label(en),
                                    self.draft.tier_display == mode,
                                )
                                .clicked()
                                {
                                    self.draft.tier_display = mode;
                                    self.save(coach, en);
                                }
                            }
                        });
                    },
                );

                ui.add_space(14.0);
                let packs: Vec<_> = coach.tier_packs().to_vec();
                let saved_meta = if en {
                    format!("{} saved locally", packs.len())
                } else {
                    format!("로컬 {}개 저장됨", packs.len())
                };
                section_box_with_meta(
                    ui,
                    tr(en, "커스텀 티어 팩", "Custom tier packs"),
                    Some((&saved_meta, DIM)),
                    FrameTone::Iron,
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        if packs.is_empty() {
                            ui.label(body_text(
                                tr(
                                    en,
                                    "저장된 커스텀 티어 팩이 없습니다. 아래에서 공유 링크나 텍스트/JSON으로 추가하세요.",
                                    "No custom tier packs saved yet. Import a shared link or paste text/JSON below.",
                                ),
                                12.5,
                                MUTED,
                            ));
                        } else {
                            for pack in &packs {
                                let active = coach.settings.active_tier_pack == pack.id;
                                item_card(
                                    ui,
                                    if active {
                                        FrameTone::Gold
                                    } else {
                                        FrameTone::Iron
                                    },
                                    active,
                                    Margin::symmetric(12, 10),
                                    |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                RichText::new(&pack.name)
                                                    .font(bold_font(13.5))
                                                    .color(if active { GOLD } else { INK }),
                                            );
                                            if active {
                                                ui_pill_badge(
                                                    ui,
                                                    tr(en, "적용 중", "Active"),
                                                    POSITIVE,
                                                    POSITIVE_TINT,
                                                    POSITIVE_STROKE,
                                                );
                                            }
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
                                            ui.label(
                                                RichText::new(meta.join(" · "))
                                                    .font(mono_font(11.0))
                                                    .color(MUTED),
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
                                                    && self.draft.tier_display
                                                        == TierDisplayMode::CodexOnly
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
                                                coach.import_codex_shared_tierlist(
                                                    &pack.codex_share_id,
                                                );
                                            }
                                            let confirming = self.confirm_delete_pack.as_deref()
                                                == Some(&pack.id);
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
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
                                                                        coach
                                                                            .settings
                                                                            .active_tier_pack
                                                                            .clone();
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
                                                            self.confirm_delete_pack =
                                                                Some(pack.id.clone());
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                    },
                                );
                            }
                        }
                    },
                );

                ui.add_space(14.0);
                section_box(
                    ui,
                    tr(en, "티어 팩 가져오기", "Import tier pack"),
                    FrameTone::Iron,
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.label(
                            RichText::new(tr(
                                en,
                                "1. Spire Codex 공유 티어리스트 불러오기",
                                "1. Import Spire Codex Shared Tier List",
                            ))
                            .font(bold_font(12.5))
                            .color(INK),
                        );
                        ui.horizontal(|ui| {
                            let input_w = (ui.available_width() - 100.0).max(140.0);
                            let resp = ui.add(singleline_input(
                                &mut self.tier_share_input,
                                tr(
                                    en,
                                    "공유 URL 또는 share ID 입력",
                                    "https://spire-codex.com/tier/...",
                                ),
                                input_w,
                            ));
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
                            .font(bold_font(12.5))
                            .color(INK),
                        );
                        let avail = ui.available_width().max(260.0);
                        let usable = (avail - 36.0).max(200.0);
                        let name_w = (usable * 0.42).max(90.0);
                        let author_w = (usable * 0.30).max(75.0);
                        let patch_w = (usable - name_w - author_w).max(70.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(singleline_input(
                                &mut self.tier_pack_name,
                                tr(en, "팩 이름", "Pack name"),
                                name_w,
                            ));
                            ui.add(singleline_input(
                                &mut self.tier_pack_author,
                                tr(en, "작성자", "Author"),
                                author_w,
                            ));
                            ui.add(singleline_input(
                                &mut self.tier_pack_version,
                                tr(en, "패치", "Patch"),
                                patch_w,
                            ));
                        });
                        ui.add(
                            TextEdit::multiline(&mut self.tier_pack_text)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(10, 8))
                                .hint_text(
                                    RichText::new(tr(
                                        en,
                                        "S: Battle Trance, Ashen Strike - 메모\n또는 표준 JSON 붙여넣기",
                                        "S: Battle Trance, Ashen Strike - note\nor paste standard JSON",
                                    ))
                                    .color(DIM),
                                ),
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
                            .font(bold_font(12.5))
                            .color(INK),
                        );
                        ui.horizontal_wrapped(|ui| {
                            let input_w = (ui.available_width() - 210.0).max(120.0);
                            ui.add(singleline_input(
                                &mut self.tier_pack_file,
                                tr(en, "파일 경로 (.json / .txt)", "File path (.json / .txt)"),
                                input_w,
                            ));
                            if ui_button(ui, tr(en, "찾아보기", "Browse"), FrameTone::Iron, true)
                                .clicked()
                            {
                                if let Some(picked) = pick_native_file(
                                    tr(en, "티어 팩 파일 선택", "Select tier pack file"),
                                    &["json", "txt"],
                                ) {
                                    self.tier_pack_file = picked;
                                }
                            }
                            if ui_button(
                                ui,
                                tr(en, "파일 가져오기", "Import file"),
                                FrameTone::Gold,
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
}

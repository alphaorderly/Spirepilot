use super::super::{
    style_kit::{
        bevel_box, section_box, singleline_input, ui_button, ui_divider, ui_ledger_row, FrameTone,
    },
    theme::{tr, BG, CAUTION, GOLD, INK, MUTED, POSITIVE},
};
use super::Preferences;
use crate::coach::{Coach, CodexConnection};
use eframe::egui;

impl Preferences {
    pub(super) fn settings_codex(&mut self, ui: &mut egui::Ui, coach: &mut Coach, en: bool) {
        let saved_key = coach.codex_has_key();
        let has_codex = matches!(saved_key, Ok(true));
        let masked_preview = if has_codex {
            coach.masked_codex_key()
        } else {
            None
        };
        let storage_display = coach.key_storage_display("spire-codex.txt");
        section_box(
            ui,
            tr(en, "Spire Codex API 키", "Spire Codex API Key"),
            FrameTone::Iron,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui_ledger_row(
                    ui,
                    tr(en, "상태", "Status"),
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
                if let Some(preview) = &masked_preview {
                    ui_ledger_row(ui, tr(en, "등록된 키", "Saved key"), preview, INK);
                }
                ui_ledger_row(
                    ui,
                    tr(en, "요청 한도", "Rate limit"),
                    tr(
                        en,
                        "키 없이 분당 15회 · 유효한 등록 키로 분당 60회 이상",
                        "15/min without a key, 60+/min with a valid key (per endpoint)",
                    ),
                    MUTED,
                );
                ui_ledger_row(ui, tr(en, "저장 위치", "Storage"), &storage_display, MUTED);
                ui.hyperlink_to(
                    egui::RichText::new(tr(
                        en,
                        "Spire Codex에서 키 발급·사용 내역 확인",
                        "Manage keys and view usage on Spire Codex",
                    ))
                    .color(GOLD),
                    "https://spire-codex.com/profile",
                );

                ui.add_space(2.0);
                ui_divider(ui, FrameTone::Iron);
                ui.add_space(2.0);
                let input = ui.add(
                    singleline_input(
                        &mut self.codex_key,
                        tr(
                            en,
                            "sk-codex-로 시작하는 키 입력",
                            "Enter a key starting with sk-codex-",
                        ),
                        f32::INFINITY,
                    )
                    .password(true),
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
                        bevel_box(
                            ui,
                            FrameTone::Iron,
                            BG,
                            false,
                            egui::Margin::symmetric(12, 8),
                            None,
                            |ui| {
                                ui.colored_label(POSITIVE, message);
                            },
                        );
                    }
                    CodexConnection::Finished(Err(message)) => {
                        bevel_box(
                            ui,
                            FrameTone::Crimson,
                            BG,
                            false,
                            egui::Margin::symmetric(12, 8),
                            None,
                            |ui| {
                                ui.colored_label(CAUTION, message);
                            },
                        );
                    }
                }
                if has_codex {
                    ui.add_space(4.0);
                    ui_divider(ui, FrameTone::Iron);
                    ui.horizontal(|ui| {
                        if ui_button(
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
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(tr(
                                    en,
                                    "삭제 시 공개 API로 전환",
                                    "Reverts to public API",
                                ))
                                .size(11.5)
                                .color(MUTED),
                            );
                        });
                    });
                }
            },
        );
    }
}

//! Loading, migrating and committing application settings and tier packs.

use super::decision::tr;
use super::workers::Event;
use super::{
    remote, settings, tier_pack, Coach, ImportReport, Settings, TierDisplayMode, TierImportState,
    TierPackSummary, PREFS,
};
use crate::rl::RlEngineKind;
use serde_json::Value;
use std::path::Path;
use std::thread;

impl Coach {
    pub(super) fn load(&mut self) -> Result<(), String> {
        let prefs = settings::json_file(&self.dir.join(PREFS))?;
        if let Some(v) = prefs {
            self.settings = Settings::from_saved_value(v)?;
        } else if ["spiresmith-guide.json", "config.json"]
            .iter()
            .any(|file| self.dir.join(file).is_file())
        {
            let existing = self.dir.clone();
            self.import_legacy(&existing)?;
        } else if self.dir == crate::platform::game::default_data_dir() {
            for legacy in crate::platform::game::legacy_data_dirs() {
                if [PREFS, "spiresmith-guide.json", "config.json"]
                    .iter()
                    .any(|file| legacy.join(file).is_file())
                {
                    self.import_legacy(&legacy)?;
                    break;
                }
            }
        }
        Ok(())
    }

    pub fn import_legacy(&mut self, path: &Path) -> Result<(), String> {
        self.ensure_writable()?;
        let proposed = if path != self.dir {
            if let Some(v) = settings::json_file(&path.join(PREFS))? {
                Some(Settings::from_saved_value(v)?)
            } else {
                None
            }
        } else {
            None
        };
        let proposed = match proposed {
            Some(s) => s,
            None => {
                let saved = settings::json_file(&path.join("spiresmith-guide.json"))?;
                let config = settings::json_file(&path.join("config.json"))?;
                if saved.is_none() {
                    let has_settings =
                        config
                            .as_ref()
                            .and_then(Value::as_object)
                            .is_some_and(|cfg| {
                                path == self.dir
                                    || cfg
                                        .keys()
                                        .any(|key| key == "sts2" || key.starts_with("sts2."))
                            });
                    if !has_settings {
                        return Err(
                            "Previous Spirepilot / Spiresmith settings were not found".into()
                        );
                    }
                }
                Settings::from_legacy(
                    &saved.unwrap_or(Value::Null),
                    &config.unwrap_or(Value::Null),
                )?
            }
        };
        if path != self.dir {
            for p in &proposed.profiles {
                if settings::optional_key(&self.dir, p)?.is_none() {
                    if let Some(secret) = settings::optional_key(path, p)? {
                        settings::write_key(&self.dir, p, &secret)?;
                    }
                }
            }
            if settings::optional_codex_key(&self.dir)?.is_none() {
                if let Some(secret) = settings::optional_codex_key(path)? {
                    settings::write_codex_key(&self.dir, &secret)?;
                }
            }
        }
        self.save_preferences(&proposed)?;
        self.settings = proposed;
        self.refresh();
        Ok(())
    }

    pub fn apply_settings(
        &mut self,
        proposed: Settings,
        edited_id: &str,
        key: Option<&str>,
    ) -> Result<(), String> {
        self.ensure_writable()?;
        proposed.validate()?;
        let active = proposed.profile(&proposed.ai_profile)?;
        let change = if let Some(key) = key {
            let p = proposed.profile(edited_id)?;
            Some((p, key.trim(), settings::optional_key(&self.dir, p)?))
        } else {
            None
        };
        let has_active_key = match &change {
            Some((p, k, _)) if p.key_name() == active.key_name() => !k.is_empty(),
            _ if proposed.ai_enabled => self.profile_has_key(active),
            _ => true,
        };
        if proposed.ai_enabled && !has_active_key {
            return Err("An API key is required to enable manual AI explanations".into());
        }
        if let Some((p, secret, _)) = &change {
            settings::write_key(&self.dir, p, secret)?;
        }
        if let Err(err) = self.save_preferences(&proposed) {
            if let Some((p, _, old)) = change {
                if let Err(rollback) =
                    settings::write_key(&self.dir, p, old.as_deref().unwrap_or(""))
                {
                    self.clear_key_caches();
                    return Err(format!("{err} (API key rollback failed: {rollback})"));
                }
            }
            return Err(err);
        }
        self.clear_key_caches();
        let old_profile = self
            .settings
            .profile(&self.settings.ai_profile)
            .ok()
            .cloned();
        let new_profile = proposed.profile(&proposed.ai_profile).ok().cloned();
        let key_changed = change.is_some();
        let tier_changed = self.settings.codex_bracket != proposed.codex_bracket
            || self.settings.active_tier_pack != proposed.active_tier_pack
            || self.settings.tier_display != proposed.tier_display;
        let rl_changed = self.settings.rl_enabled != proposed.rl_enabled
            || self.settings.rl_engine != proposed.rl_engine
            || self.settings.combat_rl_enabled != proposed.combat_rl_enabled
            || self.settings.rl_search_mode != proposed.rl_search_mode
            || self.settings.spirenet_device != proposed.spirenet_device
            || self.settings.share_spireadvisor_models != proposed.share_spireadvisor_models
            || self.settings.show_guide != proposed.show_guide
            || self.settings.language != proposed.language;
        let sidecar_changed = self.settings.rl_engine != proposed.rl_engine
            || self.settings.spirenet_device != proposed.spirenet_device
            || self.settings.share_spireadvisor_models != proposed.share_spireadvisor_models;
        let ai_changed = self.settings.ai_enabled != proposed.ai_enabled
            || self.settings.coop_auto_ai != proposed.coop_auto_ai
            || self.settings.ai_profile != proposed.ai_profile
            || old_profile != new_profile
            || key_changed;
        let should_sync_weights = proposed.rl_enabled
            && proposed.rl_engine == RlEngineKind::SpireMentor
            && proposed.rl_auto_update_weights
            && !self.settings.rl_auto_update_weights;
        let lang_changed = self.settings.language != proposed.language;
        self.settings = proposed;
        if sidecar_changed {
            self.spirenet_in_flight = None;
            self.spirenet_cache = None;
            self.sync_spirenet_sidecar();
        }
        if lang_changed {
            self.spirenet_cache = None;
        }
        if tier_changed {
            self.reload_tier_packs();
        }
        if key_changed || ai_changed || tier_changed {
            self.explain_cache.clear();
            self.fallback_cache.clear();
            self.shop_tracking = None;
            self.multi_select_tracking = None;
        }
        if rl_changed || tier_changed || ai_changed {
            self.refresh();
        }
        if should_sync_weights {
            self.check_weight_updates();
        }
        Ok(())
    }

    fn ensure_writable(&self) -> Result<(), String> {
        if self.protected_storage {
            return Err("Existing settings could not be read".into());
        }
        Ok(())
    }

    fn save_preferences(&self, proposed: &Settings) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(proposed).map_err(|e| e.to_string())?;
        settings::atomic_write(&self.dir.join(PREFS), &bytes)
    }

    /// HUD toggles must not depend on the validity of unrelated API credentials.
    fn update_toggle(&mut self, edit: impl FnOnce(&mut Settings)) -> Result<(), String> {
        self.ensure_writable()?;
        let mut next = self.settings.clone();
        edit(&mut next);
        if self.settings == next {
            return Ok(());
        }
        self.save_preferences(&next)?;
        let refresh = next.rl_enabled != self.settings.rl_enabled
            || next.combat_rl_enabled != self.settings.combat_rl_enabled
            || next.coop_auto_ai != self.settings.coop_auto_ai;
        self.settings = next;
        if refresh {
            self.refresh();
        }
        Ok(())
    }

    pub fn set_rl_enabled(&mut self, enabled: bool) -> Result<(), String> {
        self.update_toggle(|s| s.rl_enabled = enabled)
    }

    pub fn set_app_auto_update(&mut self, enabled: bool) -> Result<(), String> {
        self.update_toggle(|s| s.app_auto_update = enabled)
    }

    pub fn set_combat_rl_enabled(&mut self, enabled: bool) -> Result<(), String> {
        self.update_toggle(|s| {
            s.combat_rl_enabled = enabled;
            s.rl_enabled |= enabled;
        })
    }

    pub fn set_coop_auto_ai(&mut self, enabled: bool) -> Result<(), String> {
        self.update_toggle(|s| s.coop_auto_ai = enabled)
    }

    pub fn reload_tier_packs(&mut self) {
        self.tier_packs = tier_pack::list_packs(&self.dir);
        self.active_pack_cache = if self.settings.active_tier_pack.is_empty() {
            None
        } else {
            tier_pack::load_pack(&self.dir, &self.settings.active_tier_pack)
                .ok()
                .flatten()
        };
    }

    pub fn tier_packs(&self) -> &[TierPackSummary] {
        &self.tier_packs
    }

    pub fn clear_tier_import(&mut self) {
        self.tier_import_version += 1;
        self.tier_import = TierImportState::Idle;
    }

    pub(super) fn persist_and_activate_pack(
        &mut self,
        pack: tier_pack::TierPack,
    ) -> Result<TierPackSummary, String> {
        tier_pack::save_pack(&self.dir, &pack)?;
        let summary = pack.summary();
        let mut proposed = self.settings.clone();
        proposed.active_tier_pack = pack.id.clone();
        if proposed.tier_display == TierDisplayMode::CodexOnly {
            proposed.tier_display = TierDisplayMode::Both;
        }
        let active = proposed.ai_profile.clone();
        self.reload_tier_packs();
        self.apply_settings(proposed, &active, None)?;
        Ok(summary)
    }

    pub fn import_tier_pack_text(
        &mut self,
        raw: &str,
        name_hint: &str,
        author_hint: &str,
        version_hint: &str,
    ) -> Result<(TierPackSummary, ImportReport), String> {
        let (pack, report) =
            tier_pack::parse_pack_input(raw, name_hint, author_hint, version_hint)?;
        let summary = self.persist_and_activate_pack(pack)?;
        Ok((summary, report))
    }

    pub fn import_tier_pack_file(
        &mut self,
        path: &Path,
    ) -> Result<(TierPackSummary, ImportReport), String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if meta.len() > 512 * 1024 {
            return Err("Tier pack file is too large (max 512 KB)".into());
        }
        let raw = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Custom Tier Pack");
        self.import_tier_pack_text(&raw, stem, "", "")
    }

    pub fn import_codex_shared_tierlist(&mut self, input: &str) {
        self.clear_tier_import();
        let en = self.settings.language == "en";
        let Some(share_id) = tier_pack::extract_codex_share_id(input) else {
            self.tier_import = TierImportState::Finished(Err(tr(
                en,
                "Spire Codex 공유 링크 또는 공유 ID를 입력하세요.",
                "Enter a Spire Codex shared tier list URL or share ID.",
            )
            .into()));
            return;
        };
        if self.offline {
            self.tier_import = TierImportState::Finished(Err(tr(
                en,
                "오프라인 모드에서는 공유 티어리스트를 불러올 수 없습니다.",
                "Cannot fetch shared tier lists in offline mode.",
            )
            .into()));
            return;
        }
        let key = self.codex_request_key("").ok().flatten();
        let tx = self.tx.clone();
        let version = self.tier_import_version;
        self.tier_import = TierImportState::Fetching;
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                remote::client()
                    .and_then(|h| remote::fetch_shared_tierlist(&h, key.as_deref(), &share_id, en))
                    .and_then(|payload| tier_pack::parse_codex_shared_tierlist(&share_id, &payload))
            }))
            .unwrap_or_else(|_| Err("Tier list import worker panicked".into()));
            let _ = tx.send(Event::TierImport(version, r));
        });
    }

    pub fn delete_tier_pack(&mut self, id: &str) -> Result<(), String> {
        tier_pack::delete_pack(&self.dir, id)?;
        let was_active = self.settings.active_tier_pack == id;
        self.reload_tier_packs();
        if was_active {
            let mut proposed = self.settings.clone();
            proposed.active_tier_pack.clear();
            let active = proposed.ai_profile.clone();
            self.apply_settings(proposed, &active, None)?;
        }
        Ok(())
    }
}

//! Provider keys and asynchronous profile checks.

use super::decision::tr;
use super::workers::Event;
use super::{remote, settings, Coach, CodexConnection, Profile, ProfileConnection};
use std::thread;

fn mask_secret_key(raw: &str) -> String {
    let trimmed = raw.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if let Some(rest) = trimmed.strip_prefix("sk-codex-") {
        let rest_chars: Vec<char> = rest.chars().collect();
        if rest_chars.len() >= 6 {
            let tail: String = rest_chars[rest_chars.len() - 4..].iter().collect();
            return format!("sk-codex-••••{tail}");
        }
    }
    if chars.len() >= 10 {
        let head: String = chars[..4].iter().collect();
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("{head}••••{tail}")
    } else {
        "••••".to_owned()
    }
}

impl Coach {
    pub(super) fn clear_key_caches(&self) {
        self.key_presence_cache.borrow_mut().clear();
        self.key_preview_cache.borrow_mut().clear();
    }

    pub fn key_storage_display(&self, filename: &str) -> String {
        let full = self.dir.join("spire-visor-keys").join(filename);
        let raw = full.display().to_string();
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                if let Some(rest) = raw.strip_prefix(&home) {
                    return format!("~{rest}");
                }
            }
        }
        raw
    }

    pub fn masked_provider_key(&self, provider: &str) -> Option<String> {
        let cache_key = format!("provider:{provider}");
        if let Some(cached) = self.key_preview_cache.borrow().get(&cache_key) {
            return cached.clone();
        }
        let preview = settings::optional_provider_key(&self.dir, provider)
            .ok()
            .flatten()
            .map(|k| mask_secret_key(&k));
        self.key_preview_cache
            .borrow_mut()
            .insert(cache_key, preview.clone());
        preview
    }

    pub fn masked_codex_key(&self) -> Option<String> {
        if let Some(cached) = self.key_preview_cache.borrow().get("codex") {
            return cached.clone();
        }
        let preview = settings::optional_codex_key(&self.dir)
            .ok()
            .flatten()
            .map(|k| mask_secret_key(&k));
        self.key_preview_cache
            .borrow_mut()
            .insert("codex".into(), preview.clone());
        preview
    }

    pub fn provider_has_key(&self, provider: &str) -> bool {
        let cache_key = format!("provider:{provider}");
        if let Some(&cached) = self.key_presence_cache.borrow().get(&cache_key) {
            return cached;
        }
        let present =
            settings::optional_provider_key(&self.dir, provider).is_ok_and(|k| k.is_some());
        self.key_presence_cache
            .borrow_mut()
            .insert(cache_key, present);
        present
    }

    pub fn set_provider_key(&mut self, provider: &str, key: &str) -> Result<(), String> {
        settings::write_provider_key(&self.dir, provider, key)?;
        self.clear_key_caches();
        self.explain_cache.clear();
        self.fallback_cache.clear();
        Ok(())
    }

    pub fn profile_has_key(&self, p: &Profile) -> bool {
        let cache_key = format!("profile:{}:{}", p.key_name(), p.provider);
        if let Some(&cached) = self.key_presence_cache.borrow().get(&cache_key) {
            return cached;
        }
        let present = settings::optional_key(&self.dir, p).is_ok_and(|k| k.is_some());
        self.key_presence_cache
            .borrow_mut()
            .insert(cache_key, present);
        present
    }

    pub fn remove_profile_key(&mut self, p: &Profile) -> Result<(), String> {
        settings::write_key(&self.dir, p, "")?;
        self.clear_key_caches();
        self.explain_cache.clear();
        self.fallback_cache.clear();
        Ok(())
    }

    pub fn has_ai_explainer(&self) -> bool {
        self.settings.ai_enabled
            && !self.offline
            && self
                .settings
                .active_ai_profile()
                .is_ok_and(|p| self.profile_has_key(p))
    }

    pub fn codex_has_key(&self) -> Result<bool, String> {
        if let Some(&cached) = self.key_presence_cache.borrow().get("codex") {
            return Ok(cached);
        }
        let present = settings::optional_codex_key(&self.dir)?.is_some();
        self.key_presence_cache
            .borrow_mut()
            .insert("codex".into(), present);
        Ok(present)
    }

    fn validate_codex_key(&self, key: &str) -> Result<(), String> {
        if key.strip_prefix("sk-codex-").is_some_and(|token| {
            !token.is_empty()
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        }) && settings::valid_key_format(key)
        {
            Ok(())
        } else {
            Err(tr(
                self.settings.language == "en",
                "Spire Codex 프로필에서 발급받은 sk-codex- 키 전체를 입력하세요.",
                "Enter the full sk-codex- key issued on your Spire Codex profile.",
            )
            .into())
        }
    }

    pub fn save_codex_key_and_test(&mut self, key: &str) -> Result<(), String> {
        let key = key.trim();
        self.validate_codex_key(key)?;
        settings::write_codex_key(&self.dir, key)?;
        self.clear_key_caches();
        self.refresh();
        self.test_codex_connection("");
        Ok(())
    }

    pub fn remove_codex_key(&mut self) -> Result<(), String> {
        settings::write_codex_key(&self.dir, "")?;
        self.clear_key_caches();
        self.clear_codex_test();
        self.refresh();
        Ok(())
    }

    pub fn clear_codex_test(&mut self) {
        self.codex_test_version += 1;
        self.codex_connection = CodexConnection::Idle;
    }

    pub(super) fn codex_request_key(&self, entered: &str) -> Result<Option<String>, String> {
        let key = match entered.trim() {
            "" => settings::optional_codex_key(&self.dir)?,
            draft => Some(draft.to_owned()),
        };
        if let Some(value) = &key {
            self.validate_codex_key(value)?;
        }
        Ok(key)
    }

    pub fn test_codex_connection(&mut self, entered: &str) {
        self.clear_codex_test();
        let en = self.settings.language == "en";
        if self.offline {
            self.codex_connection = CodexConnection::Finished(Err(tr(
                en,
                "오프라인 모드에서는 연결을 확인할 수 없습니다.",
                "Connection testing is unavailable in offline mode.",
            )
            .into()));
            return;
        }
        let key = match self.codex_request_key(entered) {
            Ok(key) => key,
            Err(err) => {
                self.codex_connection = CodexConnection::Finished(Err(err));
                return;
            }
        };
        let tx = self.tx.clone();
        let version = self.codex_test_version;
        self.codex_connection = CodexConnection::Checking;
        self.extra_jobs += 1;
        thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                remote::client().and_then(|h| remote::test_codex(&h, key.as_deref(), en))
            }))
            .unwrap_or_else(|_| Err("Connection test worker panicked".into()));
            let _ = tx.send(Event::CodexTest(version, r));
        });
    }

    pub(super) fn credentials(&self, id: &str) -> Result<(Profile, String), String> {
        if self.offline {
            return Err("Network is disabled in replay".into());
        }
        let p = self.settings.profile(id)?.clone();
        let key = settings::read_key(&self.dir, &p)?;
        if key.is_empty() {
            return Err("API key unavailable".into());
        }
        Ok((p, key))
    }

    pub fn clear_profile_test(&mut self) {
        self.test_version += 1;
        self.models_version += 1;
        self.profile_connection = ProfileConnection::Idle;
    }

    fn draft_credentials(&self, p: &Profile, entered: &str) -> Result<(Profile, String), String> {
        if self.offline {
            return Err("Network is disabled in replay".into());
        }
        p.validate()?;
        let key = if entered.trim().is_empty() {
            settings::read_key(&self.dir, p)?
        } else {
            entered.trim().to_owned()
        };
        if !settings::valid_key_format(&key) {
            return Err("Invalid API key".into());
        }
        Ok((p.clone(), key))
    }

    pub fn test_draft(&mut self, draft: &Profile, entered: &str) -> Result<(), String> {
        self.status.clear();
        let (p, key) = match self.draft_credentials(draft, entered) {
            Ok(creds) => creds,
            Err(err) => {
                self.profile_connection = ProfileConnection::Finished(Err(err.clone()));
                return Err(err);
            }
        };
        let tx = self.tx.clone();
        self.test_version += 1;
        let version = self.test_version;
        self.extra_jobs += 1;
        self.profile_connection = ProfileConnection::Testing;
        thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                remote::client().and_then(|h| remote::test(&h, &p, &key))
            }))
            .unwrap_or_else(|_| Err("Profile test worker panicked".into()));
            let _ = tx.send(Event::Test(version, r));
        });
        Ok(())
    }

    pub fn list_draft(&mut self, draft: &Profile, entered: &str) -> Result<(), String> {
        self.status.clear();
        let (p, key) = match self.draft_credentials(draft, entered) {
            Ok(creds) => creds,
            Err(err) => {
                self.profile_connection = ProfileConnection::Finished(Err(err.clone()));
                return Err(err);
            }
        };
        let tx = self.tx.clone();
        self.models_version += 1;
        let version = self.models_version;
        self.extra_jobs += 1;
        self.models.clear();
        self.profile_connection = ProfileConnection::FetchingModels;
        thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                remote::client().and_then(|h| remote::models(&h, &p, &key))
            }))
            .unwrap_or_else(|_| Err("Model list worker panicked".into()));
            let _ = tx.send(Event::Models(version, r));
        });
        Ok(())
    }
}

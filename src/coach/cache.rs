//! Bounded per-decision caches for explanations and fallback advice.

use super::trackers::{AdviceCacheKey, ADVICE_CACHE_LIMIT};
use super::{decision, Advice, AiExplanation, Coach};
use serde_json::Value;

impl Coach {
    fn cache_key(&self, current: &Value) -> Option<AdviceCacheKey> {
        if decision::in_combat(current) {
            return None;
        }
        let profile = self.settings.active_ai_profile().ok()?;
        Some(AdviceCacheKey {
            input: decision::remote_input(current).to_string(),
            profile_id: profile.id.clone(),
            provider: profile.provider.clone(),
            model: profile.model.clone(),
            effort: profile.effort.clone(),
            thinking: profile.thinking.clone(),
            max_tokens: profile.max_tokens,
            codex_bracket: self.settings.codex_bracket,
            tier_display: self.settings.tier_display,
            active_tier_pack: self.settings.active_tier_pack.clone(),
            en: self.settings.language == "en",
        })
    }

    pub(super) fn cached_explanation(
        &mut self,
        current: &Value,
        fp: &str,
    ) -> Option<AiExplanation> {
        let key = self.cache_key(current)?;
        let pos = self
            .explain_cache
            .iter()
            .position(|(k, f, _)| k == &key && f == fp)?;
        let entry = self.explain_cache.remove(pos)?;
        let exp = entry.2.clone();
        self.explain_cache.push_back(entry);
        Some(exp)
    }

    pub(super) fn store_explanation_cache(&mut self, current: &Value, exp: &AiExplanation) {
        let Some(key) = self.cache_key(current) else {
            return;
        };
        if let Some(pos) = self
            .explain_cache
            .iter()
            .position(|(k, f, _)| k == &key && f == &exp.rl_fingerprint)
        {
            self.explain_cache.remove(pos);
        }
        if self.explain_cache.len() >= ADVICE_CACHE_LIMIT {
            self.explain_cache.pop_front();
        }
        self.explain_cache
            .push_back((key, exp.rl_fingerprint.clone(), exp.clone()));
    }

    pub(super) fn cached_fallback(&mut self, current: &Value) -> Option<Advice> {
        let key = self.cache_key(current)?;
        let pos = self.fallback_cache.iter().position(|(k, _)| k == &key)?;
        let entry = self.fallback_cache.remove(pos)?;
        let advice = entry.1.clone();
        self.fallback_cache.push_back(entry);
        Some(advice)
    }

    pub(super) fn store_fallback_cache(&mut self, current: &Value, advice: &Advice) {
        let Some(key) = self.cache_key(current) else {
            return;
        };
        if let Some(pos) = self.fallback_cache.iter().position(|(k, _)| k == &key) {
            self.fallback_cache.remove(pos);
        }
        if self.fallback_cache.len() >= ADVICE_CACHE_LIMIT {
            self.fallback_cache.pop_front();
        }
        self.fallback_cache.push_back((key, advice.clone()));
    }
}

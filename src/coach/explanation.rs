//! Automatic and manual AI requests and advice presentation.

use super::decision::{items, s, tr};
use super::trackers::{MultiSelectTracking, ShopTracking};
use super::workers::ExplainJob;
use super::{combat, decision, Advice, AiExplanation, Coach, LiveState, OptionInsight, Profile};
use crate::rl::RlRecommendation;
use serde_json::Value;
use std::sync::atomic::Ordering;

impl Coach {
    pub(super) fn should_auto_ai_frame(frame: &Value) -> bool {
        if decision::in_combat(frame) {
            return false;
        }
        // Never auto-fire while mid-pick or on a confirm-only selection screen.
        if decision::number(frame, "selectedCount").unwrap_or(0) > 0 {
            return false;
        }
        // Avoid spending an LLM call on trivial 1-option screens (Confirm / Continue / single node).
        decision::legal_option_count(frame) >= 2
    }

    /// Synthesize zero-latency local `Leave shop` advice when no shop items remain affordable.
    pub(super) fn local_shop_leave_advice(frame: &Value, en: bool) -> Option<Advice> {
        if s(frame, "screen") != "shop" {
            return None;
        }
        let legal: Vec<&Value> = items(frame, "options")
            .iter()
            .filter(|v| !decision::key(v).is_empty() && decision::legal(v, &frame["run"], "shop"))
            .collect();
        if legal.len() != 1 {
            return None;
        }
        let only = legal[0];
        if !matches!(s(only, "kind"), "leave" | "pass")
            && !s(only, "id").eq_ignore_ascii_case("LEAVE")
        {
            return None;
        }
        let leave_key = decision::key(only).to_owned();
        let detail = tr(
            en,
            "구매 가능한 상품이 없습니다. 상점을 나가세요.",
            "No affordable items remain. Leave the shop.",
        )
        .to_owned();
        Some(Advice {
            title: decision::screen_name("shop", en).to_owned(),
            detail: detail.clone(),
            source: tr(en, "로컬 규칙", "Local").to_owned(),
            choice: Some(leave_key.clone()),
            insights: vec![OptionInsight {
                key: leave_key,
                id: decision::model(only).to_owned(),
                name: tr(en, "상점 나가기", "Leave shop").to_owned(),
                summary: detail,
                ..Default::default()
            }],
            ..Default::default()
        })
    }

    pub(super) fn dispatch_auto_ai(&mut self) {
        let Some(frame) = self.current.clone() else {
            self.live_state = LiveState::Idle;
            return;
        };
        let in_combat = decision::in_combat(&frame);
        let multiplayer = decision::is_multiplayer(&frame);
        if !self.settings.coop_auto_ai_active(multiplayer, in_combat)
            || !Self::should_auto_ai_frame(&frame)
        {
            self.live_state = LiveState::Idle;
            return;
        }
        let Ok((profile, secret)) = self.credentials(&self.settings.ai_profile) else {
            self.live_state = LiveState::Idle;
            return;
        };
        if let Some(cached) = self.cached_fallback(&frame) {
            self.apply_fallback_advice(cached);
            self.live_state = LiveState::Idle;
            return;
        }
        let en = self.settings.language == "en";
        let rl = self.advice.as_ref().and_then(|a| a.rl.clone());
        self.submit_explanation(frame, rl, profile, secret, en);
    }

    /// Manually request an AI natural-language explanation of the RL model's choice (or direct
    /// LLM fallback when RL does not cover the current position).
    pub fn request_explain(&mut self) {
        self.auto_ai_deadline = None;
        let Some(frame) = self.current.clone() else {
            return;
        };
        if decision::is_multiplayer(&frame) && decision::in_combat(&frame) {
            return;
        }
        if !decision::is_decision_screen(&frame) {
            return;
        }
        let en = self.settings.language == "en";
        if !self.settings.ai_enabled {
            self.live_state = LiveState::Failed(
                tr(
                    en,
                    "설정 > AI 탭에서 AI 설명을 활성화하세요.",
                    "Enable AI explanations in Settings > AI.",
                )
                .into(),
            );
            return;
        }
        let Ok((profile, secret)) = self.credentials(&self.settings.ai_profile) else {
            self.live_state = LiveState::Failed(
                tr(
                    en,
                    "AI 프로필에 사용할 API 키가 없습니다. 설정 > AI에서 등록하세요.",
                    "No API key configured for the AI profile. Add one in Settings > AI.",
                )
                .into(),
            );
            return;
        };

        let rl = self.advice.as_ref().and_then(|a| a.rl.clone());
        if let Some(ref rec) = rl {
            if rec.coverage.is_supported() {
                if let Some(cached) = self.cached_explanation(&frame, &rec.fingerprint) {
                    self.apply_explanation(cached);
                    self.live_state = LiveState::Idle;
                    return;
                }
            }
        }
        if !self.rl_supported() && !self.has_fallback_advice() {
            if let Some(cached) = self.cached_fallback(&frame) {
                self.apply_fallback_advice(cached);
                self.live_state = LiveState::Idle;
                return;
            }
        }

        self.submit_explanation(frame, rl, profile, secret, en);
    }

    pub fn cancel_explain(&mut self) {
        if self.live_state != LiveState::Waiting
            && !self.explain_pending
            && self.auto_ai_deadline.is_none()
        {
            return;
        }
        self.explain_rev.fetch_add(1, Ordering::Release);
        self.explain_pending = false;
        self.auto_ai_deadline = None;
        self.live_state = LiveState::Idle;
    }

    pub(super) fn apply_explanation(&mut self, exp: AiExplanation) {
        let Some(advice) = self.advice.as_mut() else {
            return;
        };
        // Never overwrite RL's choice, target, or step order — attach natural-language prose only!
        if !exp.summary.is_empty() {
            advice.detail = exp.summary.clone();
        }
        if let Some(plan) = advice.combat_plan.as_mut() {
            for (step, note) in plan.steps.iter_mut().zip(exp.step_notes.iter()) {
                if !note.is_empty() {
                    step.why = note.clone();
                }
            }
            let mut contingencies = Vec::new();
            if !exp.alternative_note.is_empty() {
                contingencies.push(exp.alternative_note.clone());
            }
            if !exp.caveat.is_empty() {
                contingencies.push(exp.caveat.clone());
            }
            plan.briefing = Some(combat::CombatBriefing {
                headline: if exp.headline.is_empty() {
                    advice.title.clone()
                } else {
                    exp.headline.clone()
                },
                plan_style: "balanced".into(),
                focus: String::new(),
                summary: exp.summary.clone(),
                priority_target: String::new(),
                priority_target_name: String::new(),
                target_reason: String::new(),
                card_guides: Vec::new(),
                contingencies,
                opening_steps: plan.steps.clone(),
                opening_next: 0,
                opening_stale: false,
                needs_reassessment: false,
                drawn_since: 0,
                stale_hint: None,
            });
        }
        for (opt_key, reason) in &exp.option_notes {
            if let Some(ins) = advice.insights.iter_mut().find(|i| &i.key == opt_key) {
                ins.summary = reason.clone();
            }
        }
        advice.explanation = Some(exp);
    }

    pub(super) fn apply_fallback_advice(&mut self, mut fallback: Advice) {
        let existing = self.advice.take();
        fallback.rl = existing.as_ref().and_then(|a| a.rl.clone());
        self.advice = Some(fallback);
        if let Some(prev) = existing {
            self.merge_stats_preview(prev);
        }
        if let (Some(frame), Some(advice)) = (&self.current, &self.advice) {
            if let Some(tracking) = ShopTracking::start(frame, advice) {
                self.shop_tracking = Some(tracking);
            }
            if let Some(tracking) = MultiSelectTracking::start(frame, advice) {
                self.multi_select_tracking = Some(tracking);
            }
        }
    }

    fn submit_explanation(
        &mut self,
        frame: Value,
        rl: Option<RlRecommendation>,
        profile: Profile,
        secret: String,
        en: bool,
    ) {
        let ex_rev = self.explain_rev.fetch_add(1, Ordering::AcqRel) + 1;
        self.explain_pending = self.explain_queue.submit(ExplainJob {
            rev: ex_rev,
            input: frame,
            rl,
            profile,
            secret,
            codex_key: self.codex_request_key("").ok().flatten(),
            codex_bracket: self.settings.codex_bracket,
            tier_display: self.settings.tier_display,
            custom_pack: self.active_pack_cache.clone(),
            en,
        });
        if self.explain_pending {
            self.live_state = LiveState::Waiting;
        } else {
            self.live_state = LiveState::Failed("AI worker unavailable".into());
        }
    }
}

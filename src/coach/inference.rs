//! Merge model recommendations with statistics for the current screen.

use super::decision::{items, s, tr};
use super::{combat, decision, map, Advice, Coach, OptionInsight, Route};
use crate::rl::{RlEngineKind, RlRecommendation};
use serde_json::Value;

impl Coach {
    pub(super) fn merge_stats_preview(&mut self, stats_preview: Advice) {
        let Some(existing) = self.advice.as_mut() else {
            self.advice = Some(stats_preview);
            return;
        };
        if existing.meta.is_none() && stats_preview.meta.is_some() {
            existing.meta = stats_preview.meta;
        }
        if existing.routes.is_empty() && !stats_preview.routes.is_empty() {
            existing.routes = stats_preview.routes;
        }
        // Merge Codex auxiliary fields into matching RL insights without overriding RL's pick/prob.
        for s_ins in stats_preview.insights {
            if let Some(target) = existing.insights.iter_mut().find(|i| i.key == s_ins.key) {
                if target.card_tiers.is_empty() {
                    target.card_tiers = s_ins.card_tiers;
                }
                if target.win_rate.is_none() {
                    target.win_rate = s_ins.win_rate;
                }
                if target.pick_or_buy_rate.is_none() {
                    target.pick_or_buy_rate = s_ins.pick_or_buy_rate;
                }
                if target.lift.is_none() {
                    target.lift = s_ins.lift;
                }
                if target.sample.is_none() {
                    target.sample = s_ins.sample;
                }
                if target.taken.is_none() {
                    target.taken = s_ins.taken;
                }
                if target.lift_sample.is_none() {
                    target.lift_sample = s_ins.lift_sample;
                }
                if target.fatal_rate.is_none() {
                    target.fatal_rate = s_ins.fatal_rate;
                }
                if target.avg_damage.is_none() {
                    target.avg_damage = s_ins.avg_damage;
                }
                if target.hint.is_none() {
                    target.hint = s_ins.hint;
                }
                if target.scope.is_empty() {
                    target.scope = s_ins.scope;
                }
                if target.drivers.is_empty() {
                    target.drivers = s_ins.drivers;
                }
                target.free_relic_offer |= s_ins.free_relic_offer;
            } else if s_ins.rl_prob.is_none() {
                // Never reattach a recommendation for a slot removed by a UI remap.
                existing.insights.push(s_ins);
            }
        }
    }

    pub(super) fn apply_rl(&mut self, mut rl: RlRecommendation) {
        let Some(frame) = self.current.as_ref() else {
            return;
        };
        let en = self.settings.language == "en";
        let screen = s(frame, "screen");
        let existing_stats = self.advice.take();

        // SpireNet's `hp_pred` head predicts normalized post-combat HP fraction (0..1);
        // scale by maxHp so UI and top bar show actual expected HP instead of `0` or `1`.
        if rl.engine_kind == RlEngineKind::SpireNet {
            if let Some(hp) = rl.expected_hp {
                if hp <= 1.5 {
                    if let Some(max_hp) = frame["run"]["maxHp"].as_f64().filter(|&m| m > 1.0) {
                        rl.expected_hp = Some((hp * max_hp).clamp(0.0, max_hp));
                    }
                }
            }
        }

        // Track per-run win-rate delta across distinct decisions (never drifts on duplicate refreshes).
        if let Some(wr) = rl.win_rate {
            let run_key = format!("{}:{}", s(frame, "session"), s(&frame["run"], "seed"));
            // Rebinding an action changes its explanation fingerprint, not the model decision.
            let decision_id = if rl.engine_kind == RlEngineKind::SpireNet {
                self.spirenet_cache.as_ref().map(|c| {
                    let (game, hash, flags, state) = &c.key;
                    format!("spirenet:{game}:{hash}:{flags}:{state}")
                })
            } else {
                None
            }
            .unwrap_or_else(|| rl.fingerprint.clone());
            match &self.last_win_rate {
                Some((prev_run, prev_fp, prev_wr)) if *prev_run == run_key => {
                    if *prev_fp == decision_id {
                        rl.win_rate_delta = self.last_win_rate_delta;
                    } else {
                        let delta = ((wr - prev_wr) * 10.0).round() / 10.0;
                        rl.win_rate_delta = Some(delta);
                        self.last_win_rate_delta = Some(delta);
                        self.last_win_rate = Some((run_key, decision_id, wr));
                    }
                }
                _ => {
                    rl.win_rate_delta = None;
                    self.last_win_rate_delta = None;
                    self.last_win_rate = Some((run_key, decision_id, wr));
                }
            }
        }

        if !rl.coverage.is_supported() {
            let mut base = existing_stats.unwrap_or_else(|| Advice {
                title: decision::screen_name(screen, en).to_owned(),
                ..Default::default()
            });
            if base.detail.is_empty() {
                base.detail = rl.note.clone();
            }
            base.rl = Some(rl);
            self.advice = Some(base);
            return;
        }

        let engine_title = if !rl.model_label.is_empty() {
            rl.model_label.clone()
        } else if rl.engine_kind == RlEngineKind::SpireNet {
            "SpireNet RL".into()
        } else {
            "Spire Mentor RL".into()
        };
        let mut source = format!("{engine_title} · {}ms", rl.latency_ms);
        if let Some(wr) = rl.win_rate {
            source.push_str(&format!(" · {} {wr:.1}%", tr(en, "예상 승률", "Est. WR")));
            if let Some(d) = rl.win_rate_delta.filter(|d| d.abs() >= 0.05) {
                source.push_str(&format!(" ({d:+.1}%)"));
            }
        }
        if let Some(hp) = rl.expected_hp {
            source.push_str(&format!(" · {} {hp:.0}", tr(en, "예상 HP", "Est. HP")));
        }

        let mut insights: Vec<OptionInsight> = Vec::new();
        for (rank, cand) in rl.candidates.iter().enumerate() {
            if cand.key.is_empty() {
                continue;
            }
            let opt = items(frame, "options")
                .iter()
                .find(|o| decision::key(o) == cand.key);
            let id = opt.map(decision::model).unwrap_or("").to_owned();
            let display_name = opt
                .map(decision::name)
                .filter(|n| !n.is_empty())
                .unwrap_or(cand.label.as_str())
                .to_owned();
            let pct = (cand.prob * 1000.0).round() / 10.0;
            insights.push(OptionInsight {
                key: cand.key.clone(),
                id,
                name: display_name,
                rank: Some(rank + 1),
                rl_prob: Some(pct),
                rl_delta_wr: cand.delta_wr,
                rl_delta_logit: cand.delta_logit,
                rl_banned: cand.banned,
                target_id: cand.target.clone(),
                ..Default::default()
            });
        }
        // Ensure every chosen key in a non-combat multi-select has an insight entry for badges.
        for chosen_key in &rl.choices {
            if !insights.iter().any(|i| &i.key == chosen_key) {
                let opt = items(frame, "options")
                    .iter()
                    .find(|o| decision::key(o) == chosen_key);
                let id = opt.map(decision::model).unwrap_or("").to_owned();
                let display_name = opt
                    .map(decision::name)
                    .unwrap_or(chosen_key.as_str())
                    .to_owned();
                insights.push(OptionInsight {
                    key: chosen_key.clone(),
                    id,
                    name: display_name,
                    ..Default::default()
                });
            }
        }

        let combat_plan = if screen == "combat" {
            // Surface ONLY the single next recommended action rather than a multi-step rollout
            // sequence, because RL re-evaluates immediately after every single card/potion play.
            let single_step = rl
                .choice
                .as_deref()
                .map(|choice_key| {
                    let target = rl.target.clone().unwrap_or_default();
                    let base_label = items(frame, "options")
                        .iter()
                        .find(|o| decision::key(o) == choice_key)
                        .map(decision::name)
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned)
                        .or_else(|| {
                            rl.pv
                                .first()
                                .filter(|s| s.key == choice_key && !s.label.is_empty())
                                .map(|s| s.label.clone())
                        })
                        .or_else(|| {
                            rl.candidates
                                .iter()
                                .find(|c| c.key == choice_key && !c.label.is_empty())
                                .map(|c| c.label.clone())
                        })
                        .unwrap_or_else(|| choice_key.to_owned());
                    let label = if target.is_empty()
                        || base_label.contains("→")
                        || base_label.contains("->")
                    {
                        base_label
                    } else {
                        format!(
                            "{base_label} → {}",
                            combat::format_actor_label(frame, &target)
                        )
                    };
                    combat::CombatStep {
                        key: choice_key.to_owned(),
                        target,
                        label,
                        why: String::new(),
                    }
                })
                .or_else(|| {
                    rl.pv.first().map(|st| {
                        let label = if st.target.is_empty() {
                            st.label.clone()
                        } else {
                            format!(
                                "{} → {}",
                                st.label,
                                combat::format_actor_label(frame, &st.target)
                            )
                        };
                        combat::CombatStep {
                            key: st.key.clone(),
                            target: st.target.clone(),
                            label,
                            why: String::new(),
                        }
                    })
                });
            let steps: Vec<combat::CombatStep> = single_step.into_iter().collect();
            let alternative = rl.candidates.iter().find(|c| !c.is_best).map(|alt| {
                let target = alt.target.clone().unwrap_or_default();
                let label =
                    if target.is_empty() || alt.label.contains("→") || alt.label.contains("->") {
                        alt.label.clone()
                    } else {
                        format!(
                            "{} → {}",
                            alt.label,
                            combat::format_actor_label(frame, &target)
                        )
                    };
                combat::CombatAlternative {
                    label: format!("{} ({:.0}%)", tr(en, "2순위", "#2"), alt.prob * 100.0),
                    reason: alt
                        .delta_wr
                        .map(|d| format!("{d:+.1}%p"))
                        .unwrap_or_else(|| format!("{:.0}%", alt.prob * 100.0)),
                    steps: vec![combat::CombatStep {
                        key: alt.key.clone(),
                        target,
                        label,
                        why: String::new(),
                    }],
                    outcome: None,
                }
            });
            Some(combat::CombatPlan {
                steps,
                next: 0,
                outcome: None,
                alternative,
                is_local_lethal: rl.is_lethal,
                safety_warning: None,
                briefing: None,
            })
        } else {
            None
        };

        let mut routes = existing_stats
            .as_ref()
            .map(|a| a.routes.clone())
            .unwrap_or_default();
        if screen == "map" && !rl.route_nodes.is_empty() {
            if let Some(choice_key) = rl.choice.as_deref() {
                let graph = map::rooms(&frame["map"]);
                let damage =
                    map::RoomDamage::from_context(&Value::Null, &frame["map"], &frame["run"]);
                let no_rest_heal = map::rest_heal_blocked(&frame["run"]);
                let path_ids: Vec<String> = rl
                    .route_nodes
                    .iter()
                    .map(|(c, r)| format!("{c},{r}"))
                    .collect();
                let uses_boots = items(frame, "options")
                    .iter()
                    .find(|o| decision::key(o) == choice_key)
                    .is_some_and(|o| o["usesBoots"] == true);
                let stats =
                    map::compute_route_stats(&graph, &path_ids, damage, uses_boots, no_rest_heal);
                let rl_route = Route {
                    name: tr(en, "RL 추천 경로", "RL recommended route").into(),
                    option_key: choice_key.to_owned(),
                    nodes: rl.route_nodes.clone(),
                    stats,
                };
                routes.retain(|r| r.option_key != choice_key);
                routes.insert(0, rl_route);
            }
        }

        let title = if let Some(first) = combat_plan.as_ref().and_then(|p| p.steps.first()) {
            first.label.clone()
        } else if rl.is_lethal {
            tr(en, "이번 턴 처치 (RL)", "Lethal line (RL)").to_owned()
        } else {
            decision::screen_name(screen, en).to_owned()
        };

        let detail = if rl.choices.len() > 1 {
            let names: Vec<String> = rl
                .choices
                .iter()
                .map(|ck| {
                    items(frame, "options")
                        .iter()
                        .find(|o| decision::key(o) == ck)
                        .map(decision::name)
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| ck.clone())
                })
                .collect();
            let count = names.len();
            let joined = names.join(" + ");
            if en {
                format!(
                    "RL picks ({count}): {joined}. Press AI Explain for natural-language reasoning."
                )
            } else {
                format!("RL 추천 ({count}장): {joined}. 이유가 궁금하면 'AI 설명'을 누르세요.")
            }
        } else if let Some(first) = rl.candidates.first() {
            let pct = (first.prob * 100.0).round();
            if en {
                format!(
                    "RL recommendation: {} ({pct:.0}% confidence). Press AI Explain for natural-language reasoning.",
                    first.label
                )
            } else {
                format!(
                    "RL 추천: {} (신뢰도 {pct:.0}%). 이유가 궁금하면 'AI 설명'을 누르세요.",
                    first.label
                )
            }
        } else {
            String::new()
        };

        let advice = Advice {
            combat_plan,
            purchases: Vec::new(),
            title,
            detail,
            source,
            options: Vec::new(),
            choice: rl.choice.clone(),
            choices: rl.choices.clone(),
            routes,
            insights,
            meta: None,
            rl: Some(rl),
            explanation: None,
        };
        self.advice = Some(advice);
        if let Some(stats_prev) = existing_stats {
            self.merge_stats_preview(stats_prev);
        }
    }
}

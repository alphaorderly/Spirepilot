use super::decision::{items, key, legal, model, name, number, s, tr};
use super::Advice;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const MAX_COMBAT_STEPS: usize = 6;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct CombatStep {
    pub key: String,
    pub target: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CombatOutcome {
    pub expected_block: i64,
    pub expected_damage_taken: i64,
    pub expected_kills: usize,
    pub energy_left: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CombatAlternative {
    pub label: String,
    pub reason: String,
    pub steps: Vec<CombatStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<CombatOutcome>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CombatPlan {
    pub steps: Vec<CombatStep>,
    #[serde(default)]
    pub next: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<CombatOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative: Option<CombatAlternative>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_local_lethal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safety_warning: Option<String>,
}

impl CombatPlan {
    pub fn lines(&self) -> impl Iterator<Item = String> + '_ {
        self.steps.iter().enumerate().map(|(i, step)| {
            let marker = if i < self.next {
                "✓ "
            } else if i == self.next {
                "▸ "
            } else {
                ""
            };
            if step.why.is_empty() {
                format!("{marker}{}. {}", i + 1, step.label)
            } else {
                format!("{marker}{}. {} ({})", i + 1, step.label, step.why)
            }
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    reason: String,
    steps: Vec<StepRef>,
    #[serde(default)]
    outcome: Option<ReplyOutcome>,
    #[serde(default)]
    alternative: Option<ReplyAlternative>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepRef {
    #[serde(rename = "ref")]
    key: String,
    target: String,
    #[serde(default)]
    why: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReplyOutcome {
    expected_block: i64,
    expected_damage_taken: i64,
    expected_kills: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyAlternative {
    label: String,
    reason: String,
    steps: Vec<StepRef>,
}

pub(super) fn schema(frame: &Value) -> Value {
    let refs: Vec<_> = items(frame, "options").iter().map(key).collect();
    let step_schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["ref", "target", "why"],
        "properties": {
            "ref": { "type": "string", "enum": refs },
            "target": { "type": "string" },
            "why": { "type": "string" }
        }
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["steps", "reason", "outcome", "alternative"],
        "properties": {
            "reason": { "type": "string" },
            "steps": { "type": "array", "items": step_schema },
            "outcome": {
                "type": "object",
                "additionalProperties": false,
                "required": ["expectedBlock", "expectedDamageTaken", "expectedKills"],
                "properties": {
                    "expectedBlock": { "type": "integer" },
                    "expectedDamageTaken": { "type": "integer" },
                    "expectedKills": { "type": "integer" }
                }
            },
            "alternative": {
                "anyOf": [
                    { "type": "null" },
                    {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["label", "reason", "steps"],
                        "properties": {
                            "label": { "type": "string" },
                            "reason": { "type": "string" },
                            "steps": { "type": "array", "items": step_schema }
                        }
                    }
                ]
            }
        }
    })
}

pub(super) fn needs_target(card: &Value) -> bool {
    matches!(s(card, "target"), "AnyEnemy" | "AnyPlayer" | "AnyAlly")
}

fn valid_target(card: &Value, target: &str) -> bool {
    if needs_target(card) {
        !target.is_empty()
            && items(card, "targets")
                .iter()
                .any(|t| t.as_str() == Some(target))
    } else {
        target.is_empty()
    }
}

fn format_step_label(frame: &Value, option: &Value, target: &str) -> String {
    let mut label = name(option).to_owned();
    if !target.is_empty() {
        let actors = items(frame, "enemies").iter().chain(items(frame, "allies"));
        label.push_str(" → ");
        if let Some(actor) = actors.clone().find(|actor| s(actor, "id") == target) {
            label.push_str(name(actor));
            if actors.clone().filter(|a| name(a) == name(actor)).count() > 1 {
                let suffix = target.rsplit(':').next().unwrap_or(target);
                label.push_str(&format!(" #{suffix}"));
            }
        } else {
            label.push_str(target);
        }
    }
    label
}

fn might_generate_resource(option: &Value) -> bool {
    if s(option, "kind") == "potion" || option["costX"] == true || option["costsX"] == true {
        return true;
    }
    let desc = s(option, "description").to_ascii_lowercase();
    desc.contains('⚡')
        || desc.contains('★')
        || desc.contains("energy")
        || desc.contains("에너지")
        || desc.contains("star")
        || desc.contains("별")
        || desc.contains("[e]")
        || desc.contains("gain [")
        || desc.contains("cost 0")
        || desc.contains("비용이 0")
        || desc.contains("비용을 0")
        || desc.contains("free")
}

fn validate_steps(
    frame: &Value,
    raw_steps: &[StepRef],
) -> Result<Vec<CombatStep>, String> {
    if raw_steps.len() > MAX_COMBAT_STEPS {
        return Err("Invalid combat plan length or reason".into());
    }
    let run = &frame["run"];
    let mut seen = HashSet::new();
    let mut steps = Vec::with_capacity(raw_steps.len());
    let mut energy_budget = number(run, "energy");
    let mut star_budget = number(run, "stars");
    let mut resource_uncertain = false;

    for (i, step) in raw_steps.iter().enumerate() {
        let option = items(frame, "options")
            .iter()
            .find(|o| key(o) == step.key)
            .ok_or("Unknown combat action")?;
        if !seen.insert(&step.key) || (i == 0 && !legal(option, run, "combat")) {
            return Err("Unavailable combat action".into());
        }
        if !valid_target(option, &step.target) {
            return Err("Target no longer available".into());
        }
        if i + 1 < raw_steps.len()
            && (step.key == "END_TURN" || number(option, "draw").is_some_and(|n| n > 0))
        {
            return Err("Plan continues beyond a turn end or draw".into());
        }
        if step.key != "END_TURN" && !resource_uncertain {
            if let (Some(rem), Some(cost)) = (energy_budget, number(option, "cost")) {
                if cost > 0 {
                    if cost > rem {
                        return Err("Plan exceeds available energy".into());
                    }
                    energy_budget = Some(rem - cost);
                }
            }
            if let (Some(rem), Some(scost)) = (star_budget, number(option, "starCost")) {
                if scost > 0 {
                    if scost > rem {
                        return Err("Plan exceeds available stars".into());
                    }
                    star_budget = Some(rem - scost);
                }
            }
            if might_generate_resource(option) {
                resource_uncertain = true;
            }
        }
        steps.push(CombatStep {
            key: step.key.clone(),
            target: step.target.clone(),
            label: format_step_label(frame, option, &step.target),
            why: step.why.trim().to_owned(),
        });
    }
    Ok(steps)
}

fn project_outcome(
    frame: &Value,
    steps: &[CombatStep],
    fallback: Option<&ReplyOutcome>,
) -> Option<CombatOutcome> {
    let enemies = items(frame, "enemies");
    if enemies.is_empty() && fallback.is_none() {
        return None;
    }
    let run = &frame["run"];
    let mut block = number(run, "block").unwrap_or(0);
    let mut energy = number(run, "energy").unwrap_or(0);
    let mut hp_map: HashMap<&str, (i64, i64, i64)> = HashMap::new();
    for e in enemies {
        let id = s(e, "id");
        if id.is_empty() {
            continue;
        }
        let hp = number(e, "hp").unwrap_or(0);
        let eblock = number(e, "block").unwrap_or(0);
        let dmg = number(e, "damage").unwrap_or(0).max(0);
        let hits = number(e, "hits").unwrap_or(1).max(1);
        hp_map.insert(id, (hp, eblock, dmg * hits));
    }
    let mut deterministic = true;
    for step in steps {
        if step.key == "END_TURN" {
            break;
        }
        let Some(opt) = items(frame, "options").iter().find(|o| key(o) == step.key) else {
            deterministic = false;
            continue;
        };
        if s(opt, "kind") == "potion" || opt["costX"] == true || opt["costsX"] == true {
            deterministic = false;
        }
        if let Some(cost) = number(opt, "cost") {
            if cost >= 0 {
                energy = (energy - cost).max(0);
            }
        }
        if let Some(b) = number(opt, "block") {
            if b > 0 {
                block += b;
            }
        }
        let dmg = number(opt, "damage").unwrap_or(0).max(0);
        let hits = number(opt, "hits").unwrap_or(1).max(1);
        if dmg > 0 {
            let total = dmg * hits;
            if s(opt, "target") == "AllEnemies" {
                for entry in hp_map.values_mut() {
                    apply_damage(entry, total);
                }
            } else if !step.target.is_empty() {
                if let Some(entry) = hp_map.get_mut(step.target.as_str()) {
                    apply_damage(entry, total);
                }
            } else {
                deterministic = false;
            }
        }
    }
    let kills = hp_map
        .values()
        .filter(|(hp, _, _)| *hp <= 0)
        .count();
    let incoming: i64 = hp_map
        .values()
        .filter(|(hp, _, _)| *hp > 0)
        .map(|(_, _, inc)| *inc)
        .sum();
    let local_taken = (incoming - block).max(0);

    if let Some(fb) = fallback.filter(|_| !deterministic) {
        Some(CombatOutcome {
            expected_block: fb.expected_block.max(0),
            expected_damage_taken: fb.expected_damage_taken.max(0),
            expected_kills: fb.expected_kills.min(enemies.len()),
            energy_left: energy,
        })
    } else {
        Some(CombatOutcome {
            expected_block: block,
            expected_damage_taken: local_taken,
            expected_kills: kills,
            energy_left: energy,
        })
    }
}

fn apply_damage(enemy: &mut (i64, i64, i64), damage: i64) {
    let absorbed = enemy.1.min(damage);
    enemy.1 -= absorbed;
    enemy.0 = (enemy.0 - (damage - absorbed)).max(0);
}

pub(super) fn parse(frame: &Value, reply: Value) -> Result<(CombatPlan, String), String> {
    let reply: Reply = serde_json::from_value(reply).map_err(|_| "Invalid combat plan format")?;
    let reason = reply.reason.trim();
    if reason.is_empty() {
        return Err("Invalid combat plan length or reason".into());
    }
    let steps = validate_steps(frame, &reply.steps)?;
    let outcome = project_outcome(frame, &steps, reply.outcome.as_ref());
    let alternative = reply.alternative.and_then(|alt| {
        let alt_label = alt.label.trim();
        let alt_reason = alt.reason.trim();
        if alt_label.is_empty() || alt_reason.is_empty() || alt.steps.is_empty() {
            return None;
        }
        let alt_steps = validate_steps(frame, &alt.steps).ok()?;
        let same = alt_steps.len() == steps.len()
            && alt_steps
                .iter()
                .zip(&steps)
                .all(|(a, b)| a.key == b.key && a.target == b.target);
        if same {
            return None;
        }
        let alt_outcome = project_outcome(frame, &alt_steps, None);
        Some(CombatAlternative {
            label: alt_label.to_owned(),
            reason: alt_reason.to_owned(),
            steps: alt_steps,
            outcome: alt_outcome,
        })
    });
    Ok((
        CombatPlan {
            steps,
            next: 0,
            outcome,
            alternative,
            is_local_lethal: false,
            safety_warning: None,
        },
        reason.to_owned(),
    ))
}

// ---------------------------------------------------------------------------
// Local 0ms Tactical Solver & End-Turn Safety Guard
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct SimCard {
    key: String,
    label_base: String,
    cost: i64,
    star_cost: i64,
    damage: i64,
    block: i64,
    aoe: bool,
    targeted: bool,
    valid_targets: Vec<usize>,
}

#[derive(Clone, Debug)]
struct SimEnemy {
    id: String,
    name: String,
    hp: i64,
    block: i64,
    incoming: i64,
    protected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TacticalAnalysis {
    pub incoming_damage: i64,
    pub current_block: i64,
    pub unblocked_incoming: i64,
    pub min_damage_taken: i64,
    pub max_total_block: i64,
    pub max_single_target_damage: i64,
    pub killable_enemies: Vec<String>,
    pub lethal_plan: Option<CombatPlan>,
    pub safety_warning: Option<String>,
}

impl TacticalAnalysis {
    pub fn to_prompt_json(&self) -> Value {
        json!({
            "incomingDamage": self.incoming_damage,
            "currentBlock": self.current_block,
            "unblockedIncoming": self.unblocked_incoming,
            "lethalFound": self.lethal_plan.is_some(),
            "minDamageTaken": self.min_damage_taken,
            "maxTotalBlock": self.max_total_block,
            "maxSingleTargetDamage": self.max_single_target_damage,
            "killableEnemies": self.killable_enemies,
        })
    }
}

fn has_protective_power(enemy: &Value) -> bool {
    items(enemy, "powers").iter().any(|p| {
        let id = s(p, "id").to_ascii_uppercase();
        id.contains("INTANGIBLE")
            || id.contains("INVINCIBLE")
            || id.contains("BUFFER")
            || id.contains("SPLIT")
            || id.contains("REBIRTH")
            || id.contains("SPORE")
            || id.contains("UNAWAKENED")
            || id.contains("REGROW")
            || id.contains("MINION")
    })
}

fn is_deterministic_sim_card(opt: &Value) -> bool {
    if s(opt, "kind") != "card" {
        return false;
    }
    if opt["costX"] == true || opt["costsX"] == true || opt["starCostX"] == true {
        return false;
    }
    if number(opt, "draw").is_some_and(|n| n > 0) {
        return false;
    }
    let target = s(opt, "target");
    if target == "RandomEnemy" {
        return false;
    }
    let cost = number(opt, "cost").unwrap_or(-1);
    cost >= 0
}

pub fn analyze(frame: &Value, en: bool) -> TacticalAnalysis {
    let run = &frame["run"];
    let energy = number(run, "energy").unwrap_or(0).max(0);
    let stars = number(run, "stars").unwrap_or(0).max(0);
    let current_block = number(run, "block").unwrap_or(0).max(0);

    let enemies_raw = items(frame, "enemies");
    let mut enemies = Vec::with_capacity(enemies_raw.len());
    let mut id_to_idx = HashMap::new();
    for e in enemies_raw {
        let id = s(e, "id").to_owned();
        let hp = number(e, "hp").unwrap_or(0);
        if id.is_empty() || hp <= 0 {
            continue;
        }
        let eblock = number(e, "block").unwrap_or(0).max(0);
        let dmg = number(e, "damage").unwrap_or(0).max(0);
        let hits = number(e, "hits").unwrap_or(1).max(1);
        id_to_idx.insert(id.clone(), enemies.len());
        enemies.push(SimEnemy {
            id,
            name: name(e).to_owned(),
            hp,
            block: eblock,
            incoming: dmg * hits,
            protected: has_protective_power(e),
        });
    }

    let incoming_damage: i64 = enemies.iter().map(|e| e.incoming).sum();
    let unblocked_incoming = (incoming_damage - current_block).max(0);

    let mut cards = Vec::new();
    let mut has_free_benign_card = false;
    let mut has_playable_block_card = false;

    for opt in items(frame, "options") {
        if s(opt, "kind") != "card" || !legal(opt, run, "combat") {
            continue;
        }
        let cost = number(opt, "cost").unwrap_or(-1);
        let star_cost = number(opt, "starCost").unwrap_or(0).max(0);
        let block = number(opt, "block").unwrap_or(0).max(0);
        if block > 0 && cost <= energy && star_cost <= stars {
            has_playable_block_card = true;
        }
        if cost == 0 && star_cost == 0 && opt["costX"] != true {
            let ct = s(opt, "cardType");
            if ct != "Curse" && ct != "Status" {
                has_free_benign_card = true;
            }
        }
        if !is_deterministic_sim_card(opt) {
            continue;
        }
        let dmg = number(opt, "damage").unwrap_or(0).max(0);
        let hits = number(opt, "hits").unwrap_or(1).max(1);
        let total_dmg = dmg * hits;
        if total_dmg == 0 && block == 0 {
            continue;
        }
        let target_type = s(opt, "target");
        let aoe = target_type == "AllEnemies";
        let targeted = target_type == "AnyEnemy";
        let valid_targets: Vec<usize> = if targeted {
            items(opt, "targets")
                .iter()
                .filter_map(|t| t.as_str().and_then(|id| id_to_idx.get(id).copied()))
                .collect()
        } else {
            Vec::new()
        };
        if targeted && valid_targets.is_empty() && block == 0 {
            continue;
        }
        cards.push(SimCard {
            key: key(opt).to_owned(),
            label_base: name(opt).to_owned(),
            cost,
            star_cost,
            damage: total_dmg,
            block,
            aoe,
            targeted,
            valid_targets,
        });
    }

    // Limit branch count for sub-millisecond guarantee
    cards.sort_by(|a, b| {
        (b.damage + b.block)
            .cmp(&(a.damage + a.block))
            .then_with(|| a.cost.cmp(&b.cost))
    });
    cards.truncate(10);

    let mut analysis = TacticalAnalysis {
        incoming_damage,
        current_block,
        unblocked_incoming,
        min_damage_taken: unblocked_incoming,
        max_total_block: current_block,
        ..Default::default()
    };

    if enemies.is_empty() || cards.is_empty() {
        analysis.safety_warning = build_safety_warning(
            &analysis,
            energy,
            has_playable_block_card,
            has_free_benign_card,
            en,
        );
        return analysis;
    }

    // 1. Compute max single-target damage & max total block (simple subset DFS)
    struct SearchState<'a> {
        cards: &'a [SimCard],
        enemies: &'a [SimEnemy],
        best_lethal: Option<(usize, i64, Vec<(usize, Option<usize>)>)>,
        min_taken: i64,
        max_block: i64,
        max_single_dmg: i64,
        killed_mask: u32,
        nodes: usize,
    }

    const MAX_NODES: usize = 2500;
    let can_trust_lethal = !enemies.is_empty() && enemies.iter().all(|e| !e.protected);

    fn dfs(
        st: &mut SearchState<'_>,
        used_mask: u16,
        energy: i64,
        stars: i64,
        block: i64,
        ehp: &mut [(i64, i64)],
        path: &mut Vec<(usize, Option<usize>)>,
        single_dmg: i64,
    ) {
        if st.nodes >= MAX_NODES {
            return;
        }
        st.nodes += 1;

        st.max_block = st.max_block.max(block);
        st.max_single_dmg = st.max_single_dmg.max(single_dmg);

        let mut alive_incoming = 0i64;
        let mut all_dead = true;
        for (idx, (hp, _)) in ehp.iter().enumerate() {
            if *hp > 0 {
                all_dead = false;
                alive_incoming += st.enemies[idx].incoming;
            } else if idx < 32 {
                st.killed_mask |= 1u32 << idx;
            }
        }
        let taken = (alive_incoming - block).max(0);
        st.min_taken = st.min_taken.min(taken);

        if all_dead {
            let better = match &st.best_lethal {
                None => true,
                Some((best_len, best_energy, _)) => {
                    path.len() < *best_len || (path.len() == *best_len && energy > *best_energy)
                }
            };
            if better {
                st.best_lethal = Some((path.len(), energy, path.clone()));
            }
            return;
        }

        if path.len() >= MAX_COMBAT_STEPS {
            return;
        }

        // Order-independent pruning for non-targeted/same-target exploration:
        // Try each unused affordable card.
        for ci in 0..st.cards.len() {
            if (used_mask & (1u16 << ci)) != 0 {
                continue;
            }
            let c = &st.cards[ci];
            if c.cost > energy || c.star_cost > stars {
                continue;
            }
            let next_mask = used_mask | (1u16 << ci);
            if c.targeted && c.damage > 0 {
                for &ti in &c.valid_targets {
                    if ehp[ti].0 <= 0 {
                        continue;
                    }
                    let saved = ehp[ti];
                    let mut tmp = (ehp[ti].0, ehp[ti].1, 0);
                    apply_damage(&mut tmp, c.damage);
                    ehp[ti] = (tmp.0, tmp.1);
                    path.push((ci, Some(ti)));
                    dfs(
                        st,
                        next_mask,
                        energy - c.cost,
                        stars - c.star_cost,
                        block + c.block,
                        ehp,
                        path,
                        single_dmg + c.damage,
                    );
                    path.pop();
                    ehp[ti] = saved;
                }
            } else {
                let mut saved_all: Vec<(i64, i64)> = Vec::new();
                if c.aoe && c.damage > 0 {
                    saved_all = ehp.to_vec();
                    for slot in ehp.iter_mut() {
                        if slot.0 > 0 {
                            let mut tmp = (slot.0, slot.1, 0);
                            apply_damage(&mut tmp, c.damage);
                            *slot = (tmp.0, tmp.1);
                        }
                    }
                }
                path.push((ci, None));
                dfs(
                    st,
                    next_mask,
                    energy - c.cost,
                    stars - c.star_cost,
                    block + c.block,
                    ehp,
                    path,
                    single_dmg + if c.aoe { c.damage } else { 0 },
                );
                path.pop();
                if !saved_all.is_empty() {
                    ehp.copy_from_slice(&saved_all);
                }
            }
        }
    }

    let mut ehp: Vec<(i64, i64)> = enemies.iter().map(|e| (e.hp, e.block)).collect();
    let mut path = Vec::new();
    let mut st = SearchState {
        cards: &cards,
        enemies: &enemies,
        best_lethal: None,
        min_taken: unblocked_incoming,
        max_block: current_block,
        max_single_dmg: 0,
        killed_mask: 0,
        nodes: 0,
    };
    dfs(&mut st, 0, energy, stars, current_block, &mut ehp, &mut path, 0);

    analysis.min_damage_taken = st.min_taken;
    analysis.max_total_block = st.max_block;
    analysis.max_single_target_damage = st.max_single_dmg;
    for (idx, e) in enemies.iter().enumerate() {
        if !e.protected && idx < 32 && (st.killed_mask & (1u32 << idx)) != 0 {
            analysis.killable_enemies.push(e.id.clone());
        }
    }

    if can_trust_lethal {
        if let Some((_, energy_left, seq)) = st.best_lethal {
            let mut steps = Vec::with_capacity(seq.len());
            for (ci, target_idx) in seq {
                let c = &cards[ci];
                let target_id = target_idx.map(|ti| enemies[ti].id.clone()).unwrap_or_default();
                let opt = items(frame, "options").iter().find(|o| key(o) == c.key);
                let label = opt
                    .map(|o| format_step_label(frame, o, &target_id))
                    .unwrap_or_else(|| c.label_base.clone());
                let why = if let Some(ti) = target_idx {
                    tr(
                        en,
                        &format!("{} 처치용 피해 {}", enemies[ti].name, c.damage),
                        &format!("Deal {} toward {}", c.damage, enemies[ti].name),
                    )
                    .to_owned()
                } else if c.aoe {
                    tr(
                        en,
                        &format!("전체 피해 {}", c.damage),
                        &format!("AoE {} damage", c.damage),
                    )
                    .to_owned()
                } else {
                    String::new()
                };
                steps.push(CombatStep {
                    key: c.key.clone(),
                    target: target_id,
                    label,
                    why,
                });
            }
            if !steps.is_empty() {
                analysis.lethal_plan = Some(CombatPlan {
                    steps,
                    next: 0,
                    outcome: Some(CombatOutcome {
                        expected_block: current_block,
                        expected_damage_taken: 0,
                        expected_kills: enemies.len(),
                        energy_left,
                    }),
                    alternative: None,
                    is_local_lethal: true,
                    safety_warning: None,
                });
            }
        }
    }

    analysis.safety_warning = build_safety_warning(
        &analysis,
        energy,
        has_playable_block_card,
        has_free_benign_card,
        en,
    );
    analysis
}

fn build_safety_warning(
    analysis: &TacticalAnalysis,
    energy: i64,
    has_playable_block: bool,
    has_free_benign: bool,
    en: bool,
) -> Option<String> {
    if analysis.lethal_plan.is_some() {
        return None;
    }
    if analysis.unblocked_incoming > 0 && analysis.min_damage_taken < analysis.unblocked_incoming {
        let saved = analysis.unblocked_incoming - analysis.min_damage_taken;
        return Some(if en {
            format!(
                "Incoming {} unblocked — can reduce by {} (min taken {})",
                analysis.unblocked_incoming, saved, analysis.min_damage_taken
            )
        } else {
            format!(
                "예고 피해 {} 무방비 — 최대 {} 경감 가능 (최소 피격 {})",
                analysis.unblocked_incoming, saved, analysis.min_damage_taken
            )
        });
    }
    if analysis.unblocked_incoming > 0 && has_playable_block {
        return Some(
            tr(
                en,
                "남은 에너지로 방어 카드를 낼 수 있습니다",
                "Playable block card still available",
            )
            .to_owned(),
        );
    }
    if energy == 0 && has_free_benign {
        return Some(
            tr(
                en,
                "0코스트 사용 가능 카드가 손에 남아 있습니다",
                "Playable 0-cost card still in hand",
            )
            .to_owned(),
        );
    }
    None
}

pub fn local_lethal_advice(analysis: &TacticalAnalysis, en: bool) -> Option<Advice> {
    let plan = analysis.lethal_plan.clone()?;
    let choice = plan.steps.first().map(|s| s.key.clone());
    let kills = plan
        .outcome
        .as_ref()
        .map(|o| o.expected_kills)
        .unwrap_or(1);
    let detail = if en {
        format!(
            "Guaranteed lethal in {} step(s) — eliminates all {} enemies with 0 damage taken.",
            plan.steps.len(),
            kills
        )
    } else {
        format!(
            "{}수 확정 킬각 — 적 {}마리 전원 처치 (피격 0).",
            plan.steps.len(),
            kills
        )
    };
    Some(Advice {
        title: tr(en, "★ 확정 킬각", "★ Guaranteed Lethal").to_owned(),
        detail,
        source: tr(en, "로컬 킬각 계산기", "Local Lethal Solver").to_owned(),
        choice,
        combat_plan: Some(plan),
        ..Default::default()
    })
}

pub fn is_dangerous_turn(frame: &Value, analysis: &TacticalAnalysis) -> bool {
    let run = &frame["run"];
    let room = s(run, "roomType").to_ascii_lowercase();
    if room.contains("boss") || room.contains("elite") {
        return true;
    }
    if analysis.unblocked_incoming <= 0 {
        return false;
    }
    let hp = number(run, "hp").unwrap_or(50).max(1);
    // Dangerous if unblocked incoming is lethal or >= 20% of current HP or >= 15 damage
    analysis.unblocked_incoming >= hp
        || analysis.unblocked_incoming * 5 >= hp
        || analysis.unblocked_incoming >= 15
}

// ---------------------------------------------------------------------------
// Step-by-step Tracking with Copy-Equivalence Matching
// ---------------------------------------------------------------------------

#[derive(PartialEq, Eq)]
struct OptionSig<'a> {
    kind: &'a str,
    model_id: &'a str,
    upgrade: i64,
    cost: i64,
    cost_x: bool,
    star_cost: i64,
    star_cost_x: bool,
    enchantment: &'a str,
    affliction: &'a str,
    playable: bool,
}

fn option_signature<'a>(opt: &'a Value, run: &Value) -> OptionSig<'a> {
    OptionSig {
        kind: s(opt, "kind"),
        model_id: model(opt),
        upgrade: number(opt, "upgrade").unwrap_or(0),
        cost: number(opt, "cost").unwrap_or(-1),
        cost_x: opt["costX"] == true || opt["costsX"] == true,
        star_cost: number(opt, "starCost").unwrap_or(0),
        star_cost_x: opt["starCostX"] == true,
        enchantment: s(opt, "enchantment"),
        affliction: s(opt, "affliction"),
        playable: legal(opt, run, "combat"),
    }
}

/// The last settled snapshot anchors the completed-play log. Never infer plays from missing cards.
pub(super) struct Tracking {
    settled: Value,
    advice: Advice,
}

pub(super) enum Progress {
    Resolving,
    Paused,
    Show(Advice),
    DrawInterrupted,
    Stop,
}

impl Tracking {
    pub fn start(frame: &Value, advice: &Advice) -> Option<Self> {
        let turn = &frame["combatTurn"];
        let plan = advice.combat_plan.as_ref()?;
        if plan.steps.len() < 2
            || s(frame, "session").is_empty()
            || number(&frame["run"], "turn").is_none()
            || turn["combatId"].as_u64().is_none()
            || turn["plays"].as_array().is_none()
            || turn["interruptions"].as_u64().is_none()
            || turn["ready"] != true
            || turn["playerTurn"] != true
        {
            return None;
        }
        Some(Self {
            settled: frame.clone(),
            advice: advice.clone(),
        })
    }

    pub fn observe(&mut self, frame: &Value) -> Progress {
        // Viewing deck, piles, non-travelable map, or pause during combat should not discard an active plan.
        if frame["screen"] != "combat" {
            if frame["screen"] == "idle"
                || frame["inCombat"] == true
                || (frame["screen"] == "map" && items(frame, "options").is_empty())
            {
                return Progress::Paused;
            }
            return Progress::Stop;
        }
        let before = &self.settled["combatTurn"];
        let now = &frame["combatTurn"];
        if now["playerTurn"] != true
            || self.settled["session"] != frame["session"]
            || self.settled["run"]["turn"] != frame["run"]["turn"]
            || now["combatId"] != before["combatId"]
        {
            return Progress::Stop;
        }
        let before_int = before["interruptions"].as_u64();
        let now_int = now["interruptions"].as_u64();
        if now_int != before_int {
            if now_int > before_int && now["ready"] == true {
                return Progress::DrawInterrupted;
            }
            return Progress::Stop;
        }
        let Some(plays) = now["plays"].as_array() else {
            return Progress::Stop;
        };
        let Some(delta) = plays.strip_prefix(items(before, "plays")) else {
            return Progress::Stop;
        };

        let settled_opts = items(&self.settled, "options");
        let settled_run = &self.settled["run"];
        let plan = self.advice.combat_plan.as_mut().unwrap();
        let remaining_len = plan.steps.len().saturating_sub(plan.next);
        if delta.len() >= remaining_len {
            return Progress::Stop;
        }

        // Verify each play against the remaining steps, allowing identical copy swaps!
        let mut working_steps = plan.steps[plan.next..].to_vec();
        for (idx, play) in delta.iter().enumerate() {
            let played_key = s(play, "key");
            let played_target = s(play, "target");
            let expected = &working_steps[idx];
            if played_target != expected.target {
                return Progress::Stop;
            }
            if played_key == expected.key {
                continue;
            }
            // Check copy equivalence between played_key and expected.key in the settled hand!
            let played_opt = settled_opts.iter().find(|o| key(o) == played_key);
            let expected_opt = settled_opts.iter().find(|o| key(o) == expected.key);
            let equivalent = match (played_opt, expected_opt) {
                (Some(a), Some(b)) => {
                    s(a, "kind") == "card"
                        && option_signature(a, settled_run) == option_signature(b, settled_run)
                }
                _ => false,
            };
            if !equivalent {
                return Progress::Stop;
            }
            // Swap keys in any later step that referenced played_key so it now points to the unused copy!
            let unused_key = expected.key.clone();
            working_steps[idx].key = played_key.to_owned();
            for later in &mut working_steps[idx + 1..] {
                if later.key == played_key {
                    later.key = unused_key.clone();
                }
            }
        }

        if now["ready"] == false {
            return Progress::Resolving;
        }
        if now["ready"] != true {
            return Progress::Stop;
        }
        if delta.is_empty() {
            if super::decision::remote_input(frame) == super::decision::remote_input(&self.settled)
            {
                self.settled = frame.clone();
                return Progress::Show(self.advice.clone());
            }
            return Progress::Stop;
        }
        let played: HashSet<_> = delta.iter().map(|p| s(p, "key")).collect();
        let expected: HashSet<_> = settled_opts
            .iter()
            .map(key)
            .filter(|k| !played.contains(k))
            .collect();
        let present: HashSet<_> = items(frame, "options").iter().map(key).collect();
        let next = &working_steps[delta.len()];
        if expected != present
            || !items(frame, "options").iter().any(|o| {
                key(o) == next.key
                    && legal(o, &frame["run"], "combat")
                    && valid_target(o, &next.target)
            })
        {
            return Progress::Stop;
        }
        // Commit any copy-swapped keys into the active plan
        let start = plan.next;
        plan.steps[start..].clone_from_slice(&working_steps);
        self.advice.choice = Some(next.key.clone());
        plan.next += delta.len();
        self.settled = frame.clone();
        Progress::Show(self.advice.clone())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::coach) fn frame() -> Value {
        json!({
            "session":"game","screen":"combat","run":{"turn":1,"energy":3,"stars":0,"block":0,"hp":60},
            "combatTurn":{"combatId":11,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "enemies":[{"id":"slug:1","name":"Slug"},{"id":"slug:2","name":"Slug"}],
            "options":[
                {"key":"hand:a","id":"GUARD","name":"Guard","kind":"card","cost":1,"playable":true},
                {"key":"hand:b","id":"HIT","name":"Hit","kind":"card","cost":1,"target":"AnyEnemy","targets":["slug:1","slug:2"]},
                {"key":"hand:c","id":"HIT","name":"Hit","kind":"card","cost":1,"target":"AnyEnemy","targets":["slug:1","slug:2"]},
                {"key":"END_TURN","kind":"endTurn","name":"End turn"}
            ]
        })
    }

    pub(in crate::coach) fn reply() -> Value {
        json!({
            "reason":"Block before attacking.",
            "steps":[
                {"ref":"hand:a","target":"","why":"Mitigate incoming"},
                {"ref":"hand:c","target":"slug:2","why":"Chip slug 2"},
                {"ref":"hand:b","target":"slug:1","why":"Chip slug 1"}
            ],
            "outcome":{"expectedBlock":5,"expectedDamageTaken":0,"expectedKills":0},
            "alternative":null
        })
    }

    pub(in crate::coach) fn play(frame: &mut Value, key: &str, target: &str) {
        frame["combatTurn"]["plays"]
            .as_array_mut()
            .unwrap()
            .push(json!({"key":key,"target":target}));
        frame["options"]
            .as_array_mut()
            .unwrap()
            .retain(|o| o["key"] != key);
        frame["run"]["energy"] = json!(frame["run"]["energy"].as_i64().unwrap() - 1);
    }

    fn accepted(frame: &Value) -> Advice {
        let (plan, detail) = parse(frame, reply()).unwrap();
        Advice {
            choice: Some(plan.steps[0].key.clone()),
            combat_plan: Some(plan),
            detail,
            ..Default::default()
        }
    }

    #[test]
    fn follows_finished_card_instances_across_intermediate_and_coalesced_frames() {
        let initial = frame();
        let mut f = initial.clone();
        let mut tracker = Tracking::start(&f, &accepted(&f)).unwrap();
        f["combatTurn"]["ready"] = json!(false);
        f["options"].as_array_mut().unwrap().remove(0);
        assert!(matches!(tracker.observe(&f), Progress::Resolving));
        f = initial;
        play(&mut f, "hand:a", "");
        play(&mut f, "hand:c", "slug:2");
        let Progress::Show(advice) = tracker.observe(&f) else {
            panic!("expected third step")
        };
        assert_eq!(advice.choice.as_deref(), Some("hand:b"));
        assert_eq!(advice.combat_target(), Some("slug:1"));
        assert_eq!(advice.combat_plan.unwrap().next, 2);
        play(&mut f, "hand:b", "slug:1");
        assert!(matches!(tracker.observe(&f), Progress::Stop));
    }

    #[test]
    fn allows_swapping_identical_card_copies_and_remaps_remaining_steps() {
        let initial = frame();
        let mut f = initial.clone();
        let mut tracker = Tracking::start(&f, &accepted(&f)).unwrap();
        play(&mut f, "hand:a", "");
        // Player plays identical copy hand:b -> slug:2 instead of hand:c -> slug:2
        play(&mut f, "hand:b", "slug:2");
        let Progress::Show(advice) = tracker.observe(&f) else {
            panic!("identical copy swap should preserve plan")
        };
        // Step 3 should seamlessly remap to the remaining copy hand:c -> slug:1!
        assert_eq!(advice.choice.as_deref(), Some("hand:c"));
        assert_eq!(advice.combat_target(), Some("slug:1"));
        assert_eq!(advice.combat_plan.unwrap().next, 2);
    }

    #[test]
    fn rejects_non_identical_copy_swap() {
        let mut initial = frame();
        initial["options"][1]["upgrade"] = json!(1); // hand:b is upgraded, hand:c is not
        let mut f = initial.clone();
        let mut tracker = Tracking::start(&f, &accepted(&f)).unwrap();
        play(&mut f, "hand:a", "");
        play(&mut f, "hand:b", "slug:2");
        assert!(matches!(tracker.observe(&f), Progress::Stop));
    }

    #[test]
    fn discards_unverified_or_divergent_sequences() {
        let initial = frame();
        for variant in [
            "discard",
            "wrong target",
            "energy",
            "dead target",
            "end turn",
            "new turn",
            "new fight",
            "missing log",
            "new card",
        ] {
            let mut tracker = Tracking::start(&initial, &accepted(&initial)).unwrap();
            let mut f = initial.clone();
            play(&mut f, "hand:a", "");
            match variant {
                "discard" => f["combatTurn"]["plays"] = json!([]),
                "wrong target" => play(&mut f, "hand:c", "slug:1"),
                "energy" => f["run"]["energy"] = json!(0),
                "dead target" => f["options"][1]["targets"] = json!(["slug:1"]),
                "end turn" => f["combatTurn"]["playerTurn"] = json!(false),
                "new turn" => f["run"]["turn"] = json!(2),
                "new fight" => f["combatTurn"]["combatId"] = json!(12),
                "missing log" => f["combatTurn"] = Value::Null,
                "new card" => f["options"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"key":"new"})),
                _ => unreachable!(),
            }
            assert!(matches!(tracker.observe(&f), Progress::Stop), "{variant}");
        }
        // Draw interruption is signaled distinctly for optional auto-continue
        let mut tracker = Tracking::start(&initial, &accepted(&initial)).unwrap();
        let mut f = initial.clone();
        play(&mut f, "hand:a", "");
        f["combatTurn"]["interruptions"] = json!(1);
        assert!(matches!(tracker.observe(&f), Progress::DrawInterrupted));

        let mut legacy = initial;
        legacy.as_object_mut().unwrap().remove("combatTurn");
        assert!(Tracking::start(&legacy, &accepted(&legacy)).is_none());
    }

    #[test]
    fn validates_sequence_boundaries_energy_and_future_actions() {
        let mut f = frame();
        f["options"][2]["playable"] = json!(false);
        // A future card can become playable after an earlier card resolves.
        assert!(parse(&f, reply()).is_ok());
        let mut r = reply();
        r["steps"][0]["ref"] = json!("hand:c");
        assert!(parse(&f, r).is_err());
        for invalid in [
            json!([{"ref":"hand:a","target":"","why":""},{"ref":"hand:a","target":"","why":""}]),
            json!([{"ref":"END_TURN","target":"","why":""},{"ref":"hand:b","target":"slug:2","why":""}]),
            json!([{"ref":"missing","target":"","why":""}]),
            json!([{"ref":"hand:a","target":"slug:1","why":""}]),
            json!([{"ref":"hand:b","target":"missing","why":""}]),
        ] {
            assert!(parse(&f, json!({"steps":invalid,"reason":"test"})).is_err());
        }
        // Cumulative energy validation rejects 4 energy spent when only 3 available
        f["options"][1]["cost"] = json!(2);
        f["options"][2]["cost"] = json!(2);
        assert!(parse(&f, reply()).is_err());

        // Restore cost and test draw stop
        f["options"][1]["cost"] = json!(1);
        f["options"][2]["cost"] = json!(1);
        f["options"][0]["draw"] = json!(1);
        assert!(parse(&f, reply()).is_err());
        assert!(parse(&f, json!({"steps":[],"reason":"Wait for the draw."})).is_ok());
    }

    #[test]
    fn local_solver_finds_guaranteed_lethal_and_safety_warnings() {
        let lethal_frame = json!({
            "session":"game","screen":"combat",
            "run":{"turn":2,"energy":3,"stars":0,"block":0,"hp":50},
            "combatTurn":{"combatId":1,"playerTurn":true,"ready":true,"interruptions":0,"plays":[]},
            "enemies":[
                {"id":"e:1","name":"Cultist","hp":12,"block":0,"damage":11,"hits":1,"powers":[]}
            ],
            "options":[
                {"key":"hand:1","id":"STRIKE","name":"타격","kind":"card","cardType":"Attack","cost":1,"damage":6,"hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true},
                {"key":"hand:2","id":"STRIKE","name":"타격","kind":"card","cardType":"Attack","cost":1,"damage":6,"hits":1,"target":"AnyEnemy","targets":["e:1"],"playable":true},
                {"key":"hand:3","id":"DEFEND","name":"수비","kind":"card","cardType":"Skill","cost":1,"block":5,"target":"Self","targets":[],"playable":true},
                {"key":"END_TURN","kind":"endTurn","name":"턴 종료"}
            ]
        });
        let analysis = analyze(&lethal_frame, false);
        let lethal = analysis.lethal_plan.as_ref().expect("should find 2-card lethal");
        assert!(lethal.is_local_lethal);
        assert_eq!(lethal.steps.len(), 2);
        assert_eq!(lethal.outcome.as_ref().unwrap().expected_kills, 1);
        assert_eq!(lethal.outcome.as_ref().unwrap().expected_damage_taken, 0);
        assert!(analysis.safety_warning.is_none());

        // Non-lethal incoming attack with playable block triggers safety warning
        let mut defend_frame = lethal_frame;
        defend_frame["enemies"][0]["hp"] = json!(40);
        let analysis2 = analyze(&defend_frame, false);
        assert!(analysis2.lethal_plan.is_none());
        assert_eq!(analysis2.min_damage_taken, 6);
        assert!(analysis2.safety_warning.is_some());
    }
}

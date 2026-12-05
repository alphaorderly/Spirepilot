use super::{
    decision::{items, model, name, number, s, tr, upgraded},
    tier_pack::{TierEntry, TierPack},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

// Same minimum offer count as the reward statistics' patch fallback.
pub(super) const MIN_OFFERS: i64 = 100;

pub(super) const GUIDANCE: &str = "\
Use publicData.cardTiers as the sole source of baseline grades. Entries without source are Spire Codex statistical grades; entries with source are user-supplied custom tier packs (subjective reference). Use a grade to break ties between cards serving similar roles. Give less weight to broader samples and base-card proxies. When statistical and custom grades disagree, evaluate which fits the current deck, relics and act in one concise sentence. Never infer a missing grade or double-count grade, score and win statistics. For cardChanged or patchUnverified, disregard older outcomes when evaluating the card's current effect.
If recommending a lower-tier card over a higher one, explain the owned interaction, unmet need or opportunity cost in one concise sentence. Check guide excerpts against the actual deck.
For acquisition compare the gain with skipping when available. For purchases compare the price, keeping the gold and other affordable items. For upgrades compare the marginal effect and energy cost before and after. For removal or transformation compare what the deck loses. Follow the visible selection prompt and abstain when the action is ambiguous. Cards attached to event options are previews. Use the option text to determine their role without assuming they will be gained. Evaluate bundles together.";

pub(super) fn cards(option: &Value) -> impl Iterator<Item = &Value> {
    let direct = (s(option, "kind") == "card").then_some(option);
    direct
        .into_iter()
        .chain(items(option, "cards"))
        .filter(|c| !model(c).is_empty())
}

pub(super) fn row<'a>(table: Option<&'a Value>, card: &Value) -> Option<&'a Value> {
    let rows = items(table?, "rows");
    let matches = |r: &&Value| s(r, "id") == model(card);
    rows.iter()
        .filter(matches)
        .find(|r| (r["upgraded"] == true) == upgraded(card))
        .or_else(|| rows.iter().filter(matches).find(|r| r["upgraded"] != true))
}

pub(super) fn graded(row: Option<&Value>) -> Option<&Value> {
    row.filter(|r| {
        number(r, "offered").unwrap_or(0) >= MIN_OFFERS
            && matches!(s(r, "tier"), "S" | "A" | "B" | "C" | "D" | "F")
    })
}

pub(super) fn tier_row<'a>(table: Option<&'a Value>, card: &Value) -> Option<&'a Value> {
    let matched = row(table, card);
    if upgraded(card) && graded(matched).is_none() {
        let base = items(table?, "rows")
            .iter()
            .find(|r| s(r, "id") == model(card) && r["upgraded"] != true);
        return graded(base).or(matched);
    }
    matched
}

// Only an archive explicitly identifying this game patch can clear a card for fallback.
pub(super) fn changed_cards(log: &Value, version: &str) -> Option<HashSet<String>> {
    if s(log, "game_version").trim_start_matches('v') != version {
        return None;
    }
    let categories = log["categories"].as_array()?;
    let mut ids = HashSet::new();
    for category in categories {
        if category["id"].as_str()? != "cards" {
            continue;
        }
        for field in ["added", "removed", "changed"] {
            let list = match category.get(field) {
                None | Some(Value::Null) => continue,
                Some(v) => v.as_array()?,
            };
            for card in list {
                // Cosmetic edits alone do not invalidate an otherwise usable sample.
                if field == "changed"
                    && card["changes"].as_array().is_some_and(|changes| {
                        !changes.is_empty()
                            && changes.iter().all(|change| {
                                matches!(s(change, "field"), "name" | "image" | "portrait" | "art")
                            })
                    })
                {
                    continue;
                }
                ids.insert(card["id"].as_str()?.to_owned());
            }
        }
    }
    Some(ids)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TierBasis {
    CurrentPatch,
    AcrossPatches,
    CardChanged,
    PatchUnverified,
    InsufficientData,
    Custom,
    CustomUnverified,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardTier {
    pub id: String,
    // Include the card name when the option is an event action or a bundle.
    pub name: Option<String>,
    pub grade: Option<String>,
    pub basis: TierBasis,
    pub scope: String,
    pub offered: Option<i64>,
    pub base_card: bool,
    /// Custom tier pack display name; None means Spire Codex statistical tier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Optional concise note attached to a custom tier entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl CardTier {
    pub(super) fn resolve(
        card: &Value,
        nested: bool,
        exact: Option<&Value>,
        broad: Option<&Value>,
        patch: Option<&str>,
        bracket: &str,
        changed: Option<&HashSet<String>>,
    ) -> Self {
        let (basis, source, scope) = if let Some(row) = graded(exact) {
            (TierBasis::CurrentPatch, Some(row), patch.unwrap_or(bracket))
        } else if let (Some(row), Some(changed)) = (graded(broad), changed) {
            if changed.contains(model(card)) {
                (TierBasis::CardChanged, exact, patch.unwrap_or(bracket))
            } else {
                (TierBasis::AcrossPatches, Some(row), bracket)
            }
        } else if graded(broad).is_some() {
            (TierBasis::PatchUnverified, exact, patch.unwrap_or(bracket))
        } else {
            (TierBasis::InsufficientData, exact, patch.unwrap_or(bracket))
        };
        let grade = match basis {
            TierBasis::CurrentPatch | TierBasis::AcrossPatches => {
                source.map(|r| s(r, "tier").to_owned())
            }
            _ => None,
        };
        Self {
            id: model(card).to_owned(),
            name: nested.then(|| name(card).to_owned()),
            grade,
            basis,
            scope: scope.to_owned(),
            offered: source.and_then(|r| number(r, "offered")),
            base_card: upgraded(card) && source.is_some_and(|r| r["upgraded"] != true),
            source: None,
            note: None,
        }
    }

    pub(super) fn resolve_custom(
        card: &Value,
        nested: bool,
        pack: &TierPack,
        entry: &TierEntry,
        current_version: Option<&str>,
        changed: Option<&HashSet<String>>,
    ) -> Self {
        let pack_tag = pack.normalized_version();
        let cur_tag = current_version
            .map(|v| v.trim().trim_start_matches('v'))
            .filter(|v| !v.is_empty());
        let (basis, grade, scope) = match (pack_tag, cur_tag) {
            (None, _) => (
                TierBasis::Custom,
                Some(entry.grade.clone()),
                pack.author.clone(),
            ),
            (Some(pt), Some(ct)) if pt == ct => (
                TierBasis::CurrentPatch,
                Some(entry.grade.clone()),
                format!("v{pt}"),
            ),
            (Some(pt), Some(ct)) => match changed {
                Some(ids) if ids.contains(model(card)) => (
                    TierBasis::CardChanged,
                    None,
                    format!("v{ct}"),
                ),
                Some(_) => (
                    TierBasis::AcrossPatches,
                    Some(entry.grade.clone()),
                    format!("v{pt}"),
                ),
                None => (
                    TierBasis::CustomUnverified,
                    Some(entry.grade.clone()),
                    format!("v{pt}"),
                ),
            },
            (Some(pt), None) => (
                TierBasis::Custom,
                Some(entry.grade.clone()),
                format!("v{pt}"),
            ),
        };
        Self {
            id: model(card).to_owned(),
            name: nested.then(|| name(card).to_owned()),
            grade,
            basis,
            scope,
            offered: None,
            base_card: false,
            source: Some(pack.name.clone()),
            note: entry.note.clone(),
        }
    }

    pub fn is_custom(&self) -> bool {
        self.source.is_some()
    }

    pub fn source_name(&self) -> &str {
        self.source.as_deref().unwrap_or("Spire Codex")
    }

    pub fn label(&self, en: bool) -> String {
        let tier = match &self.grade {
            Some(grade) => format!("{} {grade}", tr(en, "티어", "Tier")),
            None => tr(en, "평가 보류", "Unrated").into(),
        };
        match &self.name {
            Some(name) => format!("{name} · {tier}"),
            None => tier,
        }
    }

    /// Compact label that includes custom source name when multiple sources are displayed together.
    pub fn compact_source_label(&self, en: bool) -> String {
        if let Some(src) = &self.source {
            let grade = self
                .grade
                .as_deref()
                .unwrap_or_else(|| tr(en, "보류", "Unrated"));
            match &self.name {
                Some(name) => format!("{name} · {src} {grade}"),
                None => format!("{src} {grade}"),
            }
        } else {
            self.label(en)
        }
    }

    pub fn detail(&self, en: bool) -> String {
        let basis = self.basis_summary(en);
        let mut out = format!("{} · {} · {basis}", self.label(en), self.source_name());
        if let Some(note) = &self.note {
            if !note.is_empty() {
                out.push_str(" · ");
                out.push_str(note);
            }
        }
        out
    }

    pub fn basis_summary(&self, en: bool) -> String {
        let basis = match self.basis {
            TierBasis::CurrentPatch => tr(en, "현재 패치", "Current patch"),
            TierBasis::AcrossPatches if self.is_custom() => {
                tr(en, "이전 패치 유효", "Unchanged since pack patch")
            }
            TierBasis::AcrossPatches => tr(en, "여러 패치 합산", "Across patches"),
            TierBasis::CardChanged if self.is_custom() => {
                tr(en, "패치 변경 후 재평가 필요", "Card changed since pack patch")
            }
            TierBasis::CardChanged => tr(
                en,
                "패치 변경 후 표본 부족",
                "Too few offers since the card changed",
            ),
            TierBasis::PatchUnverified => {
                tr(en, "패치 변경 이력 미확인", "Patch changes unverified")
            }
            TierBasis::InsufficientData => tr(en, "티어 자료 부족", "Insufficient tier data"),
            TierBasis::Custom => tr(en, "커스텀 티어", "Custom tier"),
            TierBasis::CustomUnverified => {
                tr(en, "이전 패치 · 변경 미확인", "Older patch · Unverified")
            }
        };
        let mut parts = vec![basis.to_owned()];
        if !self.scope.is_empty() {
            parts.push(self.scope.clone());
        }
        if let Some(n) = self.offered {
            parts.push(if en {
                format!("{n} offers")
            } else {
                format!("제시 {n}회")
            });
        }
        if self.base_card {
            parts.push(tr(en, "미강화 카드 기준", "Base card").into());
        }
        parts.join(" · ")
    }
}

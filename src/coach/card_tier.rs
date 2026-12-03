use super::decision::{items, model, name, number, s, tr, upgraded};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

// Same minimum offer count as the reward statistics' patch fallback.
pub(super) const MIN_OFFERS: i64 = 100;

pub(super) const GUIDANCE: &str = "\
Use publicData.cardTiers as the sole source of baseline grades. Use a grade to break ties between cards serving similar roles. Give less weight to broader samples and base-card proxies. Never infer a missing grade or double-count grade, score and win statistics. For cardChanged or patchUnverified, disregard older outcomes when evaluating the card's current effect.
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
            for card in category[field].as_array()? {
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
        }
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

    pub fn detail(&self, en: bool) -> String {
        let basis = self.basis_summary(en);
        format!("{} · Spire Codex · {basis}", self.label(en))
    }

    pub fn basis_summary(&self, en: bool) -> String {
        let basis = match self.basis {
            TierBasis::CurrentPatch => tr(en, "현재 패치", "Current patch"),
            TierBasis::AcrossPatches => tr(en, "여러 패치 합산", "Across patches"),
            TierBasis::CardChanged => tr(
                en,
                "패치 변경 후 표본 부족",
                "Too few offers since the card changed",
            ),
            TierBasis::PatchUnverified => {
                tr(en, "패치 변경 이력 미확인", "Patch changes unverified")
            }
            TierBasis::InsufficientData => tr(en, "티어 자료 부족", "Insufficient tier data"),
        };
        let mut parts = vec![basis.to_owned(), self.scope.clone()];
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

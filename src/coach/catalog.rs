use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Single source of truth for the bundled `assets/cards.json` snapshot.
/// Parsed once and shared by `decision` and `tier_pack`.
pub(crate) fn all_cards() -> &'static [Value] {
    static CARDS: OnceLock<Vec<Value>> = OnceLock::new();
    CARDS.get_or_init(|| {
        serde_json::from_str(include_str!("../../assets/cards.json"))
            .expect("valid bundled card catalog")
    })
}

pub(crate) fn card_by_id(id: &str) -> Option<&'static Value> {
    static BY_ID: OnceLock<HashMap<&'static str, &'static Value>> = OnceLock::new();
    BY_ID
        .get_or_init(|| {
            all_cards()
                .iter()
                .filter_map(|v| v["id"].as_str().map(|k| (k, v)))
                .collect()
        })
        .get(id)
        .copied()
}

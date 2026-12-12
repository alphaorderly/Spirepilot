use super::{
    decision::{items, s},
    settings::atomic_write,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const TIER_PACKS_DIR: &str = "tier-packs";
const MAX_NOTE_CHARS: usize = 160;
const MAX_PACK_BYTES: usize = 512 * 1024;

fn default_schema_version() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TierEntry {
    pub grade: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TierPack {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub game_version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub codex_share_id: String,
    /// Map of uppercase character key (e.g. "IRONCLAD", "COLORLESS", "ALL") -> card model ID -> entry.
    #[serde(default)]
    pub characters: BTreeMap<String, BTreeMap<String, TierEntry>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TierPackSummary {
    pub id: String,
    pub name: String,
    pub author: String,
    pub source_url: String,
    pub game_version: String,
    pub updated_at: String,
    pub codex_share_id: String,
    pub card_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportReport {
    pub matched: usize,
    pub unmatched: Vec<String>,
}

impl TierPack {
    pub fn summary(&self) -> TierPackSummary {
        TierPackSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            author: self.author.clone(),
            source_url: self.source_url.clone(),
            game_version: self.game_version.clone(),
            updated_at: self.updated_at.clone(),
            codex_share_id: self.codex_share_id.clone(),
            card_count: self.card_count(),
        }
    }

    pub fn card_count(&self) -> usize {
        self.characters.values().map(BTreeMap::len).sum()
    }

    pub fn lookup(&self, character: &str, card_id: &str) -> Option<&TierEntry> {
        let card_upper = card_id.trim().to_ascii_uppercase();
        if card_upper.is_empty() {
            return None;
        }
        let char_upper = character.trim().to_ascii_uppercase();
        if !char_upper.is_empty() {
            if let Some(entry) = self
                .characters
                .get(&char_upper)
                .and_then(|map| map.get(&card_upper))
            {
                return Some(entry);
            }
        }
        for fallback in ["ALL", "COLORLESS", "EVENT", "ANCIENT"] {
            if let Some(entry) = self
                .characters
                .get(fallback)
                .and_then(|map| map.get(&card_upper))
            {
                return Some(entry);
            }
        }
        self.characters
            .values()
            .find_map(|map| map.get(&card_upper))
    }

    pub fn normalized_version(&self) -> Option<&str> {
        let tag = self.game_version.trim().trim_start_matches('v');
        (!tag.is_empty()).then_some(tag)
    }
}

struct CardIndex {
    /// Model ID (uppercase) -> character key (uppercase, e.g. IRONCLAD, COLORLESS).
    by_id: HashMap<String, String>,
    /// Normalized English name -> (model ID, character key).
    by_name: HashMap<String, (String, String)>,
}

fn normalize_key(text: &str) -> String {
    text.trim()
        .trim_end_matches('+')
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn catalog() -> &'static CardIndex {
    static INDEX: OnceLock<CardIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut by_id = HashMap::new();
        let mut by_name = HashMap::new();
        for card in super::catalog::all_cards() {
            let id = s(card, "id").trim().to_ascii_uppercase();
            if id.is_empty() {
                continue;
            }
            let color = s(card, "color").trim().to_ascii_uppercase();
            let char_key = if color.is_empty() {
                "ALL".to_owned()
            } else {
                color
            };
            by_id.insert(id.clone(), char_key.clone());
            let name = s(card, "name");
            let norm = normalize_key(name);
            if !norm.is_empty() {
                by_name
                    .entry(norm)
                    .or_insert_with(|| (id.clone(), char_key.clone()));
            }
            let norm_id = normalize_key(&id);
            if !norm_id.is_empty() {
                by_name.entry(norm_id).or_insert((id, char_key));
            }
        }
        CardIndex { by_id, by_name }
    })
}

fn resolve_card(raw: &str) -> Option<(String, String)> {
    let trimmed = raw
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\'' | '`' | '[' | ']'));
    if trimmed.is_empty() {
        return None;
    }
    let idx = catalog();
    let stripped = trimmed
        .rsplit(':')
        .next()
        .unwrap_or(trimmed)
        .rsplit('.')
        .next()
        .unwrap_or(trimmed)
        .trim()
        .trim_end_matches('+');
    let upper = stripped.to_ascii_uppercase();
    if let Some(color) = idx.by_id.get(&upper) {
        return Some((upper, color.clone()));
    }
    let norm = normalize_key(stripped);
    if let Some(found) = idx.by_name.get(&norm) {
        return Some(found.clone());
    }
    None
}

fn normalize_grade(raw: &str) -> Option<String> {
    let cleaned = raw
        .trim()
        .trim_start_matches("tier")
        .trim_start_matches("Tier")
        .trim_start_matches("TIER")
        .trim_start_matches("티어")
        .trim();
    if cleaned.is_empty() || cleaned.chars().count() > 6 {
        return None;
    }
    let upper = cleaned.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "S+" | "S"
            | "S-"
            | "A+"
            | "A"
            | "A-"
            | "B+"
            | "B"
            | "B-"
            | "C+"
            | "C"
            | "C-"
            | "D+"
            | "D"
            | "D-"
            | "F"
    ) {
        return Some(upper);
    }
    if upper
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-')
    {
        return Some(upper);
    }
    None
}

fn clean_note(raw: Option<&str>) -> Option<String> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    let compact: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() {
        return None;
    }
    let mut out: String = compact.chars().take(MAX_NOTE_CHARS).collect();
    if compact.chars().count() > MAX_NOTE_CHARS {
        out.push('…');
    }
    Some(out)
}

pub fn safe_pack_id(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 64 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "custom-pack".into()
    } else {
        trimmed
    }
}

pub fn extract_codex_share_id(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if trimmed.contains("://") || trimmed.contains('/') {
        let without_query = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
        without_query.rsplit('/').next().unwrap_or("")
    } else {
        trimmed
    };
    if !candidate.is_empty()
        && candidate.len() <= 80
        && candidate
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        Some(candidate.to_owned())
    } else {
        None
    }
}

fn insert_entry(
    characters: &mut BTreeMap<String, BTreeMap<String, TierEntry>>,
    explicit_char: Option<&str>,
    raw_card: &str,
    grade: String,
    note: Option<String>,
    report: &mut ImportReport,
) {
    if let Some((card_id, catalog_char)) = resolve_card(raw_card) {
        let bucket = explicit_char
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(|c| c.to_ascii_uppercase())
            .unwrap_or(catalog_char);
        characters
            .entry(bucket)
            .or_default()
            .insert(card_id, TierEntry { grade, note });
        report.matched += 1;
    } else {
        let label = raw_card.trim();
        if !label.is_empty() && report.unmatched.len() < 40 {
            report.unmatched.push(label.to_owned());
        }
    }
}

fn parse_entry_value(v: &Value) -> Option<(String, Option<String>)> {
    if let Some(g) = v.as_str().and_then(normalize_grade) {
        return Some((g, None));
    }
    if let Some(obj) = v.as_object() {
        let g = obj
            .get("grade")
            .or_else(|| obj.get("tier"))
            .and_then(Value::as_str)
            .and_then(normalize_grade)?;
        let note = clean_note(
            obj.get("note")
                .or_else(|| obj.get("comment"))
                .and_then(Value::as_str),
        );
        return Some((g, note));
    }
    None
}

/// Parse a Spire Codex `GET /api/tierlists/shared/{share_id}` response into a local `TierPack`.
pub fn parse_codex_shared_tierlist(
    share_id: &str,
    payload: &Value,
) -> Result<(TierPack, ImportReport), String> {
    let entity_type = s(payload, "entity_type");
    if !entity_type.is_empty() && !entity_type.eq_ignore_ascii_case("cards") {
        return Err(format!(
            "Only card tier lists are supported (found '{entity_type}')"
        ));
    }
    let tiers = items(payload, "tiers");
    if tiers.is_empty() {
        return Err("Shared tier list contains no tier rows".into());
    }
    let comments = payload["comments"].as_object();
    let mut characters = BTreeMap::new();
    let mut report = ImportReport {
        matched: 0,
        unmatched: Vec::new(),
    };
    for tier in tiers {
        let label = s(tier, "label");
        let id_label = s(tier, "id");
        let Some(grade) = normalize_grade(label).or_else(|| normalize_grade(id_label)) else {
            continue;
        };
        for item in items(tier, "items") {
            let Some(raw_card) = item.as_str() else {
                continue;
            };
            let note = comments
                .and_then(|map| map.get(raw_card))
                .and_then(Value::as_str)
                .and_then(|c| clean_note(Some(c)));
            insert_entry(
                &mut characters,
                None,
                raw_card,
                grade.clone(),
                note,
                &mut report,
            );
        }
    }
    if report.matched == 0 {
        return Err("No known cards were matched in the shared tier list".into());
    }
    let title = s(payload, "title").trim();
    let name = if title.is_empty() {
        format!("Spire Codex ({share_id})")
    } else {
        title.to_owned()
    };
    let author = ["author", "username", "owner"]
        .iter()
        .map(|k| s(payload, k).trim())
        .find(|v| !v.is_empty())
        .unwrap_or("")
        .to_owned();
    let updated_at = ["updated_at", "updatedAt", "created_at"]
        .iter()
        .map(|k| s(payload, k).trim())
        .find(|v| !v.is_empty())
        .unwrap_or("")
        .chars()
        .take(10)
        .collect();
    let game_version = ["game_version", "gameVersion", "version"]
        .iter()
        .map(|k| s(payload, k).trim())
        .find(|v| !v.is_empty())
        .unwrap_or("")
        .to_owned();
    let pack = TierPack {
        schema_version: 1,
        id: safe_pack_id(&format!("codex-{share_id}")),
        name,
        author,
        source_url: format!("https://spire-codex.com/tier-lists/shared/{share_id}"),
        game_version,
        updated_at,
        codex_share_id: share_id.to_owned(),
        characters,
    };
    Ok((pack, report))
}

fn parse_json_pack(
    value: &Value,
    name_hint: &str,
    author_hint: &str,
    version_hint: &str,
) -> Result<(TierPack, ImportReport), String> {
    let Some(obj) = value.as_object() else {
        return Err("Tier pack JSON must be an object".into());
    };
    // Recognize Spire Codex TierList JSON directly when pasted.
    if obj.get("tiers").is_some_and(Value::is_array) {
        let fallback_id = safe_pack_id(
            obj.get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(name_hint),
        );
        let (mut pack, report) = parse_codex_shared_tierlist(&fallback_id, value)?;
        pack.codex_share_id.clear();
        pack.source_url = s(value, "sourceUrl").trim().to_owned();
        if !name_hint.trim().is_empty() && s(value, "title").trim().is_empty() {
            pack.name = name_hint.trim().to_owned();
        }
        if !author_hint.trim().is_empty() && pack.author.is_empty() {
            pack.author = author_hint.trim().to_owned();
        }
        if !version_hint.trim().is_empty() && pack.game_version.is_empty() {
            pack.game_version = version_hint.trim().to_owned();
        }
        pack.id = safe_pack_id(
            obj.get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&pack.name),
        );
        return Ok((pack, report));
    }

    let mut characters = BTreeMap::new();
    let mut report = ImportReport {
        matched: 0,
        unmatched: Vec::new(),
    };

    if let Some(chars) = obj.get("characters").and_then(Value::as_object) {
        for (char_key, cards) in chars {
            let Some(card_map) = cards.as_object() else {
                continue;
            };
            for (raw_card, entry_val) in card_map {
                if let Some((grade, note)) = parse_entry_value(entry_val) {
                    insert_entry(
                        &mut characters,
                        Some(char_key),
                        raw_card,
                        grade,
                        note,
                        &mut report,
                    );
                }
            }
        }
    }

    if let Some(cards) = obj.get("cards").and_then(Value::as_object) {
        for (raw_card, entry_val) in cards {
            if let Some((grade, note)) = parse_entry_value(entry_val) {
                insert_entry(&mut characters, None, raw_card, grade, note, &mut report);
            }
        }
    }

    // Flat map shorthand: { "Ashen Strike": "S", "Body Slam": { "grade": "B", "note": "..." } }
    if report.matched == 0 && obj.get("characters").is_none() && obj.get("cards").is_none() {
        for (raw_card, entry_val) in obj {
            if matches!(
                raw_card.as_str(),
                "schemaVersion"
                    | "id"
                    | "name"
                    | "author"
                    | "sourceUrl"
                    | "gameVersion"
                    | "updatedAt"
                    | "codexShareId"
            ) {
                continue;
            }
            if let Some((grade, note)) = parse_entry_value(entry_val) {
                insert_entry(&mut characters, None, raw_card, grade, note, &mut report);
            }
        }
    }

    if report.matched == 0 {
        return Err("No known cards were matched in the JSON".into());
    }

    let name = s(value, "name").trim().to_owned();
    let name = if !name.is_empty() {
        name
    } else if !name_hint.trim().is_empty() {
        name_hint.trim().to_owned()
    } else {
        "Custom Tier Pack".into()
    };
    let id = safe_pack_id(
        obj.get("id")
            .and_then(Value::as_str)
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(&name),
    );
    let author = {
        let v = s(value, "author").trim();
        if !v.is_empty() {
            v.to_owned()
        } else {
            author_hint.trim().to_owned()
        }
    };
    let game_version = {
        let v = s(value, "gameVersion").trim();
        let alt = s(value, "game_version").trim();
        if !v.is_empty() {
            v.to_owned()
        } else if !alt.is_empty() {
            alt.to_owned()
        } else {
            version_hint.trim().to_owned()
        }
    };

    Ok((
        TierPack {
            schema_version: 1,
            id,
            name,
            author,
            source_url: s(value, "sourceUrl").trim().to_owned(),
            game_version,
            updated_at: s(value, "updatedAt").trim().to_owned(),
            codex_share_id: s(value, "codexShareId").trim().to_owned(),
            characters,
        },
        report,
    ))
}

fn parse_character_heading(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let inner = if let Some(rest) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        rest.trim()
    } else {
        trimmed.strip_prefix('#')?.trim_start_matches('#').trim()
    };
    let upper = inner.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "IRONCLAD" | "SILENT" | "DEFECT" | "REGENT" | "NECROBINDER" | "FOOL" | "COLORLESS" | "ALL"
    ) {
        Some(upper)
    } else {
        None
    }
}

fn parse_text_pack(
    raw: &str,
    name_hint: &str,
    author_hint: &str,
    version_hint: &str,
) -> Result<(TierPack, ImportReport), String> {
    let mut characters = BTreeMap::new();
    let mut report = ImportReport {
        matched: 0,
        unmatched: Vec::new(),
    };
    let mut current_char: Option<String> = None;

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if let Some(ch) = parse_character_heading(line) {
            current_char = Some(ch);
            continue;
        }
        // Format 1: "S: Ashen Strike, Battle Trance, Burning Pact" or "S | Bash, Anger"
        if let Some((lhs, rhs)) = line.split_once(':').or_else(|| line.split_once('|')) {
            if let Some(grade) = normalize_grade(lhs) {
                for item in rhs.split([',', ';']) {
                    let (card_part, note_part) = item
                        .split_once(" - ")
                        .map(|(c, n)| (c, Some(n)))
                        .unwrap_or((item, None));
                    if !card_part.trim().is_empty() {
                        insert_entry(
                            &mut characters,
                            current_char.as_deref(),
                            card_part,
                            grade.clone(),
                            clean_note(note_part),
                            &mut report,
                        );
                    }
                }
                continue;
            }
            // Format 2: "Ashen Strike: S - great exhaust scaling"
            let (grade_part, note_part) = rhs
                .split_once(" - ")
                .or_else(|| rhs.split_once(','))
                .map(|(g, n)| (g, Some(n)))
                .unwrap_or((rhs, None));
            if let Some(grade) = normalize_grade(grade_part) {
                insert_entry(
                    &mut characters,
                    current_char.as_deref(),
                    lhs,
                    grade,
                    clean_note(note_part),
                    &mut report,
                );
                continue;
            }
        }
        // Format 3: TSV or CSV "Ashen Strike\tS\tnote" or "Ashen Strike, S, note"
        let parts: Vec<&str> = if line.contains('\t') {
            line.split('\t').collect()
        } else if line.contains(',') {
            line.splitn(3, ',').collect()
        } else {
            Vec::new()
        };
        if parts.len() >= 2 {
            if let Some(grade) = normalize_grade(parts[1]) {
                insert_entry(
                    &mut characters,
                    current_char.as_deref(),
                    parts[0],
                    grade,
                    clean_note(parts.get(2).copied()),
                    &mut report,
                );
                continue;
            }
            if let Some(grade) = normalize_grade(parts[0]) {
                for item in &parts[1..] {
                    if !item.trim().is_empty() {
                        insert_entry(
                            &mut characters,
                            current_char.as_deref(),
                            item,
                            grade.clone(),
                            None,
                            &mut report,
                        );
                    }
                }
            }
        }
    }

    if report.matched == 0 {
        return Err(
            "No known cards were matched. Use 'S: Ashen Strike, Battle Trance' or JSON format."
                .into(),
        );
    }
    let name = if name_hint.trim().is_empty() {
        "Custom Tier Pack".to_owned()
    } else {
        name_hint.trim().to_owned()
    };
    let pack = TierPack {
        schema_version: 1,
        id: safe_pack_id(&name),
        name,
        author: author_hint.trim().to_owned(),
        source_url: String::new(),
        game_version: version_hint.trim().to_owned(),
        updated_at: String::new(),
        codex_share_id: String::new(),
        characters,
    };
    Ok((pack, report))
}

pub fn parse_pack_input(
    raw: &str,
    name_hint: &str,
    author_hint: &str,
    version_hint: &str,
) -> Result<(TierPack, ImportReport), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Tier list input is empty".into());
    }
    if trimmed.len() > MAX_PACK_BYTES {
        return Err("Tier pack input is too large".into());
    }
    if trimmed.starts_with('{') {
        let value: Value =
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid JSON: {e}"))?;
        parse_json_pack(&value, name_hint, author_hint, version_hint)
    } else {
        parse_text_pack(trimmed, name_hint, author_hint, version_hint)
    }
}

pub fn packs_dir(app_dir: &Path) -> PathBuf {
    app_dir.join(TIER_PACKS_DIR)
}

pub fn save_pack(app_dir: &Path, pack: &TierPack) -> Result<(), String> {
    let id = safe_pack_id(&pack.id);
    if id != pack.id {
        return Err("Invalid tier pack ID".into());
    }
    let bytes = serde_json::to_vec_pretty(pack).map_err(|e| e.to_string())?;
    atomic_write(&packs_dir(app_dir).join(format!("{id}.json")), &bytes)
}

pub fn load_pack(app_dir: &Path, id: &str) -> Result<Option<TierPack>, String> {
    let trimmed = id.trim();
    if trimmed.is_empty() || safe_pack_id(trimmed) != trimmed {
        return Ok(None);
    }
    let path = packs_dir(app_dir).join(format!("{trimmed}.json"));
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > MAX_PACK_BYTES as u64 {
            return Err(format!(
                "{}: file exceeds max tier pack size",
                path.display()
            ));
        }
    }
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn delete_pack(app_dir: &Path, id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed.is_empty() || safe_pack_id(trimmed) != trimmed {
        return Err("Invalid tier pack ID".into());
    }
    let path = packs_dir(app_dir).join(format!("{trimmed}.json"));
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn list_packs(app_dir: &Path) -> Vec<TierPackSummary> {
    let dir = packs_dir(app_dir);
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_PACK_BYTES as u64) {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(pack) = serde_json::from_slice::<TierPack>(&bytes) else {
            continue;
        };
        out.push(pack.summary());
    }
    out.sort_by_cached_key(|pack| pack.name.to_lowercase());
    out
}

pub fn sample_template(en: bool) -> &'static str {
    if en {
        "[IRONCLAD]\nS: Battle Trance, Burning Pact, Ashen Strike - core exhaust scaling\nA: Armaments, Bloodletting\nB: Body Slam - block synergy\n"
    } else {
        "[IRONCLAD]\nS: Battle Trance, Burning Pact, Ashen Strike - 소멸 덱 핵심\nA: Armaments, Bloodletting\nB: Body Slam - 방어도 덱 전용\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_text_with_notes_and_normalizes_card_names() {
        let raw = "\
[IRONCLAD]
S: Battle Trance, Ashen Strike+ - strong exhaust payoff
A: Burning Pact, Unknown Fake Card
Body Slam: B - block decks
";
        let (pack, report) =
            parse_pack_input(raw, "My Ironclad Pack", "Player", "v0.114.0").unwrap();
        assert_eq!(pack.id, "my-ironclad-pack");
        assert_eq!(pack.game_version, "v0.114.0");
        assert_eq!(report.matched, 4);
        assert_eq!(report.unmatched, vec!["Unknown Fake Card"]);
        assert_eq!(
            pack.lookup("IRONCLAD", "ASHEN_STRIKE"),
            Some(&TierEntry {
                grade: "S".into(),
                note: Some("strong exhaust payoff".into()),
            })
        );
        assert_eq!(
            pack.lookup("IRONCLAD", "BODY_SLAM"),
            Some(&TierEntry {
                grade: "B".into(),
                note: Some("block decks".into()),
            })
        );
    }

    #[test]
    fn parses_standard_and_flat_json_and_persists_to_disk() {
        let raw = json!({
            "name": "Personal Reference",
            "author": "Tester",
            "gameVersion": "v0.114.0",
            "cards": {
                "Ashen Strike": { "grade": "S", "note": "Exhaust core" },
                "BODY_SLAM": "B"
            }
        })
        .to_string();
        let (pack, report) = parse_pack_input(&raw, "", "", "").unwrap();
        assert_eq!(report.matched, 2);
        assert!(report.unmatched.is_empty());
        assert_eq!(pack.lookup("IRONCLAD", "ASHEN_STRIKE").unwrap().grade, "S");

        let dir = tempfile::tempdir().unwrap();
        save_pack(dir.path(), &pack).unwrap();
        let listed = list_packs(dir.path());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].card_count, 2);
        let reloaded = load_pack(dir.path(), &pack.id).unwrap().unwrap();
        assert_eq!(reloaded, pack);
        delete_pack(dir.path(), &pack.id).unwrap();
        assert!(list_packs(dir.path()).is_empty());
    }

    #[test]
    fn parses_spire_codex_shared_tierlist_and_extracts_share_id() {
        assert_eq!(
            extract_codex_share_id("https://spire-codex.com/tier-lists/shared/abc_123/").as_deref(),
            Some("abc_123")
        );
        assert_eq!(extract_codex_share_id("xyz-99").as_deref(), Some("xyz-99"));

        let payload = json!({
            "title": "A10 Ironclad Picks",
            "entity_type": "cards",
            "username": "TopPlayer",
            "updated_at": "2026-12-03T12:00:00Z",
            "tiers": [
                { "id": "s", "label": "S", "color": "#ffd700", "items": ["ASHEN_STRIKE", "BATTLE_TRANCE"] },
                { "id": "b", "label": "B", "color": "#4da6ff", "items": ["BODY_SLAM"] }
            ],
            "comments": {
                "ASHEN_STRIKE": "Great in exhaust decks"
            }
        });
        let (pack, report) = parse_codex_shared_tierlist("abc_123", &payload).unwrap();
        assert_eq!(pack.codex_share_id, "abc_123");
        assert_eq!(pack.name, "A10 Ironclad Picks");
        assert_eq!(pack.author, "TopPlayer");
        assert_eq!(pack.updated_at, "2026-12-03");
        assert_eq!(report.matched, 3);
        assert_eq!(
            pack.lookup("IRONCLAD", "ASHEN_STRIKE")
                .unwrap()
                .note
                .as_deref(),
            Some("Great in exhaust decks")
        );
    }
}

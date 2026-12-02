"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { randomUUID } = require("node:crypto");

// The game prints up to four icons, and a number before one icon above that.
const icon = (count, symbol) => {
  const n = Number(count);
  return n >= 1 && n <= 4 ? symbol.repeat(n) : n + symbol;
};
const icons = text => typeof text === "string"
  ? text.replace(/\[energy:(\d+)\]/g, (_, n) => icon(n, "[E]")).replace(/\[star:(\d+)\]/g, (_, n) => icon(n, "[STAR]"))
  : text;
const costText = (cost, isX) => isX ? "X" : cost == null ? null : cost < 0 ? "" : String(cost);

// Codex lists card keywords apart from the text. The card prints these before it and Exhaust and Eternal after it.
const LEADING = ["UNPLAYABLE", "INNATE", "ETHEREAL", "RETAIN", "SLY"];
const TRAILING = ["EXHAUST", "ETERNAL"];
const UPGRADE_KEYWORDS = { add_innate: ["INNATE", true], add_retain: ["RETAIN", true],
  remove_exhaust: ["EXHAUST", false], remove_ethereal: ["ETHEREAL", false] };

function printed(text, keywords, names) {
  const line = id => keywords.has(id) && names[id] ? [`[gold]${names[id]}[/gold].`] : [];
  return [...LEADING.flatMap(line), ...(text ? [text] : []), ...TRAILING.flatMap(line)].join("\n");
}

// Hover-tip terms are the gold-marked names in the printed text, mapped to their power or keyword id.
function termIndex(powers, keywords) {
  const index = new Map();
  for (const entry of [...powers, ...keywords]) if (entry?.name && entry.id) index.set(entry.name, entry.id);
  return text => {
    const found = [];
    for (const [, name] of (text ?? "").matchAll(/\[gold\]([^[]+)\[\/gold\]/g)) {
      const id = index.get(name.trim()) ?? name.trim();
      if (!found.includes(id)) found.push(id);
    }
    return found.length ? found : undefined;
  };
}

function mapCard(card, terms, keywordNames, name = card.name) {
  const keywords = new Set((card.keywords_key ?? []).map(k => k.toUpperCase()));
  const description = printed(icons(card.description), keywords, keywordNames);
  const cost = costText(card.cost, card.is_x_cost);
  const record = {
    id: card.id, name, color: card.color, rarity: card.rarity_key, type: card.type_key, cost, description,
    upgrades: 0, isTarot: (card.tags ?? []).includes("Tarot")
  };
  if (card.upgrade) {
    const upgradedKeywords = new Set(keywords);
    for (const [change, [id, add]] of Object.entries(UPGRADE_KEYWORDS)) {
      if (card.upgrade[change]) add ? upgradedKeywords.add(id) : upgradedKeywords.delete(id);
    }
    const upgraded = printed(icons(card.upgrade_description ?? card.description), upgradedKeywords, keywordNames);
    record.upgrade = { name: name + "+", cost: "cost" in card.upgrade ? costText(card.upgrade.cost, card.is_x_cost) : cost,
      description: upgraded, upgradePreview: upgraded, keywords: terms(upgraded), upgrades: 1 };
  }
  if (card.is_x_star_cost) record.starCost = "X";
  else if (card.star_cost != null) record.starCost = String(card.star_cost);
  if (card.multiplayer_only) record.multiplayerOnly = true;
  if (card.block) record.gainsBlock = true;
  const tips = terms(description);
  if (tips) record.keywords = tips;
  return record;
}

// A customizable card is offered as one record per rider, named <CARD>-<Rider> like the game's variants.
function cardVariants(card, terms, keywordNames, name) {
  const variants = [];
  for (const variant of Object.values(card.type_variants ?? {})) {
    for (const rider of variant.riders ?? []) {
      // Rider text arrives on one line with number colours; the card prints one sentence per line.
      const riderText = rider.description?.replace(/\[\/?blue\]/g, "").replace(/\. (?=\S)/g, ".\n");
      const description = icons([variant.description, riderText].filter(Boolean).join("\n"));
      const suffix = rider.id.charAt(0) + rider.id.slice(1).toLowerCase();
      variants.push({ ...mapCard({ ...card, description, upgrade_description: null }, terms, keywordNames, name),
        id: card.id + "-" + suffix, type: variant.type, tinkerTimeRider: 1 });
    }
  }
  return variants;
}

async function main() {
  const channel = process.argv.includes("--release") ? "" : "&channel=beta";
  async function table(name) {
    const response = await fetch(`https://spire-codex.com/api/${name}?lang=eng${channel}`, {
      signal: AbortSignal.timeout(20000)
    });
    if (!response.ok) throw Error(`Spire Codex ${name}: HTTP ${response.status}`);
    const rows = await response.json();
    if (!Array.isArray(rows) || !rows.length) throw Error(`Empty Spire Codex table: ${name}`);
    return rows;
  }
  const [source, keywords, powers] = await Promise.all(["cards", "keywords", "powers"].map(table));
  const terms = termIndex(powers, keywords);
  const names = Object.fromEntries(keywords.map(k => [k.id, k.name]));
  const cards = source.flatMap(c => [mapCard(c, terms, names), ...cardVariants(c, terms, names, c.name)]);
  if (cards.some(c => !c.id || !c.name) || new Set(cards.map(c => c.id)).size !== cards.length) {
    throw Error("Invalid or duplicate card ID in the public catalog");
  }
  const dest = path.join(__dirname, "../assets/cards.json");
  const temp = dest + "." + randomUUID() + ".tmp";
  try {
    fs.writeFileSync(temp, JSON.stringify(cards.sort((a, b) => a.id.localeCompare(b.id))));
    fs.renameSync(temp, dest);
  } finally {
    fs.rmSync(temp, { force: true });
  }
  console.log(`Updated ${cards.length} cards`);
}
main().catch(error => { console.error(error.message); process.exitCode = 1; });

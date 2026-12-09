using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using Godot;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Context;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Creatures;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.Relics;
using MegaCrit.Sts2.Core.Helpers;
using MegaCrit.Sts2.Core.HoverTips;
using MegaCrit.Sts2.Core.Localization.DynamicVars;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Models.Powers;
using MegaCrit.Sts2.Core.Platform;
using MegaCrit.Sts2.Core.Runs;
using MegaCrit.Sts2.Core.Saves;

namespace SpireVisorBridge;

// Methods in Readers/ are the only part coupled to a particular game API. The wire IDs are version-independent.
internal static class RunReader {
    private static readonly FieldInfo? StartTime = typeof(RunManager).GetField("_startTime", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly MethodInfo? UpgradeWithFlag =
        typeof(CardModel).GetMethod("UpgradeInternal", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic, null, new[] { typeof(bool) }, null);
    private static readonly MethodInfo? UpgradeNoArgs =
        typeof(CardModel).GetMethod("UpgradeInternal", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic, null, Type.EmptyTypes, null);
    private sealed class CachedCard {
        public int Level;
        public EnchantmentModel? Enchantment;
        public int Amount;
        public bool Preview;
        public Fields? Row;
    }
    private static readonly ConditionalWeakTable<CardModel, CachedCard> deckCache = new();

    public static bool Current(out RunState state, out Player player) {
        state = RunManager.Instance?.DebugOnlyGetState()!;
        player = state == null ? null! : LocalContext.GetMe(state.Players)!;
        return state != null && player != null;
    }

    public static Fields Read(RunState state, Player player, bool atRest) {
        var creature = player.Creature;
        var combat = CombatManager.Instance.IsInProgress ? player.PlayerCombatState : null;
        var run = new Fields { ["character"] = player.Character.Id.Entry, ["playerId"] = player.NetId.ToString(),
            ["players"] = state.Players.Count, ["floor"] = state.TotalFloor, ["act"] = state.CurrentActIndex + 1,
            ["hp"] = creature.CurrentHp, ["maxHp"] = creature.MaxHp, ["gold"] = player.Gold, ["block"] = creature.Block,
            ["energy"] = combat?.Energy ?? 0, ["maxEnergy"] = player.MaxEnergy, ["stars"] = combat?.Stars ?? 0,
            ["potionCapacity"] = player.PotionSlots.Count, ["ascension"] = state.AscensionLevel,
            ["seed"] = state.Rng.StringSeed, ["powers"] = Powers(creature), ["turn"] = combat?.TurnNumber ?? 0,
            ["deck"] = player.Deck.Cards.Select(c => DeckCard(c, atRest)).ToArray(),
            ["relics"] = player.Relics.Select(Relic).ToArray(),
            ["potions"] = player.PotionSlots
                .Select((p, idx) => p == null ? null : Potion(p, idx))
                .Where(p => p != null)
                .ToArray() };
        if (StartTime?.GetValue(RunManager.Instance) is long started) run["startTime"] = started;
        var saves = SaveManager.Instance;
        if (saves != null && saves.IsProfileInitialized) {
            run["profile"] = saves.CurrentProfileId;
            var scoped = saves.GetProfileScopedPath("saves/" + (state.Players.Count == 1 ? "current_run.save" : "current_run_mp.save"));
            if (scoped.StartsWith("user://", StringComparison.Ordinal))
                run["savePath"] = ProjectSettings.GlobalizePath(scoped);
            else if (Path.IsPathRooted(scoped)) run["savePath"] = scoped;
        }
        if (combat != null) {
            run["drawCount"] = combat.DrawPile.Cards.Count;
            run["drawPile"] = PileSummary(combat.DrawPile.Cards);
            run["discardPile"] = combat.DiscardPile.Cards.Select(c => Card(c, PileType.Discard)).ToArray();
            run["exhaustPile"] = combat.ExhaustPile.Cards.Select(c => Card(c, PileType.Exhaust)).ToArray();
            if (combat.PlayPile is { Cards.Count: > 0 } playPile)
                run["playPile"] = playPile.Cards.Select(c => Card(c, PileType.Play)).ToArray();
        }
        return run;
    }

    private static Fields[] PileSummary(IReadOnlyList<CardModel> cards) => cards
        .GroupBy(c => {
            int cost = c.EnergyCost.CostsX ? -2 : c.EnergyCost.GetWithModifiers(CostModifiers.All);
            int star = c.HasStarCostX ? -2 : Math.Max(0, c.GetStarCostWithModifiers());
            return (c.Id.Entry, c.Title, Type: c.Type.ToString(), c.CurrentUpgradeLevel, cost, c.EnergyCost.CostsX, star, c.HasStarCostX);
        })
        .OrderBy(g => g.Key.Type, StringComparer.Ordinal)
        .ThenBy(g => g.Key.cost)
        .ThenBy(g => g.Key.Title, StringComparer.CurrentCulture)
        .Select(g => {
            var row = new Fields {
                ["id"] = g.Key.Entry,
                ["name"] = g.Key.Title,
                ["cardType"] = g.Key.Type,
                ["cost"] = g.Key.cost,
                ["upgrade"] = g.Key.CurrentUpgradeLevel,
                ["count"] = g.Count()
            };
            if (g.Key.CostsX) row["costX"] = true;
            if (g.Key.star > 0) row["starCost"] = g.Key.star;
            if (g.Key.HasStarCostX) row["starCostX"] = true;
            return row;
        })
        .ToArray();

    public static Fields[] Powers(Creature creature) => creature.Powers.Where(p => p.IsVisible)
        .Select(p => {
            var row = new Fields {
                ["id"] = p.Id.Entry,
                ["name"] = Text(() => p.Title.GetFormattedText(), p.Id.Entry),
                ["type"] = p.TypeForCurrentAmount.ToString(),
                // HardenedShellPower.Amount is the fixed turn cap; DisplayAmount is remaining damage allowed this turn.
                ["amount"] = p is HardenedShellPower ? p.DisplayAmount : p.Amount
            };
            if (p is HardenedShellPower) row["cap"] = p.Amount;
            if (p.DisplayAmount != p.Amount) row["displayAmount"] = p.DisplayAmount;
            if (p is SkittishPower sk && sk.HasGainedBlockThisTurn) row["triggered"] = true;
            string desc = PowerDescription(p);
            if (desc.Length > 0) row["description"] = desc;
            return row;
        }).ToArray();

    public static string PowerRawDescription(PowerModel power, int? amountOverride = null) {
        if (amountOverride == null && power.IsMutable && power.Owner != null) {
            string tip = Text(() => {
                foreach (var hover in power.HoverTips) {
                    if (hover is HoverTip ht && !string.IsNullOrEmpty(ht.Description))
                        return ht.Description;
                }
                return "";
            });
            if (tip.Length > 0) return tip;
        }
        string formatted = Text(() => {
            var loc = power.Description;
            try { power.DynamicVars.AddTo(loc); } catch (Exception) { }
            loc.Add("Amount", (decimal)(amountOverride ?? power.Amount));
            loc.Add("singleStarIcon", "[img]res://images/packed/sprite_fonts/star_icon.png[/img]");
            try { loc.Add("energyPrefix", EnergyIconHelper.GetPrefix(power)); } catch (Exception) { }
            return loc.GetFormattedText();
        });
        if (formatted.Length > 0) return formatted;
        return Text(() => power.GetDumbHoverTip(amountOverride).Description);
    }

    public static string PowerDescription(PowerModel power, int? amountOverride = null) =>
        HudStyle.GameText(PowerRawDescription(power, amountOverride));

    public static string Text(Func<string> getter, string fallback = "") {
        // Localized descriptions can be absent on modded items, or while a scene is being constructed.
        try { return getter() ?? fallback; }
        catch (Exception) { return fallback; }
    }

    private static Fields DeckCard(CardModel card, bool preview) {
        var cached = deckCache.GetOrCreateValue(card);
        int amount = card.Enchantment?.Amount ?? 0;
        if (cached.Row != null && cached.Level == card.CurrentUpgradeLevel && cached.Enchantment == card.Enchantment &&
            cached.Amount == amount && (cached.Preview || !preview)) return cached.Row;
        var row = Card(card, PileType.Deck);
        if (preview && card.IsUpgradable && card.GetType().Assembly == typeof(CardModel).Assembly &&
            (card.Enchantment == null || card.Enchantment.GetType().Assembly == typeof(CardModel).Assembly) &&
            (card.Affliction == null || card.Affliction.GetType().Assembly == typeof(CardModel).Assembly)) {
            // The game formats upgrade text on an already-upgraded preview. MutableClone deep-copies
            // numbers and costs and clears listeners. Its preview never enters the player's run or deck.
            string upgraded = Text(() => {
                var copy = (CardModel)card.MutableClone();
                if (UpgradeWithFlag != null) UpgradeWithFlag.Invoke(copy, new object[] { true });
                else UpgradeNoArgs?.Invoke(copy, null);
                copy.UpgradePreviewType = CardUpgradePreviewType.Deck;
                row["upgradedCost"] = copy.EnergyCost.GetWithModifiers(CostModifiers.None);
                return copy.GetDescriptionForUpgradePreview();
            });
            if (upgraded.Length > 0) row["upgradedDescription"] = upgraded;
        }
        cached.Row = row;
        cached.Level = card.CurrentUpgradeLevel;
        cached.Enchantment = card.Enchantment;
        cached.Amount = amount;
        cached.Preview = preview;
        return row;
    }

    public static Fields UpgradeOption(CardModel card) {
        var row = new Fields();
        foreach (var field in DeckCard(card, true)) row[field.Key] = field.Value;
        row["currentDescription"] = row["description"];
        return row;
    }

    public static Fields Card(CardModel card, PileType pile) {
        var id = card.Id.Entry;
        var row = new Fields { ["id"] = id, ["modelId"] = id, ["kind"] = "card", ["name"] = card.Title,
            ["description"] = Text(() => card.GetDescriptionForPile(pile, null), id),
            ["cardType"] = card.Type.ToString(), ["rarity"] = card.Rarity.ToString(), ["target"] = card.TargetType.ToString(),
            ["upgrade"] = card.CurrentUpgradeLevel, ["upgradeable"] = card.IsUpgradable, ["enabled"] = true,
            ["cost"] = pile == PileType.Hand ? card.EnergyCost.GetWithModifiers(CostModifiers.All) : card.EnergyCost.Canonical,
            ["costX"] = card.EnergyCost.CostsX };
        if (pile == PileType.Hand) {
            try { row["baseCost"] = card.EnergyCost.GetWithModifiers(CostModifiers.Local); } catch (Exception) { }
        }
        try { row["isRemovable"] = card.IsRemovable; } catch (Exception) { }
        int starCost = pile == PileType.Hand ? card.GetStarCostWithModifiers() : card.CanonicalStarCost;
        if (starCost > 0) row["starCost"] = starCost;
        if (card.HasStarCostX) row["starCostX"] = true;
        var keywords = new HashSet<string>(StringComparer.Ordinal);
        try {
            foreach (var kw in card.Keywords) keywords.Add(kw.ToString());
            if (card.ExhaustOnNextPlay) keywords.Add("Exhaust");
            if (card.ShouldRetainThisTurn) keywords.Add("Retain");
            if (card.IsSlyThisTurn) keywords.Add("Sly");
        } catch (Exception) { }
        if (keywords.Count > 0) row["keywords"] = keywords.OrderBy(k => k, StringComparer.Ordinal).ToArray();
        try {
            if (card.HasTurnEndInHandEffect) row["turnEndInHand"] = true;
        } catch (Exception) { }
        if (card.TargetType == TargetType.Osty) row["ostyAttack"] = true;
        if (card.Enchantment is { } enchant) {
            row["enchantment"] = enchant.Id.Entry;
            row["enchantmentAmount"] = enchant.Amount;
        }
        if (card.Affliction is { } affliction) row["affliction"] = affliction.Id.Entry;
        foreach (var (variable, field) in Numbers) {
            if (!card.DynamicVars.TryGetValue(variable, out var v)) continue;
            int baseVal = (int)v.EnchantedValue;
            int val = baseVal;
            if (pile == PileType.Hand && field is "damage" or "block") {
                try {
                    int previewVal = (int)v.PreviewValue;
                    if (previewVal >= 0 && (previewVal != 0 || baseVal == 0)) val = previewVal;
                } catch (Exception) { }
                if (field == "damage" && val != baseVal) row["baseDamage"] = baseVal;
            }
            row[field] = val;
        }
        try {
            foreach (var v in card.DynamicVars.Values) {
                if (v is OstyDamageVar ostyDmg) {
                    row["ostyAttack"] = true;
                    if (!row.ContainsKey("damage")) {
                        int baseVal = (int)ostyDmg.EnchantedValue;
                        int val = baseVal;
                        if (pile == PileType.Hand) {
                            try {
                                int pv = (int)ostyDmg.PreviewValue;
                                if (pv >= 0 && (pv != 0 || baseVal == 0)) val = pv;
                            } catch (Exception) { }
                        }
                        row["damage"] = val;
                    }
                } else if (v is CalculatedDamageVar calcDmg) {
                    if (calcDmg.IsFromOsty) row["ostyAttack"] = true;
                    if (!row.ContainsKey("damage")) {
                        int val = (int)calcDmg.EnchantedValue;
                        if (pile == PileType.Hand) {
                            try {
                                int pv = (int)calcDmg.PreviewValue;
                                if (pv > 0) val = pv;
                                else {
                                    int cv = (int)calcDmg.Calculate(null);
                                    if (cv >= 0) val = cv;
                                }
                            } catch (Exception) { }
                        }
                        if (val >= 0) row["damage"] = val;
                    }
                } else if (v is CalculatedBlockVar calcBlk) {
                    if (!row.ContainsKey("block")) {
                        int val = (int)calcBlk.EnchantedValue;
                        if (pile == PileType.Hand) {
                            try {
                                int pv = (int)calcBlk.PreviewValue;
                                if (pv > 0) val = pv;
                                else {
                                    int cv = (int)calcBlk.Calculate(null);
                                    if (cv >= 0) val = cv;
                                }
                            } catch (Exception) { }
                        }
                        if (val >= 0) row["block"] = val;
                    }
                } else if (v is HitCountVar hitVar) {
                    if (!row.ContainsKey("hits")) {
                        int val = (int)hitVar.EnchantedValue;
                        if (pile == PileType.Hand) {
                            try {
                                int pv = (int)hitVar.PreviewValue;
                                if (pv > 0) val = pv;
                            } catch (Exception) { }
                        }
                        if (val > 0) row["hits"] = val;
                    }
                } else if (v is CalculatedHitCountVar calcHit) {
                    if (!row.ContainsKey("hits")) {
                        int val = (int)calcHit.EnchantedValue;
                        if (pile == PileType.Hand) {
                            try {
                                int pv = (int)calcHit.PreviewValue;
                                if (pv > 0) val = pv;
                                else {
                                    int cv = (int)calcHit.Calculate(null);
                                    if (cv > 0) val = cv;
                                }
                            } catch (Exception) { }
                        }
                        if (val > 0) row["hits"] = val;
                    }
                }
            }
        } catch (Exception) { }
        if (pile == PileType.Hand) {
            try {
                // CardModel.GetEnchantedReplayCount() already includes BaseReplayCount + ExtraReplayThisTurn.
                int replay = Math.Max(0, card.GetEnchantedReplayCount());
                if (replay > 0) row["replay"] = replay;
            } catch (Exception) { }
        }
        return row;
    }

    private static readonly (string, string)[] Numbers = { ("Damage","damage"), ("Block","block"), ("Repeat","hits"), ("Cards","draw") };

    public static Fields Relic(RelicModel r) {
        var row = new Fields {
            ["id"] = r.Id.Entry,
            ["modelId"] = r.Id.Entry,
            ["kind"] = "relic",
            ["name"] = Text(r.Title.GetFormattedText, r.Id.Entry),
            ["description"] = Text(() => r.DynamicDescription.GetFormattedText()),
            ["enabled"] = true
        };
        try {
            if (r.ShowCounter) row["counter"] = r.DisplayAmount;
            if (r.IsUsedUp || r.IsMelted) row["status"] = "used";
            else if (r.Status != RelicStatus.Normal) row["status"] = r.Status.ToString().ToLowerInvariant();
        } catch (Exception) { }
        return row;
    }

    public static Fields Potion(PotionModel p) => Potion(p, null);
    public static Fields Potion(PotionModel p, int? slot) {
        var row = new Fields {
            ["id"] = p.Id.Entry,
            ["modelId"] = p.Id.Entry,
            ["kind"] = "potion",
            ["name"] = Text(p.Title.GetFormattedText, p.Id.Entry),
            ["description"] = Text(() => p.DynamicDescription.GetFormattedText()),
            ["usage"] = p.Usage.ToString(),
            ["target"] = p.TargetType.ToString(),
            ["enabled"] = true
        };
        if (slot.HasValue) row["slot"] = slot.Value;
        return row;
    }

    /// <summary>
    /// Builds the multiplayer party snapshot for non-combat screens. Includes each teammate's
    /// grouped deck (with card effects for non-basic Strikes/Defends), relics, potions, HP, and gold
    /// so non-combat AI recommendations can weigh both local deck direction and teammate synergies.
    /// </summary>
    public static Fields[] ReadAllies(RunState state, Player self) {
        var allies = new List<Fields>(state.Players.Count);
        foreach (var p in state.Players) {
            var c = p.Creature;
            bool isSelf = p == self;
            var row = new Fields {
                ["id"] = p.NetId.ToString(),
                ["character"] = p.Character.Id.Entry,
                ["isSelf"] = isSelf,
                ["hp"] = c.CurrentHp,
                ["maxHp"] = c.MaxHp,
                ["gold"] = p.Gold,
                ["maxEnergy"] = p.MaxEnergy
            };
            if (!isSelf) {
                try {
                    string charTitle = Text(() => p.Character.Title.GetFormattedText(), p.Character.Id.Entry);
                    string displayName = Text(
                        () => PlatformUtil.GetPlayerNameRaw(RunManager.Instance.NetService.Platform, p.NetId),
                        c.Name);
                    row["name"] = string.IsNullOrWhiteSpace(displayName) ? charTitle : displayName;
                } catch (Exception) { }
                try {
                    if (p.Deck?.Cards is { Count: > 0 } deckCards)
                        row["deck"] = AllyDeckSummary(deckCards);
                } catch (Exception) { }
                try {
                    var relics = p.Relics.Select(AllyRelic).ToArray();
                    if (relics.Length > 0) row["relics"] = relics;
                } catch (Exception) { }
                try {
                    var potions = p.PotionSlots
                        .Where(pt => pt != null)
                        .Select(pt => AllyPotion(pt!))
                        .ToArray();
                    if (potions.Length > 0) row["potions"] = potions;
                } catch (Exception) { }
            }
            allies.Add(row);
        }
        return allies.ToArray();
    }

    private static bool IsBasicStrikeOrDefend(CardModel card) {
        if (card.Rarity != CardRarity.Basic || card.Enchantment != null || card.Affliction != null)
            return false;
        string id = card.Id.Entry;
        return id.StartsWith("STRIKE", StringComparison.OrdinalIgnoreCase)
            || id.StartsWith("DEFEND", StringComparison.OrdinalIgnoreCase);
    }

    private static Fields[] AllyDeckSummary(IReadOnlyList<CardModel> cards) => cards
        .GroupBy(c => {
            int cost = c.EnergyCost.CostsX ? -2 : c.EnergyCost.Canonical;
            int star = c.HasStarCostX ? -2 : Math.Max(0, c.CanonicalStarCost);
            return (
                Id: c.Id.Entry,
                Title: c.Title,
                Type: c.Type.ToString(),
                Rarity: c.Rarity.ToString(),
                Cost: cost,
                CostsX: c.EnergyCost.CostsX,
                Star: star,
                StarX: c.HasStarCostX,
                Upgrade: c.CurrentUpgradeLevel,
                Enchantment: c.Enchantment?.Id.Entry ?? "",
                EnchantmentAmount: c.Enchantment?.Amount ?? 0,
                Affliction: c.Affliction?.Id.Entry ?? ""
            );
        })
        .OrderBy(g => g.Key.Type, StringComparer.Ordinal)
        .ThenBy(g => g.Key.Cost)
        .ThenBy(g => g.Key.Title, StringComparer.CurrentCulture)
        .Select(g => {
            var first = g.First();
            var row = new Fields {
                ["id"] = g.Key.Id,
                ["name"] = g.Key.Title,
                ["cardType"] = g.Key.Type,
                ["rarity"] = g.Key.Rarity,
                ["cost"] = g.Key.Cost,
                ["upgrade"] = g.Key.Upgrade,
                ["count"] = g.Count()
            };
            if (g.Key.CostsX) row["costX"] = true;
            if (g.Key.Star > 0) row["starCost"] = g.Key.Star;
            if (g.Key.StarX) row["starCostX"] = true;
            if (g.Key.Enchantment.Length > 0) {
                row["enchantment"] = g.Key.Enchantment;
                row["enchantmentAmount"] = g.Key.EnchantmentAmount;
            }
            if (g.Key.Affliction.Length > 0) row["affliction"] = g.Key.Affliction;
            try {
                var keywords = first.Keywords.Select(k => k.ToString()).Distinct(StringComparer.Ordinal).OrderBy(k => k, StringComparer.Ordinal).ToArray();
                if (keywords.Length > 0) row["keywords"] = keywords;
            } catch (Exception) { }
            if (!IsBasicStrikeOrDefend(first)) {
                string desc = HudStyle.GameText(Text(() => first.GetDescriptionForPile(PileType.Deck, null), ""));
                if (desc.Length > 0) row["description"] = desc;
            }
            return row;
        })
        .ToArray();

    private static Fields AllyRelic(RelicModel r) {
        var row = new Fields {
            ["id"] = r.Id.Entry,
            ["name"] = Text(r.Title.GetFormattedText, r.Id.Entry),
            ["description"] = HudStyle.GameText(Text(() => r.DynamicDescription.GetFormattedText()))
        };
        try {
            if (r.ShowCounter) row["counter"] = r.DisplayAmount;
            if (r.IsUsedUp || r.IsMelted) row["status"] = "used";
            else if (r.Status != RelicStatus.Normal) row["status"] = r.Status.ToString().ToLowerInvariant();
        } catch (Exception) { }
        return row;
    }

    private static Fields AllyPotion(PotionModel p) => new() {
        ["id"] = p.Id.Entry,
        ["name"] = Text(p.Title.GetFormattedText, p.Id.Entry),
        ["description"] = HudStyle.GameText(Text(() => p.DynamicDescription.GetFormattedText())),
        ["target"] = p.TargetType.ToString()
    };
}

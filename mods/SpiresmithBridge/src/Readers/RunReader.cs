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
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Runs;
using MegaCrit.Sts2.Core.Saves;

namespace SpiresmithBridge;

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
            ["relics"] = player.Relics.Select(Relic).ToArray(), ["potions"] = player.Potions.Select(Potion).ToArray() };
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
            run["discardPile"] = combat.DiscardPile.Cards.Select(c => c.Id.Entry).ToArray();
            run["exhaustPile"] = combat.ExhaustPile.Cards.Select(c => c.Id.Entry).ToArray();
        }
        return run;
    }

    public static Fields[] Powers(Creature creature) => creature.Powers.Where(p => p.IsVisible)
        .Select(p => new Fields { ["id"] = p.Id.Entry, ["name"] = Text(() => p.Title.GetFormattedText(), p.Id.Entry), ["amount"] = p.Amount }).ToArray();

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
        if (card.Enchantment is { } enchant) {
            row["enchantment"] = enchant.Id.Entry;
            row["enchantmentAmount"] = enchant.Amount;
        }
        foreach (var (variable, field) in Numbers)
            if (card.DynamicVars.TryGetValue(variable, out var v)) row[field] = (int)v.EnchantedValue;
        return row;
    }

    private static readonly (string, string)[] Numbers = { ("Damage","damage"), ("Block","block"), ("Repeat","hits"), ("Cards","draw") };

    public static Fields Relic(RelicModel r) => new() { ["id"] = r.Id.Entry, ["modelId"] = r.Id.Entry,
        ["kind"] = "relic", ["name"] = Text(r.Title.GetFormattedText, r.Id.Entry),
        ["description"] = Text(() => r.DynamicDescription.GetFormattedText()), ["enabled"] = true };
    public static Fields Potion(PotionModel p) => new() { ["id"] = p.Id.Entry, ["modelId"] = p.Id.Entry,
        ["kind"] = "potion", ["name"] = Text(p.Title.GetFormattedText, p.Id.Entry),
        ["description"] = Text(() => p.DynamicDescription.GetFormattedText()), ["enabled"] = true };
}

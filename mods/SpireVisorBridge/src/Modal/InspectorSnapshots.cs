using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.Powers;
using MegaCrit.Sts2.Core.Entities.Relics;
using MegaCrit.Sts2.Core.Entities.UI;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes.Cards;
using MegaCrit.Sts2.Core.Nodes.Screens;
using MegaCrit.Sts2.Core.Platform;
using MegaCrit.Sts2.Core.Runs;

namespace SpireVisorBridge;

internal sealed record InspectorPowerSnapshot(Texture2D? Icon, string Title, string DescriptionRich, int Amount, PowerType Type);
internal sealed record InspectorRelicSnapshot(Texture2D? Icon, string Title, string DescriptionRich, bool ShowCounter, int Amount, RelicStatus Status, bool Used);
internal sealed record InspectorPotionSnapshot(Texture2D? Icon, string Title, string DescriptionRich);

internal sealed record InspectorPlayerSnapshot(
    ulong Id, bool IsSelf, Player? Player, string Name, string CharacterId, string CharacterTitle, Texture2D? CharacterIcon, bool Ready,
    int Hp, int MaxHp, int Block, bool HasCombatState, int Energy, int MaxEnergy,
    bool ShowStars, int Stars, InspectorPowerSnapshot[] Powers, IReadOnlyList<CardModel> Hand,
    InspectorRelicSnapshot[] Relics, InspectorPotionSnapshot[] Potions, int PotionCapacity,
    IReadOnlyList<CardModel> Deck, IReadOnlyList<CardModel> DrawCards, IReadOnlyList<CardModel> DiscardCards, IReadOnlyList<CardModel> ExhaustCards,
    CardPile? DeckPile, int IncomingDamage = 0) {

    public static InspectorPlayerSnapshot FromPlayer(Player player, bool isSelf, int incomingAoeDamage = 0) {
        string name = RunReader.Text(
            () => PlatformUtil.GetPlayerNameRaw(RunManager.Instance.NetService.Platform, player.NetId),
            player.Creature?.Name ?? "");
        string charId = "";
        string charTitle = "";
        Texture2D? icon = null;
        try { charId = player.Character.Id.Entry; } catch (Exception) { }
        try { charTitle = RunReader.Text(() => player.Character.Title.GetFormattedText(), charId); } catch (Exception) { }
        try { icon = player.Character.IconTexture; } catch (Exception) { }
        if (string.IsNullOrWhiteSpace(name)) name = charTitle;

        var pcs = player.PlayerCombatState;
        bool hasCombat = pcs != null;
        bool ready = false;
        if (hasCombat) {
            try { ready = CombatManager.Instance?.IsPlayerReadyToEndTurn(player) == true; } catch (Exception) { }
        }

        int hp = 0, maxHp = 1, block = 0;
        InspectorPowerSnapshot[] powers = Array.Empty<InspectorPowerSnapshot>();
        var c = player.Creature;
        if (c != null) {
            hp = c.CurrentHp;
            maxHp = Math.Max(1, c.MaxHp);
            block = c.Block;
            try {
                powers = c.Powers.Where(p => p.IsVisible).Select(p => {
                    Texture2D? pIcon = null;
                    try { pIcon = p.Icon; } catch (Exception) { }
                    var pType = PowerType.None;
                    try { pType = p.TypeForCurrentAmount; } catch (Exception) { }
                    return new InspectorPowerSnapshot(
                        pIcon,
                        RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry),
                        RunReader.PowerRawDescription(p),
                        p.DisplayAmount,
                        pType);
                }).ToArray();
            } catch (Exception) { }
        }

        var relics = player.Relics.Select(SnapshotRelic).ToArray();
        var potions = player.Potions.Where(p => p != null).Select(SnapshotPotion).ToArray();
        int potionCap = 0;
        try { potionCap = player.PotionSlots.Count; } catch (Exception) { potionCap = potions.Length; }

        var hand = pcs?.Hand.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
        var drawCards = pcs?.DrawPile.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
        var discardCards = pcs?.DiscardPile.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
        var exhaustCards = pcs?.ExhaustPile.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
        var deckPile = player.Deck;
        var deckCards = deckPile?.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
        bool showStars = pcs != null && (player.Character.ShouldAlwaysShowStarCounter || pcs.Stars > 0);

        return new InspectorPlayerSnapshot(
            player.NetId, isSelf, player, name, charId, charTitle, icon, ready,
            hp, maxHp, block,
            hasCombat, pcs?.Energy ?? 0, pcs?.MaxEnergy ?? 0,
            showStars, pcs?.Stars ?? 0, powers, hand,
            relics, potions, potionCap, deckCards, drawCards, discardCards, exhaustCards, deckPile,
            hasCombat ? incomingAoeDamage : 0);
    }

    public static InspectorRelicSnapshot SnapshotRelic(RelicModel relic) {
        Texture2D? icon = null;
        try { icon = relic.Icon; } catch (Exception) { }
        bool showCounter = false;
        int amount = 0;
        try { showCounter = relic.ShowCounter; amount = relic.DisplayAmount; } catch (Exception) { }
        var status = RelicStatus.Normal;
        bool used = false;
        try { status = relic.Status; used = relic.IsUsedUp || relic.IsMelted; } catch (Exception) { }
        return new InspectorRelicSnapshot(
            icon,
            RunReader.Text(() => relic.Title.GetFormattedText(), relic.Id.Entry),
            RunReader.Text(() => relic.DynamicDescription.GetFormattedText(), ""),
            showCounter, amount, status, used);
    }

    public static InspectorPotionSnapshot SnapshotPotion(PotionModel potion) {
        Texture2D? icon = null;
        try { icon = potion.Image; } catch (Exception) { }
        return new InspectorPotionSnapshot(
            icon,
            RunReader.Text(() => potion.Title.GetFormattedText(), potion.Id.Entry),
            RunReader.Text(() => potion.DynamicDescription.GetFormattedText(), ""));
    }
}

// Unified readability-first STS2 Deck & Player Inspector modal shared across combat and non-combat screens.
// Supports inspecting your own deck (solo & co-op, in & out of combat) and seamlessly switching to teammates.
// Key readability optimizations:
// - Hides non-applicable combat UI (hand, powers, energy, draw/discard/exhaust tabs) outside combat.
// - Collapses your own combat hand to a 1-line toggle bar by default so the deck grid gets maximum height.
// - Splits cards into clear color-coded type sections (Power / Attack / Skill / Curse / Other) when sorted by Type.
// - Uses generous 4-column card scaling so titles, costs, upgrades, and art read cleanly without constant hovering.

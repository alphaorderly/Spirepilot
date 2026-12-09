using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using Godot;
using MegaCrit.Sts2.Core.CardSelection;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Entities.CardRewardAlternatives;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.RestSite;
using MegaCrit.Sts2.Core.HoverTips;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.Cards;
using MegaCrit.Sts2.Core.Nodes.Cards.Holders;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.CommonUi;
using MegaCrit.Sts2.Core.Nodes.Events;
using MegaCrit.Sts2.Core.Nodes.GodotExtensions;
using MegaCrit.Sts2.Core.Nodes.Potions;
using MegaCrit.Sts2.Core.Nodes.Relics;
using MegaCrit.Sts2.Core.Nodes.RestSite;
using MegaCrit.Sts2.Core.Nodes.Rewards;
using MegaCrit.Sts2.Core.Nodes.Rooms;
using MegaCrit.Sts2.Core.Nodes.Screens;
using MegaCrit.Sts2.Core.Nodes.Screens.CardSelection;
using MegaCrit.Sts2.Core.Nodes.Screens.TreasureRoomRelic;
using MegaCrit.Sts2.Core.Rewards;

namespace SpireVisorBridge;

internal static class ChoiceReaders {
    // The game builds translated buttons from the corresponding entries in this model list.
    private static readonly FieldInfo? Alternatives = typeof(NCardRewardSelectionScreen).GetField("_extraOptions", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? SpecialCard = typeof(SpecialCardReward).GetField("_card", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? HandPrefsField = typeof(NPlayerHand).GetField("_prefs", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? HandSelectedField = typeof(NPlayerHand).GetField("_selectedCards", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? DeckEnchantField = typeof(NDeckEnchantSelectScreen).GetField("_enchantment", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? RelicModelField = typeof(NRelic).GetField("_model", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly Dictionary<Type, FieldInfo?> InfoLabelFields = new();
    private static readonly Dictionary<Type, FieldInfo?> PrefsFields = new();
    private static readonly Dictionary<Type, FieldInfo?> SelectedCardsFields = new();

    private static FieldInfo? InfoLabelField(Type type) {
        if (!InfoLabelFields.TryGetValue(type, out var field))
            InfoLabelFields[type] = field = type.GetField("_infoLabel", BindingFlags.NonPublic | BindingFlags.Instance);
        return field;
    }

    private static FieldInfo? PrefsField(Type type) {
        if (!PrefsFields.TryGetValue(type, out var field))
            PrefsFields[type] = field = type.GetField("_prefs", BindingFlags.NonPublic | BindingFlags.Instance);
        return field;
    }

    private static FieldInfo? SelectedCardsField(Type type) {
        if (!SelectedCardsFields.TryGetValue(type, out var field))
            SelectedCardsFields[type] = field = type.GetField("_selectedCards", BindingFlags.NonPublic | BindingFlags.Instance);
        return field;
    }

    private static CardSelectorPrefs? ReadPrefs(object screen) {
        try {
            if (screen is NPlayerHand hand && HandPrefsField?.GetValue(hand) is CardSelectorPrefs hp) return hp;
            if (PrefsField(screen.GetType())?.GetValue(screen) is CardSelectorPrefs sp) return sp;
        } catch (Exception) { }
        return null;
    }

    private static HashSet<CardModel>? ReadSelectedCards(object screen) {
        try {
            var field = screen is NPlayerHand ? HandSelectedField : SelectedCardsField(screen.GetType());
            if (field?.GetValue(screen) is System.Collections.IEnumerable seq) {
                var set = new HashSet<CardModel>();
                foreach (var item in seq) {
                    if (item is CardModel card) set.Add(card);
                }
                return set;
            }
        } catch (Exception) { }
        return null;
    }

    private static RelicModel? SafeRelicModel(NRelic? relic) {
        try {
            if (relic == null || !GodotObject.IsInstanceValid(relic)) return null;
            return RelicModelField != null ? RelicModelField.GetValue(relic) as RelicModel : relic.Model;
        } catch (Exception) {
            return null;
        }
    }

    private static bool IsInsidePreview(Node node, Control screen) {
        for (Node? cur = node.GetParent(); cur != null && cur != screen; cur = cur.GetParent())
            if (cur.Name.ToString().Contains("Preview", StringComparison.OrdinalIgnoreCase)) return true;
        return false;
    }

    private static NConfirmButton? FindConfirmButton(SceneIndex scene, Control screen) {
        var buttons = scene.Visible<NConfirmButton>("NConfirmButton", screen)
            .Where(b => b.IsEnabled && b.IsVisibleInTree())
            .ToList();
        if (buttons.Count == 0) return null;
        return buttons.FirstOrDefault(b => IsInsidePreview(b, screen)) ?? buttons[0];
    }

    // Upgrade, transform and enchant screens show the picked card again in a confirmation preview.
    // Those copies are not choices; reading them would renumber the options on every click.
    private static bool InPreview(NCardHolder holder, Control screen) {
        if (holder is NPreviewCardHolder) return true;
        return IsInsidePreview(holder, screen);
    }

    public static void Cards(Fields frame, Fields run, SceneIndex scene, Player player, Control screen, string kind) {
        var options = new List<Fields>();
        var selectedCards = new List<Fields>();
        CardSelectorPrefs? prefs = screen is NCardGridSelectionScreen ? ReadPrefs(screen) : null;
        HashSet<CardModel>? selectedSet = screen is NCardGridSelectionScreen ? ReadSelectedCards(screen) : null;
        int selectedCount = selectedSet?.Count ?? 0;

        if (screen is NChooseABundleSelectionScreen) {
            foreach (var bundle in scene.Visible<NCardBundle>("NCardBundle", screen)) {
                var cards = bundle.CardNodes.Select(n => n.Model).OfType<CardModel>().Select(c => RunReader.Card(c, PileType.None)).ToArray();
                if (cards.Length == 0) continue;
                var row = new Fields { ["id"] = "BUNDLE:" + options.Count, ["kind"] = "bundle", ["cards"] = cards,
                    ["name"] = string.Join(" + ", cards.Select(c => c["name"])), ["description"] = string.Join("\n", cards.Select(c => c["description"])),
                    ["enabled"] = bundle.Hitbox?.IsEnabled == true };
                HudBindings.Anchor(row, bundle.Hitbox ?? (Control)bundle);
                options.Add(row);
            }
        } else if (screen is NRewardsScreen) {
            foreach (var button in scene.Visible<NRewardButton>("NRewardButton", screen)) {
                if (button.Reward is not SpecialCardReward reward || SpecialCard?.GetValue(reward) is not CardModel card) continue;
                var row = RunReader.Card(card, PileType.None);
                HudBindings.BindModel(card, row);
                HudBindings.Artwork(row, () => card.Portrait);
                row["enabled"] = button.IsEnabled;
                HudBindings.Anchor(row, button);
                options.Add(row);
            }
            if (options.Count == 0) {
                TryReadPotionSwap(frame, scene, player, screen);
                return;
            }
        } else {
            foreach (var holder in scene.Visible<NCardHolder>("NCardHolder", screen)) {
                if (holder.CardModel == null || holder.Hitbox == null || !holder.Hitbox.IsVisibleInTree()) continue;
                if (InPreview(holder, screen)) continue;
                var row = kind == "upgrade" ? RunReader.UpgradeOption(holder.CardModel) : RunReader.Card(holder.CardModel, PileType.None);
                if (selectedSet != null && selectedSet.Contains(holder.CardModel)) {
                    selectedCards.Add(row);
                    continue;
                }
                HudBindings.BindModel(holder.CardModel, row);
                HudBindings.Artwork(row, () => holder.CardModel?.Portrait);
                row["enabled"] = holder.Hitbox.IsEnabled;
                HudBindings.Anchor(row, holder.Hitbox);
                options.Add(row);
            }
        }
        var alternatives = screen is NCardRewardSelectionScreen ? Alternatives?.GetValue(screen) as IReadOnlyList<CardRewardAlternative> : null;
        bool hasSkip = false;
        foreach (string role in new[]{"NChoiceSelectionSkipButton", "NCardRewardAlternativeButton"}) {
            foreach (var button in scene.Visible<NButton>(role, screen)) {
                var label = SceneIndex.VisibleText(button);
                string? semantic = "SKIP";
                if (button is NCardRewardAlternativeButton) {
                    var parent = button.GetParent();
                    if (parent != null && GodotObject.IsInstanceValid(parent)) {
                        var siblings = parent.GetChildren().OfType<NCardRewardAlternativeButton>().Where(b => GodotObject.IsInstanceValid(b) && !b.IsQueuedForDeletion()).ToList();
                        int index = siblings.IndexOf((NCardRewardAlternativeButton)button);
                        semantic = alternatives != null && index >= 0 && index < alternatives.Count ? alternatives[index].OptionId : null;
                    } else {
                        semantic = null;
                    }
                }
                bool skip = string.Equals(semantic, "skip", StringComparison.OrdinalIgnoreCase);
                if (skip) hasSkip = true;
                var row = new Fields { ["id"] = skip ? "SKIP" : semantic ?? "ALTERNATIVE:" + options.Count,
                    ["name"] = label, ["description"] = label, ["kind"] = skip ? "skip" : "alternative", ["enabled"] = button.IsEnabled };
                HudBindings.Anchor(row, button);
                if (button is NCardRewardAlternativeButton altBtn && alternatives != null) {
                    var parent = altBtn.GetParent();
                    if (parent != null && GodotObject.IsInstanceValid(parent)) {
                        var siblings = parent.GetChildren().OfType<NCardRewardAlternativeButton>().Where(b => GodotObject.IsInstanceValid(b) && !b.IsQueuedForDeletion()).ToList();
                        int altIdx = siblings.IndexOf(altBtn);
                        if (altIdx >= 0 && altIdx < alternatives.Count) HudBindings.BindModel(alternatives[altIdx], row);
                    }
                }
                options.Add(row);
            }
        }
        if (screen is NCardGridSelectionScreen) {
            var confirm = FindConfirmButton(scene, screen);
            int minSel = prefs?.MinSelect ?? 1;
            int maxSel = prefs?.MaxSelect ?? 1;
            bool canStopNow = confirm != null && (selectedCount >= minSel || (selectedCount > 0 && options.Count == 0));
            bool donePicking = selectedCount > 0 && (selectedCount >= maxSel || options.Count == 0);
            if (donePicking && confirm != null) {
                options.Clear();
            }
            if (canStopNow && confirm != null && !hasSkip) {
                string confirmLabel = SceneIndex.VisibleText(confirm);
                if (string.IsNullOrWhiteSpace(confirmLabel)) confirmLabel = selectedCount > 0 ? "Confirm" : "Skip";
                var row = new Fields {
                    ["id"] = "SKIP",
                    ["name"] = confirmLabel,
                    ["description"] = confirmLabel,
                    ["kind"] = "skip",
                    ["enabled"] = confirm.IsEnabled
                };
                HudBindings.Anchor(row, confirm);
                options.Add(row);
                hasSkip = true;
            }
        }
        if (options.Count == 0) return;
        scene.DecisionOwner = screen;
        frame["screen"] = kind;
        frame["subscreen"] = screen.GetType().Name;
        if (prefs is CardSelectorPrefs p) {
            frame["minSelect"] = p.MinSelect;
            frame["maxSelect"] = p.MaxSelect;
            frame["cancelable"] = p.Cancelable;
            if (!string.IsNullOrEmpty(p.Prompt?.LocEntryKey))
                frame["promptKey"] = p.Prompt.LocEntryKey;
        } else if (screen is NChooseACardSelectionScreen) {
            frame["minSelect"] = hasSkip ? 0 : 1;
            frame["maxSelect"] = 1;
            frame["cancelable"] = hasSkip;
        }
        if (selectedCount > 0) frame["selectedCount"] = selectedCount;
        if (selectedCards.Count > 0) frame["selectedCards"] = selectedCards;
        if (kind is "upgrade" or "selection" &&
            InfoLabelField(screen.GetType())?.GetValue(screen) is Control prompt &&
            GodotObject.IsInstanceValid(prompt) && prompt.IsVisibleInTree()) frame["prompt"] = SceneIndex.VisibleText(prompt);
        else if (prefs is CardSelectorPrefs p2) {
            string pText = RunReader.Text(() => p2.Prompt.GetFormattedText());
            if (pText.Length > 0) frame["prompt"] = pText;
        }
        if (screen is NDeckEnchantSelectScreen) {
            if (screen.GetNodeOrNull<Control>("%EnchantmentDescriptionContainer") is { } enchantment && enchantment.IsVisibleInTree())
                frame["description"] = SceneIndex.VisibleText(enchantment);
            try {
                if (DeckEnchantField?.GetValue(screen) is EnchantmentModel enchModel)
                    frame["pendingEnchantment"] = enchModel.Id.Entry;
            } catch (Exception) { }
        }
        if (CombatManager.Instance.IsInProgress && (screen is NCardGridSelectionScreen or NChooseACardSelectionScreen)) {
            frame["inCombat"] = true;
            frame["selectionSource"] = screen switch {
                NChooseACardSelectionScreen => "FromChooseACardScreen",
                NCombatPileCardSelectScreen => "FromCombatPile",
                _ => "FromSimpleGrid"
            };
            CombatReader.ResolveCombatSelectSource(frame, player, frame.GetValueOrDefault("promptKey")?.ToString());
            CombatReader.ReadEmbedded(frame, run, scene, player);
        }
        for (int i = 0; i < options.Count; i++) options[i]["key"] = kind + ":" + i + ":" + options[i]["id"];
        frame["options"] = options;
    }

    /// <summary>
    /// Reads in-place hand selection modes (NPlayerHand.Mode.SimpleSelect / UpgradeSelect),
    /// used by Burning Pact, True Grit, Gambler's Brew, Gambling Chip, Survivor, Prepared,
    /// Armaments, Well-Laid Plans, Ashwater, Purity, Nightmare, Dual Wield, etc.
    /// </summary>
    public static void HandSelect(Fields frame, Fields run, SceneIndex scene, Player player) {
        if (!CombatManager.Instance.IsInProgress) return;
        var hand = NPlayerHand.Instance;
        if (hand == null || !GodotObject.IsInstanceValid(hand)) return;
        var mode = hand.CurrentMode;
        if (mode is not (NPlayerHand.Mode.SimpleSelect or NPlayerHand.Mode.UpgradeSelect)) return;

        var prefs = ReadPrefs(hand);
        int minSelect = prefs?.MinSelect ?? 1;
        int maxSelect = prefs?.MaxSelect ?? 1;
        bool cancelable = prefs?.Cancelable ?? (minSelect <= 0);
        string? promptKey = prefs?.Prompt?.LocEntryKey;
        var selectedSet = ReadSelectedCards(hand);
        int selectedCount = selectedSet?.Count ?? 0;

        NConfirmButton? confirm = null;
        try {
            confirm = hand.GetNodeOrNull<NConfirmButton>("%SelectModeConfirmButton")
                ?? FindConfirmButton(scene, hand);
            if (confirm != null && (!GodotObject.IsInstanceValid(confirm) || !confirm.IsVisibleInTree() || !confirm.IsEnabled))
                confirm = null;
        } catch (Exception) { confirm = null; }

        var options = new List<Fields>();
        bool donePicking = selectedCount > 0 && confirm != null && selectedCount >= maxSelect;
        if (!donePicking) {
            foreach (var holder in hand.ActiveHolders) {
                if (holder == null || !GodotObject.IsInstanceValid(holder)) continue;
                var card = holder.CardNode?.Model ?? holder.CardModel;
                if (card == null) continue;
                var row = mode == NPlayerHand.Mode.UpgradeSelect
                    ? RunReader.UpgradeOption(card)
                    : RunReader.Card(card, PileType.Hand);
                HudBindings.BindModel(card, row);
                HudBindings.Artwork(row, () => card.Portrait);
                row["enabled"] = true;
                HudBindings.Anchor(row, holder.Hitbox ?? (Control)holder);
                options.Add(row);
            }
        }
        if (confirm != null && (selectedCount >= minSelect || donePicking || options.Count == 0)) {
            string confirmLabel = SceneIndex.VisibleText(confirm);
            if (string.IsNullOrWhiteSpace(confirmLabel)) confirmLabel = selectedCount > 0 ? "Confirm" : "Skip";
            var row = new Fields {
                ["id"] = "SKIP",
                ["name"] = confirmLabel,
                ["description"] = confirmLabel,
                ["kind"] = "skip",
                ["enabled"] = true
            };
            HudBindings.Anchor(row, confirm);
            options.Add(row);
        }
        if (options.Count == 0) return;

        for (int i = 0; i < options.Count; i++) options[i]["key"] = "selection:" + i + ":" + options[i]["id"];
        scene.DecisionOwner = NCombatRoom.Instance?.Ui ?? (Control)hand;
        frame["screen"] = "selection";
        frame["subscreen"] = "NPlayerHand";
        frame["inCombat"] = true;
        frame["minSelect"] = minSelect;
        frame["maxSelect"] = maxSelect;
        frame["cancelable"] = cancelable;
        if (selectedCount > 0) frame["selectedCount"] = selectedCount;
        if (!string.IsNullOrEmpty(promptKey)) frame["promptKey"] = promptKey;
        if (prefs is CardSelectorPrefs hp) {
            string pText = RunReader.Text(() => hp.Prompt.GetFormattedText());
            if (pText.Length > 0) frame["prompt"] = pText;
        }
        frame["selectionSource"] = mode == NPlayerHand.Mode.UpgradeSelect ? "FromHandForUpgrade" : "FromHand";
        CombatReader.ResolveCombatSelectSource(frame, player, promptKey);
        CombatReader.ReadEmbedded(frame, run, scene, player);
        frame["options"] = options;
    }

    private static void TryReadPotionSwap(Fields frame, SceneIndex scene, Player player, Control screen) {
        if (player.HasOpenPotionSlots) return;
        if (player.Relics.Any(r => string.Equals(r.Id.Entry, "SOZU", StringComparison.OrdinalIgnoreCase))) return;
        NRewardButton? blocked = null;
        PotionModel? offered = null;
        foreach (var button in scene.Visible<NRewardButton>("NRewardButton", screen)) {
            if (!button.IsEnabled) continue;
            if (button.Reward is PotionReward pr && pr.Potion != null) {
                blocked = button;
                offered = pr.Potion;
                break;
            }
        }
        if (blocked == null || offered == null) return;

        var potionHolders = new Dictionary<PotionModel, NPotionHolder>();
        try {
            if (NRun.Instance?.GlobalUi?.TopBar?.PotionContainer?.Holders is { } holders) {
                foreach (var h in holders) {
                    if (h != null && GodotObject.IsInstanceValid(h) && h.HasPotion && h.Potion?.Model is { } pm)
                        potionHolders[pm] = h;
                }
            }
        } catch (Exception) { }

        var options = new List<Fields>();
        var decline = new Fields {
            ["id"] = "DECLINE",
            ["key"] = "potion_swap:decline",
            ["kind"] = "skip",
            ["name"] = "Leave " + RunReader.Text(offered.Title.GetFormattedText, offered.Id.Entry),
            ["description"] = RunReader.Text(() => offered.DynamicDescription.GetFormattedText()),
            ["enabled"] = true
        };
        HudBindings.Anchor(decline, blocked);
        options.Add(decline);

        for (int slot = 0; slot < player.PotionSlots.Count; slot++) {
            var existing = player.PotionSlots[slot];
            if (existing == null) continue;
            var row = RunReader.Potion(existing, slot);
            row["kind"] = "potion_discard";
            row["key"] = "potion_swap:discard:" + slot;
            row["name"] = "Discard " + row["name"];
            if (potionHolders.TryGetValue(existing, out var holder) && holder.IsVisibleInTree())
                HudBindings.Anchor(row, holder);
            options.Add(row);
        }
        if (options.Count <= 1) return;

        scene.DecisionOwner = screen;
        frame["screen"] = "potion_swap";
        frame["subscreen"] = screen.GetType().Name;
        frame["rewardPotion"] = RunReader.Potion(offered);
        frame["options"] = options;
    }

    public static void Relics(Fields frame, SceneIndex scene, NChooseARelicSelection screen) {
        var options = new List<Fields>();
        foreach (var holder in scene.Visible<NRelicBasicHolder>("NRelicBasicHolder", screen)) {
            if (!holder.IsEnabled) continue;
            var relic = SafeRelicModel(holder.Relic);
            if (relic == null) continue;
            var row = RunReader.Relic(relic);
            row["key"] = "relic:" + options.Count + ":" + relic.Id.Entry;
            HudBindings.BindModel(relic, row);
            HudBindings.Artwork(row, () => relic.Icon);
            HudBindings.Anchor(row, holder);
            options.Add(row);
        }
        if (options.Count == 0) return;
        scene.DecisionOwner = screen;
        frame["screen"] = "relic";
        frame["subscreen"] = screen.GetType().Name;
        frame["options"] = options;
    }

    public static void Treasure(Fields frame, SceneIndex scene, NTreasureRoom room) {
        var options = new List<Fields>();
        foreach (var holder in scene.Visible<NTreasureRoomRelicHolder>("NTreasureRoomRelicHolder", room)) {
            if (!holder.IsEnabled) continue;
            var relic = SafeRelicModel(holder.Relic);
            if (relic == null) continue;
            var row = RunReader.Relic(relic);
            row["key"] = "treasure:" + options.Count + ":" + relic.Id.Entry;
            HudBindings.BindModel(relic, row);
            HudBindings.Artwork(row, () => relic.Icon);
            Control anchor = holder.Relic is { Icon: { } icon } && GodotObject.IsInstanceValid(icon) ? icon : holder;
            HudBindings.Anchor(row, anchor);
            options.Add(row);
        }
        if (options.Count == 0) return;
        scene.DecisionOwner = room;
        frame["screen"] = "treasure";
        frame["subscreen"] = room.GetType().Name;
        frame["options"] = options;
    }

    public static void Event(Fields frame, SceneIndex scene, NEventRoom room) {
        var layout = room.Layout;
        if (layout == null || !layout.IsVisibleInTree()) return;
        var options = new List<Fields>();
        foreach (var button in layout.OptionButtons.Where(b => b != null && GodotObject.IsInstanceValid(b) && b.IsVisibleInTree())) {
            var option = button.Option;
            if (option == null) continue;
            string title = RunReader.Text(option.Title.GetFormattedText, option.TextKey);
            string shown = SceneIndex.VisibleText(button);
            var row = new Fields { ["id"]=option.TextKey, ["key"]=option.TextKey, ["kind"]="event", ["name"]=title,
                ["description"]=string.IsNullOrEmpty(shown) ? RunReader.Text(option.Description.GetFormattedText) : shown,
                ["enabled"]=button.IsEnabled && !option.IsLocked, ["proceed"]=option.IsProceed };
            if (option.Relic != null) row["modelId"] = option.Relic.Id.Entry;
            var previews = option.HoverTips.OfType<CardHoverTip>()
                .Select(tip => RunReader.Card(tip.Card, PileType.None)).ToArray();
            if (previews.Length > 0) row["cards"] = previews;
            if (button.Event is { } ev) {
                frame["eventId"] = ev.Id.Entry;
                // The HUD panel covers the ancient's name banner, so it repeats the name and epithet.
                frame["eventName"] = RunReader.Text(ev.Title.GetFormattedText);
                if (ev is AncientEventModel ancient) frame["eventEpithet"] = RunReader.Text(ancient.Epithet.GetFormattedText);
            }
            HudBindings.Anchor(row, button);
            options.Add(row);
        }
        if (options.Count == 0) return;
        scene.DecisionOwner = room;
        frame["screen"] = layout is NAncientEventLayout ? "ancient" : "event";
        frame["options"] = options;
    }

    public static void Rest(Fields frame, SceneIndex scene, Player player, NRestSiteRoom room) {
        var choices = new List<Fields>();
        foreach (var button in scene.Visible<NRestSiteButton>("NRestSiteButton", room)) {
            var option = button.Option;
            if (option == null) continue;
            var row = new Fields { ["id"]=option.OptionId, ["key"]=option.OptionId, ["kind"]="rest",
                ["name"]=RunReader.Text(option.Title.GetFormattedText, option.OptionId), ["description"]=RunReader.Text(option.Description.GetFormattedText),
                ["enabled"]=button.IsEnabled && option.IsEnabled };
            if (option is HealRestSiteOption) row["heal"] = Math.Min(player.Creature.MaxHp - player.Creature.CurrentHp, (int)HealRestSiteOption.GetHealAmount(player));
            HudBindings.Anchor(row, button);
            choices.Add(row);
        }
        if (choices.Count == 0) return;
        scene.DecisionOwner = room;
        frame["screen"] = "rest";
        frame["options"] = choices;
    }
}

using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using Godot;
using MegaCrit.Sts2.Core.Entities.CardRewardAlternatives;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.RestSite;
using MegaCrit.Sts2.Core.HoverTips;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes.Cards;
using MegaCrit.Sts2.Core.Nodes.Cards.Holders;
using MegaCrit.Sts2.Core.Nodes.Events;
using MegaCrit.Sts2.Core.Nodes.GodotExtensions;
using MegaCrit.Sts2.Core.Nodes.RestSite;
using MegaCrit.Sts2.Core.Nodes.Rooms;
using MegaCrit.Sts2.Core.Nodes.Screens.CardSelection;
using MegaCrit.Sts2.Core.Nodes.Rewards;
using MegaCrit.Sts2.Core.Rewards;

namespace SpiresmithBridge;

internal static class ChoiceReaders {
    // The game builds translated buttons from the corresponding entries in this model list.
    private static readonly FieldInfo? Alternatives = typeof(NCardRewardSelectionScreen).GetField("_extraOptions", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? SpecialCard = typeof(SpecialCardReward).GetField("_card", BindingFlags.Instance | BindingFlags.NonPublic);

    // Upgrade, transform and enchant screens show the picked card again in a confirmation preview.
    // Those copies are not choices; reading them would renumber the options on every click.
    private static bool InPreview(NCardHolder holder, Control screen) {
        if (holder is NPreviewCardHolder) return true;
        for (Node? node = holder.GetParent(); node != null && node != screen; node = node.GetParent())
            if (node.Name.ToString().Contains("Preview", StringComparison.OrdinalIgnoreCase)) return true;
        return false;
    }

    public static void Cards(Fields frame, SceneIndex scene, Control screen, string kind) {
        var options = new List<Fields>();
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
        } else if (screen.GetType().Name == "NRewardsScreen") {
            foreach (var button in scene.Visible<NRewardButton>("NRewardButton", screen)) {
                // Relics and potions are claimed rather than chosen: rows for statistics only.
                Fields? claimed = button.Reward switch {
                    RelicReward { Relic: { } relic } => RunReader.Relic(relic),
                    PotionReward { Potion: { } potion } => RunReader.Potion(potion),
                    _ => null
                };
                if (claimed != null) {
                    claimed["info"] = true;
                    claimed["enabled"] = button.IsEnabled;
                    HudBindings.Anchor(claimed, button);
                    options.Add(claimed);
                    continue;
                }
                if (button.Reward is not SpecialCardReward reward || SpecialCard?.GetValue(reward) is not CardModel card) continue;
                var row = RunReader.Card(card, PileType.None);
                HudBindings.Artwork(row, () => card.Portrait);
                row["enabled"] = button.IsEnabled;
                HudBindings.Anchor(row, button);
                options.Add(row);
            }
        } else {
            foreach (var holder in scene.Visible<NCardHolder>("NCardHolder", screen)) {
                if (holder.CardModel == null || holder.Hitbox == null || !holder.Hitbox.IsVisibleInTree()) continue;
                if (InPreview(holder, screen)) continue;
                var row = kind == "upgrade" ? RunReader.UpgradeOption(holder.CardModel) : RunReader.Card(holder.CardModel, PileType.None);
                HudBindings.Artwork(row, () => holder.CardModel?.Portrait);
                row["enabled"] = holder.Hitbox.IsEnabled;
                HudBindings.Anchor(row, holder.Hitbox);
                options.Add(row);
            }
        }
        var alternatives = screen is NCardRewardSelectionScreen ? Alternatives?.GetValue(screen) as IReadOnlyList<CardRewardAlternative> : null;
        foreach (string role in new[]{"NChoiceSelectionSkipButton", "NCardRewardAlternativeButton"}) {
            foreach (var button in scene.Visible<NButton>(role, screen)) {
                var label = SceneIndex.VisibleText(button);
                string? semantic = "SKIP";
                if (button is NCardRewardAlternativeButton) {
                    var siblings = button.GetParent().GetChildren().OfType<NCardRewardAlternativeButton>().Where(b => !b.IsQueuedForDeletion()).ToList();
                    int index = siblings.IndexOf((NCardRewardAlternativeButton)button);
                    semantic = alternatives != null && index >= 0 && index < alternatives.Count ? alternatives[index].OptionId : null;
                }
                bool skip = string.Equals(semantic, "skip", StringComparison.OrdinalIgnoreCase);
                var row = new Fields { ["id"] = skip ? "SKIP" : semantic ?? "ALTERNATIVE:" + options.Count,
                    ["name"] = label, ["description"] = label, ["kind"] = skip ? "skip" : "alternative", ["enabled"] = button.IsEnabled };
                HudBindings.Anchor(row, button);
                options.Add(row);
            }
        }
        if (options.Count == 0) return;
        scene.DecisionOwner = screen;
        frame["screen"] = kind;
        frame["subscreen"] = screen.GetType().Name;
        if (kind is "upgrade" or "selection" &&
            screen.GetType().GetField("_infoLabel", BindingFlags.NonPublic | BindingFlags.Instance)?.GetValue(screen) is Control prompt &&
            prompt.IsVisibleInTree()) frame["prompt"] = SceneIndex.VisibleText(prompt);
        if (screen is NDeckEnchantSelectScreen &&
            screen.GetNodeOrNull<Control>("%EnchantmentDescriptionContainer") is { } enchantment && enchantment.IsVisibleInTree())
            frame["description"] = SceneIndex.VisibleText(enchantment);
        for (int i = 0; i < options.Count; i++) options[i]["key"] = kind + ":" + i + ":" + options[i]["id"];
        frame["options"] = options;
    }

    public static void Event(Fields frame, SceneIndex scene, NEventRoom room) {
        var layout = room.Layout;
        if (layout == null || !layout.IsVisibleInTree()) return;
        var options = new List<Fields>();
        foreach (var button in layout.OptionButtons.Where(b => b != null && b.IsVisibleInTree())) {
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

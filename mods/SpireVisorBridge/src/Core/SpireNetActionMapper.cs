using System;
using System.Collections.Generic;
using MegaCrit.Sts2.Core.Entities.CardRewardAlternatives;
using MegaCrit.Sts2.Core.Entities.Merchant;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Rewards;
using SpireAdvisor.Decisions;
using SpireHost.Driver;

namespace SpireVisorBridge;

/// <summary>
/// Maps SpireNet's <see cref="Decision.Actions"/> (indexed 0..N-1 matching ObsEncoder) to
/// Spire Visor's canonical UI option keys using live CLR object references whenever possible
/// so duplicate cards, upgraded copies, disabled event options, and shop slots never mis-index.
/// </summary>
internal static class SpireNetActionMapper {
    // The decision hash does not include live UI slots. Check bindings without rebuilding
    // labels and dictionaries on every sample (a mapped Skip can precede the cards).
    public static bool BindingsChanged(Decision decision, Fields frame, List<Fields> previous) {
        if (previous.Count != decision.Actions.Count) return true;
        string screen = frame.GetValueOrDefault("screen") as string ?? "";
        List<Fields>? options = null;
        for (int i = 0; i < previous.Count; i++) {
            var action = decision.Actions[i];
            if (action.Verb is not (Verb.PickOfferCard or Verb.SelectCard or Verb.ChooseOption
                or Verb.Proceed or Verb.Skip or Verb.Cancel or Verb.ConfirmSelection)) continue;
            var (key, target) = Resolve(action, screen, options ??= ReadOptionList(frame));
            if (!Equals(previous[i].GetValueOrDefault("key"), key)
                || !Equals(previous[i].GetValueOrDefault("target"), target)) return true;
        }
        return false;
    }

    public static List<Fields> MapActions(Decision decision, Fields frame) {
        var mapped = new List<Fields>(decision.Actions.Count);
        var frameOptions = ReadOptionList(frame);
        string screen = frame.GetValueOrDefault("screen") as string ?? "";

        for (int i = 0; i < decision.Actions.Count; i++) {
            LegalAction action = decision.Actions[i];
            string label = SafeLabel(decision, i);
            (string key, string? target) = Resolve(action, screen, frameOptions);
            var row = new Fields {
                ["row"] = i,
                ["key"] = key,
                ["label"] = label,
                ["verb"] = action.Verb.ToString(),
            };
            if (!string.IsNullOrEmpty(target)) {
                row["target"] = target;
            }
            mapped.Add(row);
        }
        return mapped;
    }

    private static string SafeLabel(Decision d, int index) {
        try {
            return Labels.Of(d, index);
        } catch (Exception) {
            return d.Actions[index].Verb.ToString();
        }
    }

    private static (string Key, string? Target) Resolve(
        LegalAction action,
        string screen,
        List<Fields> frameOptions) {
        string? target = action.Target.Kind == RefKind.Creature && action.Target.Object is MegaCrit.Sts2.Core.Entities.Creatures.Creature creature
            ? CombatReader.Key(creature)
            : null;

        switch (action.Verb) {
            case Verb.EndTurn:
                return ("END_TURN", null);

            case Verb.PlayCard:
                if (action.Source.Kind == RefKind.Card && action.Source.Object is CardModel handCard) {
                    return (CombatReader.CardKey(handCard), target);
                }
                break;

            case Verb.UsePotion:
                if (action.Source.Kind == RefKind.PotionSlot
                    && action.Source.Object is Player owner
                    && action.Source.Index >= 0
                    && action.Source.Index < owner.PotionSlots.Count
                    && owner.PotionSlots[action.Source.Index] is { } potion) {
                    return (CombatReader.PotionKey(potion), target);
                }
                break;

            case Verb.DiscardPotion:
                if (screen == "potion_swap" && action.Source.Kind == RefKind.PotionSlot) {
                    return ("potion_swap:discard:" + action.Source.Index, null);
                }
                break;

            case Verb.Travel:
                if (action.Source.Kind == RefKind.MapPoint && action.Source.Object is MegaCrit.Sts2.Core.Map.MapPoint pt) {
                    return (pt.coord.col + "," + pt.coord.row, null);
                }
                break;

            case Verb.PickOfferCard:
            case Verb.SelectCard:
                if (action.Source.Kind == RefKind.Card && action.Source.Object is CardModel card) {
                    if (HudBindings.KeyOf(card) is { } exactKey) {
                        return (exactKey, target);
                    }
                    if (FindOptionByCardModel(frameOptions, card) is { } fallbackKey) {
                        return (fallbackKey, target);
                    }
                }
                break;

            case Verb.ChooseOption:
                switch (action.Source.Kind) {
                    case RefKind.EventOption when action.Source.Object is MegaCrit.Sts2.Core.Events.EventOption evOpt:
                        return (evOpt.TextKey, null);
                    case RefKind.RestOption when action.Source.Object is MegaCrit.Sts2.Core.Entities.RestSite.RestSiteOption restOpt:
                        return (restOpt.OptionId, null);
                    case RefKind.ShopEntry when action.Source.Object is MerchantEntry shopEntry:
                        if (HudBindings.KeyOf(shopEntry) is { } shopKey) return (shopKey, null);
                        if (FindShopFallback(frameOptions, shopEntry) is { } shopFb) return (shopFb, null);
                        break;
                    case RefKind.TreasureRelic when action.Source.Object is RelicModel relic:
                        if (HudBindings.KeyOf(relic) is { } relicKey) return (relicKey, null);
                        if (FindOptionById(frameOptions, relic.Id.Entry) is { } relicFb) return (relicFb, null);
                        break;
                    case RefKind.CardRewardAlt when action.Source.Object is CardRewardAlternative alt:
                        if (HudBindings.KeyOf(alt) is { } altKey) return (altKey, null);
                        if (string.Equals(alt.OptionId, "skip", StringComparison.OrdinalIgnoreCase)
                            && FindSkipOrProceedKey(frameOptions, screen) is { } altSkip) {
                            return (altSkip, null);
                        }
                        if (FindOptionById(frameOptions, alt.OptionId) is { } altFb) return (altFb, null);
                        break;
                    case RefKind.Reward when action.Source.Object is Reward reward:
                        if (reward is SpecialCardReward scr && scr._card is { } specialCard) {
                            if (HudBindings.KeyOf(specialCard) is { } scKey) return (scKey, null);
                            if (FindOptionByCardModel(frameOptions, specialCard) is { } scFb) return (scFb, null);
                        } else if (reward is RelicReward rr && rr.Relic is { } rwRelic) {
                            if (HudBindings.KeyOf(rwRelic) is { } rrKey) return (rrKey, null);
                            if (FindOptionById(frameOptions, rwRelic.Id.Entry) is { } rrFb) return (rrFb, null);
                        } else if (reward is PotionReward pr && pr.Potion is { } rwPotion) {
                            if (HudBindings.KeyOf(rwPotion) is { } prKey) return (prKey, null);
                            if (FindOptionById(frameOptions, rwPotion.Id.Entry) is { } prFb) return (prFb, null);
                        }
                        break;
                    case RefKind.Bundle:
                        if (FindOptionById(frameOptions, "BUNDLE:" + action.Source.Index) is { } bundleKey) {
                            return (bundleKey, null);
                        }
                        break;
                }
                break;

            case Verb.Proceed:
                if (screen == "shop") return ("LEAVE", null);
                if (FindSkipOrProceedKey(frameOptions, screen) is { } proceedKey) return (proceedKey, null);
                break;

            case Verb.Skip:
            case Verb.Cancel:
            case Verb.ConfirmSelection:
                if (FindSkipOrProceedKey(frameOptions, screen) is { } skipKey) return (skipKey, null);
                break;
        }

        return ("", target);
    }

    private static List<Fields> ReadOptionList(Fields frame) {
        var list = new List<Fields>();
        if (frame.TryGetValue("options", out var raw) && raw is IEnumerable<Fields> seq) {
            list.AddRange(seq);
        }
        return list;
    }

    private static string? FindOptionByCardModel(List<Fields> options, CardModel card) {
        string id = card.Id.Entry;
        bool upgraded = card.IsUpgraded;
        string? loose = null;
        foreach (var opt in options) {
            if (opt.GetValueOrDefault("key") is not string key || key.Length == 0) continue;
            if (!string.Equals(opt.GetValueOrDefault("id") as string, id, StringComparison.OrdinalIgnoreCase)) continue;
            loose ??= key;
            bool optUp = opt.GetValueOrDefault("upgraded") is true;
            if (optUp == upgraded) return key;
        }
        return loose;
    }

    private static string? FindShopFallback(List<Fields> options, MerchantEntry entry) {
        string? wantId = entry switch {
            MerchantCardEntry c => c.CreationResult?.Card?.Id.Entry,
            MerchantRelicEntry r => r.Model?.Id.Entry,
            MerchantPotionEntry p => p.Model?.Id.Entry,
            MerchantCardRemovalEntry => "REMOVE",
            _ => null,
        };
        if (string.IsNullOrEmpty(wantId)) return null;
        foreach (var opt in options) {
            if (opt.GetValueOrDefault("key") is not string key || key.Length == 0) continue;
            if (!string.Equals(opt.GetValueOrDefault("id") as string, wantId, StringComparison.OrdinalIgnoreCase)) continue;
            if (opt.GetValueOrDefault("cost") is int c && c == entry.Cost) return key;
        }
        return FindOptionById(options, wantId);
    }

    private static string? FindOptionById(List<Fields> options, string id) {
        foreach (var opt in options) {
            if (opt.GetValueOrDefault("key") is string key && key.Length > 0
                && string.Equals(opt.GetValueOrDefault("id") as string, id, StringComparison.OrdinalIgnoreCase)) {
                return key;
            }
        }
        return null;
    }

    private static string? FindSkipOrProceedKey(List<Fields> options, string screen) {
        if (screen == "potion_swap") {
            foreach (var opt in options) {
                if (opt.GetValueOrDefault("key") is string key && key == "potion_swap:decline") return key;
            }
        }
        if (screen == "shop") {
            foreach (var opt in options) {
                if (opt.GetValueOrDefault("key") is string key && key == "LEAVE") return key;
            }
        }
        foreach (var opt in options) {
            if (opt.GetValueOrDefault("key") is not string key || key.Length == 0) continue;
            string? kind = opt.GetValueOrDefault("kind") as string;
            string? id = opt.GetValueOrDefault("id") as string;
            if (kind is "skip" or "leave" || string.Equals(id, "SKIP", StringComparison.OrdinalIgnoreCase)
                || opt.GetValueOrDefault("proceed") is true) {
                return key;
            }
        }
        return null;
    }
}

using System;
using System.Collections.Generic;
using MegaCrit.Sts2.Core.Entities.CardRewardAlternatives;
using MegaCrit.Sts2.Core.Entities.Creatures;
using MegaCrit.Sts2.Core.Entities.Merchant;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.RestSite;
using MegaCrit.Sts2.Core.Events;
using MegaCrit.Sts2.Core.Localization;
using MegaCrit.Sts2.Core.Map;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Rewards;
using SpireHost.Driver;

namespace SpireAdvisor.Decisions;

/// <summary>
/// One readable line per legal action, with the game's own localized names (what the player sees on screen) and the
/// advisor's fixed words in Chinese or English.
/// </summary>
public static class Labels
{
    public static bool Chinese = false;
    public static bool Korean = true;

    public static void Detect(string setting)
    {
        string normalized = (setting ?? "").Trim().ToLowerInvariant();
        if (normalized.StartsWith("ko"))
        {
            Korean = true;
            Chinese = false;
        }
        else if (normalized.StartsWith("zh"))
        {
            Korean = false;
            Chinese = true;
        }
        else if (normalized.StartsWith("en"))
        {
            Korean = false;
            Chinese = false;
        }
        else
        {
            string gameLang = (LocManager.Instance?.Language ?? "").Trim().ToLowerInvariant();
            Korean = gameLang.StartsWith("ko");
            Chinese = !Korean && gameLang.StartsWith("zh");
        }
    }

    private static string T(string zh, string en, string? ko = null) =>
        Korean ? (ko ?? en) : (Chinese ? zh : en);

    public static string Kind(DecisionKind k) => k switch
    {
        DecisionKind.Map => T("地图", "Map", "지도"),
        DecisionKind.Combat => T("战斗", "Combat", "전투"),
        DecisionKind.CardSelect => T("选牌", "Card select", "카드 선택"),
        DecisionKind.Reward => T("奖励", "Rewards", "보상"),
        DecisionKind.CardReward => T("卡牌奖励", "Card reward", "카드 보상"),
        DecisionKind.Event => T("事件", "Event", "이벤트"),
        DecisionKind.Shop => T("商店", "Shop", "상점"),
        DecisionKind.Rest => T("火堆", "Rest site", "휴식처"),
        DecisionKind.Treasure => T("宝箱", "Treasure", "보물상자"),
        DecisionKind.Confirm => T("确认", "Confirm", "확인"),
        DecisionKind.Bundle => T("卡包", "Bundle", "카드 묶음"),
        DecisionKind.Crystal => T("水晶球", "Crystal sphere", "수정구"),
        _ => k.ToString(),
    };

    public static string Of(Decision d, int index)
    {
        LegalAction a = d.Actions[index];
        switch (a.Verb)
        {
            case Verb.EndTurn:
                return T("结束回合", "End turn", "턴 종료");
            case Verb.PlayCard:
                return T("打出 ", "Play ", "") + Card(a.Source.Card) + Target(d, a);
            case Verb.UsePotion:
            {
                PotionModel? p = PotionAt(a);
                string name = p == null ? "?" : Text(p.Title);
                return Korean
                    ? name + " 사용" + Target(d, a)
                    : T("喝下 ", "Use ") + name + Target(d, a);
            }
            case Verb.DiscardPotion:
            {
                PotionModel? p = PotionAt(a);
                string name = p == null ? "?" : Text(p.Title);
                return Korean
                    ? name + " 버리기"
                    : T("丢弃 ", "Discard ") + name;
            }
            case Verb.Travel:
            {
                MapPoint mp = a.Source.MapPoint;
                if (Korean)
                {
                    return Side(d, mp) + " · " + PointType(mp.PointType) + " (" + (mp.coord.row + 1) + "층)";
                }
                return T("路线 ", "Go ") + Side(d, mp) + T(" · ", " · ") + PointType(mp.PointType) + T("（第", " (row ") + (mp.coord.row + 1) + T("行）", ")");
            }
            case Verb.SelectCard:
            {
                string verb = d.Context is CardSelectContext sc ? SelectVerb(sc.Kind) : T("选择 ", "Pick ", "선택 ");
                if (d.Context is CardSelectContext sc2 && sc2.OptionCounts != null)
                {
                    int idx = a.Source.Index;
                    int total = idx >= 0 && idx < sc2.OptionCounts.Count ? sc2.OptionCounts[idx] : 1;
                    int taken = sc2.OptionPicked != null && idx >= 0 && idx < sc2.OptionPicked.Length ? sc2.OptionPicked[idx] : 0;
                    int rem = Math.Max(1, total - taken);
                    if (rem > 1)
                    {
                        return verb + Card(a.Source.Card) + (Korean ? $" (남은 {rem}장)" : Chinese ? $"（余{rem}张）" : $" ({rem} left)");
                    }
                }
                return verb + Card(a.Source.Card);
            }
            case Verb.ConfirmSelection:
                return T("确认选择", "Confirm", "선택 확인");
            case Verb.Cancel:
                return T("取消", "Cancel", "취소");
            case Verb.Skip:
                return d.Kind switch
                {
                    DecisionKind.CardSelect => T("跳过选牌", "Skip", "건너뛰기"),
                    DecisionKind.Treasure => T("跳过遗物", "Skip relic", "유물 건너뛰기"),
                    DecisionKind.Bundle => T("跳过卡包", "Skip bundle", "묶음 건너뛰기"),
                    _ => T("跳过", "Skip", "건너뛰기"),
                };
            case Verb.PickOfferCard:
                return T("选牌 ", "Take ", "") + Card(a.Source.Card);
            case Verb.Proceed:
                return d.Kind switch
                {
                    DecisionKind.Shop => T("离开商店", "Leave shop", "상점 나가기"),
                    DecisionKind.Rest => T("离开火堆", "Leave rest site", "휴식처 나가기"),
                    DecisionKind.Reward => T("继续 (放弃剩余奖励)", "Proceed (skip the rest)", "계속 (남은 보상 건너뛰기)"),
                    _ => T("继续", "Proceed", "계속"),
                };
            case Verb.OpenChest:
                return T("打开宝箱", "Open chest", "보물상자 열기");
            case Verb.CrystalClick:
            {
                var cell = (MegaCrit.Sts2.Core.Events.Custom.CrystalSphereEvent.CrystalSphereCell)a.Source.Object!;
                bool big = a.Aux == (int)MegaCrit.Sts2.Core.Events.Custom.CrystalSphereEvent.CrystalSphereMinigame.CrystalSphereToolType.Big;
                if (Korean)
                {
                    return $"점치기 {cell.Y + 1}행 {cell.X + 1}열" + (big ? " (대)" : " (소)");
                }
                return T("占卜 第", "Divine row ") + (cell.Y + 1) + T("行第", " col ") + (cell.X + 1) + T("列", "") + (big ? T("（大）", " (big)") : T("（小）", " (small)"));
            }
            case Verb.ChooseOption:
                return Option(d, a);
            default:
                return a.Verb.ToString();
        }
    }

    private static string Option(Decision d, LegalAction a)
    {
        switch (a.Source.Kind)
        {
            case RefKind.Reward:
                return T("领取 ", "Take ", "") + Reward(a.Source.Reward);
            case RefKind.CardRewardAlt:
            {
                CardRewardAlternative alt = a.Source.CardRewardAlt;
                return alt.OptionId == "Skip" ? T("跳过卡牌奖励", "Skip card reward", "카드 건너뛰기") : alt.OptionId == "REROLL" ? T("重新抽取", "Reroll", "다시 굴리기") : Text(alt.Title);
            }
            case RefKind.ShopEntry:
                return T("购买 ", "Buy ", "") + ShopEntry(a.Source.ShopEntry);
            case RefKind.RestOption:
            {
                RestSiteOption o = a.Source.RestOption;
                return o.OptionId switch
                {
                    "HEAL" => T("休息", "Rest", "휴식"),
                    "SMITH" => T("锻造 (升级)", "Smith", "강화"),
                    _ => Text(o.Title),
                };
            }
            case RefKind.EventOption:
            {
                EventOption o = a.Source.EventOption;
                string title = Text(o.Title);
                if (Korean && title.Length > 0) return title;
                return T("选项 ", "Option ", "선택 ") + (a.Source.Index + 1) + ": " + (title.Length > 0 ? title : o.TextKey);
            }
            case RefKind.TreasureRelic:
                return T("拿取 ", "Take ", "") + Text(a.Source.Relic.Title);
            case RefKind.Bundle:
            {
                IReadOnlyList<CardModel> cards = (IReadOnlyList<CardModel>)a.Source.Object!;
                List<string> names = new List<string>(cards.Count);
                foreach (CardModel c in cards)
                {
                    names.Add(Card(c));
                }
                return T("卡包 ", "Bundle ", "묶음 ") + (a.Source.Index + 1) + ": " + string.Join(", ", names);
            }
            case RefKind.ConfirmChoice:
                return a.Source.Index == 1 ? T("是", "Yes", "예") : T("否", "No", "아니오");
            default:
                return a.Source.ToString();
        }
    }

    private static string SelectVerb(CardSelectKind kind) => kind switch
    {
        CardSelectKind.HandUpgrade or CardSelectKind.DeckUpgrade => T("升级 ", "Upgrade ", "강화: "),
        CardSelectKind.DeckTransform => T("变化 ", "Transform ", "변환: "),
        CardSelectKind.DeckEnchant => T("附魔 ", "Enchant ", "부여: "),
        CardSelectKind.DeckRemoval => T("移除 ", "Remove ", "제거: "),
        CardSelectKind.HandDiscard => T("弃掉 ", "Discard ", "버리기: "),
        _ => T("选择 ", "Pick ", "선택: "),
    };

    public static string Card(CardModel? c)
    {
        if (c == null)
        {
            return "?";
        }
        try
        {
            return string.IsNullOrEmpty(c.Title) ? c.Id.Entry : c.Title;
        }
        catch
        {
            return c.Id?.Entry ?? "?";
        }
    }

    private static string Target(Decision d, LegalAction a)
    {
        if (a.Target.IsNone)
        {
            return "";
        }
        Creature c = a.Target.Creature;
        if (c.IsPlayer)
        {
            return T(" -> 自己", " → self", " → 자신");
        }
        string name = c.Name;
        int same = 0, mine = 0;
        if (d.Context is CombatContext cc)
        {
            for (int i = cc.AllyCount; i < cc.Creatures.Count; i++)
            {
                if (cc.Creatures[i].Name == name)
                {
                    same++;
                    if (ReferenceEquals(cc.Creatures[i], c))
                    {
                        mine = same;
                    }
                }
            }
        }
        return " → " + name + (same > 1 ? " #" + mine : "");
    }

    private static PotionModel? PotionAt(LegalAction a)
    {
        Player owner = a.Source.PotionOwner;
        int slot = a.Source.Index;
        return slot < owner.PotionSlots.Count ? owner.PotionSlots[slot] : null;
    }

    /// <summary>Where the node lies among this decision's choices, left to right as the map shows them.</summary>
    private static string Side(Decision d, MapPoint mp)
    {
        if (d.Context is not MapContext mc || mc.Travelable.Count <= 1)
        {
            return T("唯一", "only", "단일");
        }
        int n = mc.Travelable.Count, k = 0;
        for (int i = 0; i < n; i++)
        {
            if (mc.Travelable[i].coord.col < mp.coord.col)
            {
                k++;
            }
        }
        if (n == 2)
        {
            return k == 0 ? T("左", "left", "왼쪽") : T("右", "right", "오른쪽");
        }
        if (n == 3)
        {
            return k == 0 ? T("左", "left", "왼쪽") : k == 1 ? T("中", "middle", "가운데") : T("右", "right", "오른쪽");
        }
        if (Korean)
        {
            return $"왼쪽 {k + 1}번째";
        }
        return T("左起第", "") + (k + 1) + T("个", Chinese ? "" : (k == 0 ? "st from left" : k == 1 ? "nd from left" : k == 2 ? "rd from left" : "th from left"));
    }

    private static string PointType(MapPointType t) => t switch
    {
        MapPointType.Unknown => T("未知", "Unknown", "미지"),
        MapPointType.Shop => T("商店", "Shop", "상점"),
        MapPointType.Treasure => T("宝箱", "Treasure", "보물"),
        MapPointType.RestSite => T("火堆", "Rest", "휴식"),
        MapPointType.Monster => T("普通怪", "Monster", "전투"),
        MapPointType.Elite => T("精英", "Elite", "엘리트"),
        MapPointType.Boss => T("Boss", "Boss", "보스"),
        MapPointType.Ancient => T("古神", "Ancient", "고대인"),
        _ => t.ToString(),
    };

    private static string Reward(Reward r) => r switch
    {
        GoldReward g => g.Amount + T(" 金币", " gold", " 골드"),
        PotionReward p when p.Potion != null => T("药水 ", "potion ", "포션 ") + Text(p.Potion.Title),
        RelicReward rr when rr.Relic != null => T("遗物 ", "relic ", "유물 ") + Text(rr.Relic.Title),
        CardReward => T("卡牌奖励", "card reward", "카드 보상"),
        SpecialCardReward s when s._card != null => Card(s._card),
        CardRemovalReward => T("移除一张牌", "card removal", "카드 제거"),
        CardUpgradeReward => T("升级一张牌", "card upgrade", "카드 강화"),
        _ => r.GetType().Name,
    };

    private static string ShopEntry(MerchantEntry e)
    {
        string what = e switch
        {
            MerchantCardEntry ce when ce.CreationResult != null => Card(ce.CreationResult.Card),
            MerchantRelicEntry re when re.Model != null => Text(re.Model.Title),
            MerchantPotionEntry pe when pe.Model != null => Text(pe.Model.Title),
            MerchantCardRemovalEntry => T("移除卡牌服务", "card removal", "카드 제거"),
            _ => e.GetType().Name,
        };
        return what + " (" + e.Cost + T("金", "g", "G") + ")";
    }

    private static string Text(LocString? s)
    {
        if (s == null || s.IsEmpty)
        {
            return "";
        }
        string t;
        try
        {
            t = s.GetFormattedText();
        }
        catch
        {
            try
            {
                t = s.GetRawText() ?? s.LocEntryKey ?? "";
            }
            catch
            {
                t = s.LocEntryKey ?? "";
            }
        }
        if (string.IsNullOrEmpty(t))
        {
            return "";
        }
        // strip the game's rich-text tags ([gold]...[/gold] and the like)
        System.Text.StringBuilder sb = new System.Text.StringBuilder(t.Length);
        int depth = 0;
        foreach (char ch in t)
        {
            if (ch == '[')
            {
                depth++;
                continue;
            }
            if (ch == ']' && depth > 0)
            {
                depth--;
                continue;
            }
            if (depth == 0)
            {
                sb.Append(ch);
            }
        }
        return sb.ToString().Trim();
    }

    public static string NormalizeCharacterId(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw))
        {
            return "";
        }
        string up = raw.Trim().ToUpperInvariant();
        return up switch
        {
            "IRONCLAD" or "THE_IRONCLAD" or "WARRIOR" => "IRONCLAD",
            "SILENT" or "THE_SILENT" => "SILENT",
            "DEFECT" or "THE_DEFECT" or "ROBOT" => "DEFECT",
            "FOOL" or "THE_FOOL" => "FOOL",
            "REGENT" or "THE_REGENT" => "REGENT",
            "NECROBINDER" or "THE_NECROBINDER" or "NECRO" => "NECROBINDER",
            _ => up,
        };
    }

    public static string CharacterName(string? canonicalId)
    {
        string id = NormalizeCharacterId(canonicalId);
        return id switch
        {
            "IRONCLAD" => T("铁甲战士", "Ironclad"),
            "SILENT" => T("静默猎手", "Silent"),
            "DEFECT" => T("故障机器人", "Defect"),
            "FOOL" => T("愚者", "Fool"),
            "REGENT" => T("储君", "Regent"),
            "NECROBINDER" => T("亡灵契约师", "Necrobinder"),
            "" => T("未知角色", "Unknown"),
            _ => id,
        };
    }
}

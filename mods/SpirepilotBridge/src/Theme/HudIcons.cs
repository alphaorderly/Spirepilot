using System;
using System.Collections.Generic;
using System.IO;
using Godot;
using MegaCrit.Sts2.Core.Entities.Creatures;
using MegaCrit.Sts2.Core.MonsterMoves.Intents;

namespace SpirepilotBridge;

// Unified high-quality icon registry for the in-game HUD:
// 1) Official STS2 game textures loaded at runtime from res:// (never bundled in repo)
// 2) Embedded crisp vector SVGs rasterized via Godot's native SVG loader
// 3) Embedded high-res hand-painted PNG emblems generated for Spirepilot-specific AI/co-op concepts
internal static class HudIcons {
    private static readonly Dictionary<string, Texture2D?> GameCache = new(StringComparer.Ordinal);
    private static readonly Dictionary<string, Texture2D?> EmbeddedCache = new(StringComparer.Ordinal);

    // --- Official STS2 UI & combat resources ---
    public static Texture2D? Block => LoadGame("res://images/ui/combat/block.png");
    public static Texture2D? Star => LoadGame("res://images/packed/sprite_fonts/star_icon.png")
        ?? LoadGame("res://images/ui/combat/energy_star.png");
    public static Texture2D? CardIcon => LoadGame("res://images/packed/sprite_fonts/card_icon.png");
    public static Texture2D? DeckIcon => LoadGame("res://images/atlases/ui_atlas.sprites/top_bar/top_bar_deck.tres");
    public static Texture2D? Quill => LoadGame("res://images/atlases/ui_atlas.sprites/cursor_quill.tres") ?? Svg("quill_pen");
    public static Texture2D? Reticle => LoadGame("res://images/ui/combat/combat_reticle.png") ?? Svg("focus_target");
    public static Texture2D? BackButton => LoadGame("res://images/atlases/ui_atlas.sprites/back_button.tres");
    public static Texture2D? PatternArrow => LoadGame("res://images/atlases/ui_atlas.sprites/settings_tiny_right_arrow.tres")
        ?? LoadGame("res://images/ui/cards/upgrade_preview/upgrade_arrow.png")
        ?? ChevronRight;
    public static Texture2D? ColorTabBar => LoadGame("res://images/ui/color_tab_bar.png");
    public static Texture2D? HealthBarBg => LoadGame("res://images/ui/combat/health_bar_bg.png");

    // --- Embedded high-res Spirepilot emblems (image-cli generated) ---
    public static Texture2D? AiStrategist => LoadEmblem("ai_strategist");
    public static Texture2D? CoopCrest => LoadEmblem("coop_crest");
    public static Texture2D? LethalEmblem => LoadEmblem("lethal_emblem");
    public static Texture2D? SafetyWarning => LoadEmblem("safety_warning");

    // --- Embedded crisp SVG UI icons ---
    public static Texture2D? PickStar => Svg("pick_star");
    public static Texture2D? AutoSync => Svg("auto_sync");
    public static Texture2D? ManualHand => Svg("manual_hand");
    public static Texture2D? CloseX => Svg("close_x");
    public static Texture2D? InfoBadge => Svg("info_badge");
    public static Texture2D? CheckMark => Svg("check_mark");
    public static Texture2D? ChevronRight => Svg("chevron_right");
    public static Texture2D? ChevronDown => Svg("chevron_down");
    public static Texture2D? ChevronUp => Svg("chevron_up");
    public static Texture2D? StatusDiamond => Svg("status_diamond");
    public static Texture2D? FocusTarget => Svg("focus_target");
    public static Texture2D? ViewGrid => Svg("view_grid");
    public static Texture2D? ViewList => Svg("view_list");

    public static Texture2D? Energy(string? characterId = null) {
        if (!string.IsNullOrWhiteSpace(characterId)) {
            string slug = Slug(characterId);
            if (slug.Length > 0) {
                var tex = LoadGame($"res://images/packed/sprite_fonts/{slug}_energy_icon.png")
                    ?? LoadGame($"res://images/atlases/ui_atlas.sprites/card/energy_{slug}.tres");
                if (tex != null) return tex;
            }
        }
        return LoadGame("res://images/packed/sprite_fonts/colorless_energy_icon.png")
            ?? LoadGame("res://images/atlases/ui_atlas.sprites/card/energy_colorless.tres");
    }

    public static Texture2D? Intent(IntentType type, int totalDamage = 0) {
        if (type == IntentType.Attack) {
            int tier = totalDamage switch {
                < 5 => 1,
                < 10 => 2,
                < 20 => 3,
                < 35 => 4,
                _ => 5
            };
            return LoadGame($"res://images/packed/intents/attack/intent_attack_{tier}.png")
                ?? LoadGame("res://images/packed/intents/attack/intent_attack_3.png");
        }
        string? path = type switch {
            IntentType.Defend => "res://images/packed/intents/intent_defend.png",
            IntentType.Buff => "res://images/packed/intents/intent_buff.png",
            IntentType.Debuff => "res://images/packed/intents/intent_debuff.png",
            IntentType.DebuffStrong => "res://images/packed/intents/debuff/intent_megadebuff_00.png",
            IntentType.CardDebuff => "res://images/packed/intents/intent_card_debuff.png",
            IntentType.StatusCard => "res://images/packed/intents/intent_status_card.png",
            IntentType.Heal => "res://images/packed/intents/intent_heal.png",
            IntentType.Summon => "res://images/packed/intents/intent_summon.png",
            IntentType.Sleep => "res://images/packed/intents/intent_sleep.png",
            IntentType.Stun => "res://images/packed/intents/intent_stun.png",
            IntentType.Escape => "res://images/packed/intents/intent_escape.png",
            IntentType.DeathBlow => "res://images/packed/intents/intent_death_blow.png",
            IntentType.Hidden => "res://images/packed/intents/intent_hidden.png",
            _ => "res://images/packed/intents/intent_unknown.png"
        };
        return LoadGame(path) ?? (type == IntentType.DebuffStrong ? LoadGame("res://images/packed/intents/intent_debuff.png") : null);
    }

    public static Texture2D? Safe(Texture2D? tex) {
        if (tex == null || !GodotObject.IsInstanceValid(tex)) return null;
        if (tex is AtlasTexture atlas) {
            try {
                var inner = atlas.Atlas;
                if (inner != null && !GodotObject.IsInstanceValid(inner)) return null;
            } catch (ObjectDisposedException) {
                return null;
            }
        }
        return tex;
    }

    public static Texture2D? IntentFromLive(AbstractIntent intent, IEnumerable<Creature> targets, Creature owner, int totalDamage = 0) {
        try {
            var tex = Safe(intent.GetTexture(targets, owner));
            if (tex != null) return tex;
        } catch (Exception) { }
        return Intent(intent.IntentType, totalDamage);
    }

    public static Texture2D? LoadGame(string resPath) {
        if (GameCache.TryGetValue(resPath, out var cached)) {
            if (cached == null) return null;
            var valid = Safe(cached);
            if (valid != null) return valid;
            GameCache.Remove(resPath);
        }
        bool exists = false;
        try { exists = ResourceLoader.Exists(resPath); } catch (Exception) { }
        if (!exists) {
            GameCache[resPath] = null;
            return null;
        }
        Texture2D? loaded = null;
        try {
            // Load an uncached wrapper so STS2's AssetCache.UnloadMissedCacheAssets() cannot dispose our cached icon.
            loaded = Safe(ResourceLoader.Load<Texture2D>(resPath, cacheMode: ResourceLoader.CacheMode.Ignore));
        } catch (Exception) { }
        if (loaded == null) {
            try { loaded = Safe(ResourceLoader.Load<Texture2D>(resPath)); } catch (Exception) { }
        }
        if (loaded != null) GameCache[resPath] = loaded;
        return loaded;
    }

    public static Texture2D? Svg(string name, float scale = 1.5f) {
        string key = $"svg/{name}.svg@{scale:0.0}";
        if (EmbeddedCache.TryGetValue(key, out var cached)) {
            if (cached == null) return null;
            var valid = Safe(cached);
            if (valid != null) return valid;
            EmbeddedCache.Remove(key);
        }
        Texture2D? tex = null;
        try {
            using var stream = typeof(HudIcons).Assembly.GetManifestResourceStream($"svg/{name}.svg");
            if (stream != null) {
                using var reader = new StreamReader(stream);
                string svg = reader.ReadToEnd();
                var img = new Image();
                if (img.LoadSvgFromString(svg, scale) == Error.Ok) {
                    img.GenerateMipmaps();
                    tex = ImageTexture.CreateFromImage(img);
                }
            }
        } catch (Exception) { }
        EmbeddedCache[key] = tex;
        return tex;
    }

    public static Texture2D? LoadEmblem(string name) {
        string key = $"emblem/{name}.png";
        if (EmbeddedCache.TryGetValue(key, out var cached)) {
            if (cached == null) return null;
            var valid = Safe(cached);
            if (valid != null) return valid;
            EmbeddedCache.Remove(key);
        }
        Texture2D? tex = null;
        try {
            using var stream = typeof(HudIcons).Assembly.GetManifestResourceStream(key);
            if (stream != null) {
                using var ms = new MemoryStream();
                stream.CopyTo(ms);
                var img = new Image();
                if (img.LoadPngFromBuffer(ms.ToArray()) == Error.Ok) {
                    img.GenerateMipmaps();
                    tex = ImageTexture.CreateFromImage(img);
                }
            }
        } catch (Exception) { }
        EmbeddedCache[key] = tex;
        return tex;
    }

    public static TextureRect MakeIcon(Texture2D? tex, int size = 16) => new() {
        Texture = Safe(tex),
        CustomMinimumSize = new Vector2(size, size),
        SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
        ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
        StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
        MouseFilter = Control.MouseFilterEnum.Ignore
    };

    public static bool SetTexture(TextureRect rect, Texture2D? tex) {
        if (!GodotObject.IsInstanceValid(rect)) return false;
        var valid = Safe(tex);
        try {
            if (!ReferenceEquals(rect.Texture, valid)) rect.Texture = valid;
        } catch (ObjectDisposedException) {
            try { rect.Texture = valid; } catch (ObjectDisposedException) { rect.Texture = null; return false; }
        }
        return valid != null;
    }

    public static void SetButtonIcon(Button btn, Texture2D? tex, int maxSize = 15) {
        if (!GodotObject.IsInstanceValid(btn)) return;
        var valid = Safe(tex);
        try {
            if (!ReferenceEquals(btn.Icon, valid)) btn.Icon = valid;
        } catch (ObjectDisposedException) {
            try { btn.Icon = valid; } catch (ObjectDisposedException) { btn.Icon = null; }
        }
        btn.ExpandIcon = false;
        btn.AddThemeConstantOverride("icon_max_width", maxSize);
    }

    private static string Slug(string value) {
        int dot = value.LastIndexOf('.');
        string tail = dot >= 0 ? value[(dot + 1)..] : value;
        var chars = new char[tail.Length];
        int len = 0;
        foreach (char c in tail) {
            if (char.IsAsciiLetterOrDigit(c) || c == '_')
                chars[len++] = char.ToLowerInvariant(c);
        }
        return new string(chars, 0, len);
    }
}

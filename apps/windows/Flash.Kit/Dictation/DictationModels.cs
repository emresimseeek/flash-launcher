using System.Globalization;
using System.Text.Json;
using System.Text.Json.Serialization;
using Flash.Design;
using Flash.Kit.Focus;
using Flash.Kit.Settings;

namespace Flash.Kit.Dictation;

/// <summary>The core's string values of the <c>[dictation]</c> choices, with what the user reads.</summary>
public static class DictationValues
{
    /// <summary>The system speech engine with online fallback when an offline pack is unavailable.</summary>
    public const string SystemSpeech = "apple_speech";

    /// <summary>Strictly on-device OS speech recognition (never falls back to online servers).</summary>
    public const string AppleOnDevice = "apple_on_device";

    /// <summary>Live OS speech refined locally by whisper.cpp Large v3 Turbo.</summary>
    public const string HybridWhisper = "hybrid_whisper";

    /// <summary>The local whisper.cpp engine.</summary>
    public const string WhisperLocal = "whisper_local";

    /// <summary>The Large v3 Turbo quantized model id.</summary>
    public const string TurboModel = "turbo";

    /// <summary>The engines in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> Engines { get; } =
    [
        (SystemSpeech, "Windows Speech"),
        (AppleOnDevice, "On-Device Speech"),
        (HybridWhisper, "Smart Hybrid (Windows + Whisper Turbo)"),
        (WhisperLocal, "Local Whisper"),
    ];

    /// <summary>AI post-processing modes for <c>[dictation_smart].ai_cleanup</c>.</summary>
    public static IReadOnlyList<(string Value, string Label)> AiCleanupModes { get; } =
    [
        ("auto", "Auto (Local AI)"),
        ("on_device", "Local Only"),
        ("flash_ai", "Flash AI"),
        ("off", "Off"),
    ];

    /// <summary>Common BCP-47 dictation language choices (<c>[dictation_locale].language</c>).</summary>
    public static IReadOnlyList<(string Value, string Label)> Languages { get; } =
    [
        ("auto", "Auto (System)"),
        ("en-US", "English (US)"),
        ("en-GB", "English (UK)"),
        ("tr-TR", "Turkish (tr-TR)"),
        ("de-DE", "German (de-DE)"),
        ("fr-FR", "French (fr-FR)"),
        ("es-ES", "Spanish (es-ES)"),
        ("ja-JP", "Japanese (ja-JP)"),
        ("zh-CN", "Chinese (zh-CN)"),
        ("ko-KR", "Korean (ko-KR)"),
        ("pt-BR", "Portuguese (pt-BR)"),
        ("it-IT", "Italian (it-IT)"),
        ("nl-NL", "Dutch (nl-NL)"),
    ];

    /// <summary>The local models in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> Models { get; } =
    [
        ("tiny", "Tiny"),
        ("base", "Base"),
        ("small", "Small"),
        (TurboModel, "Large v3 Turbo"),
    ];

    /// <summary>The hotkey modes in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> HotkeyModes { get; } = [("toggle", "Toggle"), ("hold", "Hold"), ("double_tap", "Double-Tap")];

    /// <summary>The audio behaviours in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> DuckModes { get; } = [("off", "Off"), ("duck", "Duck"), ("mute", "Mute")];

    /// <summary>The styles in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> Styles { get; } = [("formal", "Formal"), ("casual", "Casual"), ("code", "Code"), ("raw", "Raw")];

    /// <summary>Why Dictate cannot start with <paramref name="settings"/>, or null. Falling back to the system recognizer
    /// when the local engine is not set up would break the promise that local audio stays on this PC, so the local
    /// engine refuses instead.</summary>
    public static string? EngineRefusal(DictationSettings settings, bool localRuntimeAvailable) =>
        settings.Engine == WhisperLocal && !localRuntimeAvailable
            ? "Local Whisper is not set up on this PC. Set it up or pick Windows Speech in Settings › Dictation."
            : null;

    /// <summary><paramref name="raw"/> when it is one of <paramref name="choices"/>, else <paramref name="fallback"/>.</summary>
    public static string Pick(string? raw, IReadOnlyList<(string Value, string Label)> choices, string fallback)
    {
        var value = raw?.Trim().ToLowerInvariant();
        return choices.Any(c => c.Value == value) ? value! : fallback;
    }

    /// <summary>The label of <paramref name="value"/> among <paramref name="choices"/>.</summary>
    public static string Label(string value, IReadOnlyList<(string Value, string Label)> choices) =>
        choices.FirstOrDefault(c => c.Value == value).Label ?? value;

    /// <summary>Normalizes a <c>[dictation_locale].language</c> setting value (<c>"auto"</c> or a BCP-47 tag).</summary>
    public static string NormalizeLanguage(string? raw)
    {
        var trimmed = raw?.Trim() ?? "";
        return trimmed.Length == 0 || string.Equals(trimmed, "auto", StringComparison.OrdinalIgnoreCase)
            ? "auto"
            : trimmed;
    }

    /// <summary>Short uppercase badge for the active dictation language (e.g., <c>EN</c>, <c>TR</c>).</summary>
    public static string LanguageBadge(string? language)
    {
        var normalized = NormalizeLanguage(language);
        if (string.Equals(normalized, "auto", StringComparison.OrdinalIgnoreCase))
        {
            var sys = CultureInfo.CurrentCulture.TwoLetterISOLanguageName;
            return string.IsNullOrWhiteSpace(sys) ? "AUTO" : sys.ToUpperInvariant();
        }
        var dash = normalized.IndexOfAny(['-', '_']);
        var code = dash > 0 ? normalized[..dash] : normalized;
        return code.Length > 4 ? code[..4].ToUpperInvariant() : code.ToUpperInvariant();
    }
}

/// <summary>How the Dictate hotkey starts and stops a recording.</summary>
public enum DictationHotkeyMode
{
    /// <summary>One press starts, the next stops.</summary>
    Toggle,
    /// <summary>Records while the key is held.</summary>
    Hold,
    /// <summary>Two quick presses start, one press stops.</summary>
    DoubleTap,
}

/// <summary>What happens to system audio while recording.</summary>
public enum DuckMode
{
    /// <summary>Nothing.</summary>
    Off,
    /// <summary>The volume is lowered.</summary>
    Duck,
    /// <summary>The output is muted.</summary>
    Mute,
}

/// <summary><c>[dictation]</c> as the app uses it.</summary>
public sealed record DictationSettings
{
    /// <summary>Whether Dictate runs.</summary>
    public bool Enabled { get; init; } = true;

    /// <summary>The engine value.</summary>
    public string Engine { get; init; } = DictationValues.SystemSpeech;

    /// <summary>The local model value.</summary>
    public string WhisperModel { get; init; } = "base";

    /// <summary>The hotkey mode.</summary>
    public DictationHotkeyMode HotkeyMode { get; init; } = DictationHotkeyMode.Toggle;

    /// <summary>The audio behaviour.</summary>
    public DuckMode Duck { get; init; } = DuckMode.Duck;

    /// <summary>Whether finished dictations are kept.</summary>
    public bool KeepHistory { get; init; } = true;

    /// <summary>Whether the target app picks the style.</summary>
    public bool AutoStyling { get; init; } = true;

    /// <summary>Dictation language from <c>[dictation_locale].language</c> (<c>"auto"</c> or a BCP-47 tag).</summary>
    public string Language { get; init; } = "auto";

    /// <summary>Tier 1 built-in developer vocabulary and TR/EN phonetic correction.</summary>
    public bool PhoneticCorrection { get; init; } = true;

    /// <summary>Harvest transient in-memory app context hints (never logged).</summary>
    public bool AutoContext { get; init; } = true;

    /// <summary>Tier 2 post-transcription AI cleanup mode.</summary>
    public string AiCleanup { get; init; } = "auto";

    /// <summary>Automatically download Large v3 Turbo in the background when hybrid mode is active.</summary>
    public bool AutoDownloadTurbo { get; init; } = true;

    /// <summary>Reads the settings through <paramref name="read"/> (a key to its TOML fragment, or null).</summary>
    public static DictationSettings Read(Func<string, string?> read)
    {
        ArgumentNullException.ThrowIfNull(read);
        bool Bool(string key, bool fallback) => read(key) is { } f && Toml.Bool(f) is { } b ? b : fallback;
        string? Str(string key) => read(key) is { } f ? Toml.String(f) : null;
        return new DictationSettings
        {
            Enabled = Bool("dictation.enabled", true),
            Engine = DictationValues.Pick(Str("dictation.engine"), DictationValues.Engines, DictationValues.SystemSpeech),
            WhisperModel = DictationValues.Pick(Str("dictation.whisper_model"), DictationValues.Models, "base"),
            HotkeyMode = ParseHotkeyMode(Str("dictation.hotkey_mode")),
            Duck = ParseDuck(Str("dictation.duck_audio")),
            KeepHistory = Bool("dictation.keep_history", true),
            AutoStyling = Bool("dictation.auto_styling", true),
            Language = DictationValues.NormalizeLanguage(Str("dictation_locale.language")),
            PhoneticCorrection = Bool("dictation_smart.phonetic_correction", true),
            AutoContext = Bool("dictation_smart.auto_context", true),
            AiCleanup = DictationValues.Pick(Str("dictation_smart.ai_cleanup"), DictationValues.AiCleanupModes, "auto"),
            AutoDownloadTurbo = Bool("dictation_smart.auto_download_turbo", true),
        };
    }

    /// <summary>The hotkey mode a setting value names; unknown is toggle.</summary>
    public static DictationHotkeyMode ParseHotkeyMode(string? raw) => raw?.Trim().ToLowerInvariant() switch
    {
        "hold" => DictationHotkeyMode.Hold,
        "double_tap" => DictationHotkeyMode.DoubleTap,
        _ => DictationHotkeyMode.Toggle,
    };

    /// <summary>The audio behaviour a setting value names; unknown is duck, the core's default.</summary>
    public static DuckMode ParseDuck(string? raw) => raw?.Trim().ToLowerInvariant() switch
    {
        "off" => DuckMode.Off,
        "mute" => DuckMode.Mute,
        _ => DuckMode.Duck,
    };
}

/// <summary>One saved dictation (camel case, as the core lists it). The text is the user's: never logged.</summary>
public sealed record DictationHistoryItem
{
    /// <summary>The stable id.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>The formatted text.</summary>
    [JsonPropertyName("text")]
    public string Text { get; set; } = "";

    /// <summary>The app it was dictated into.</summary>
    [JsonPropertyName("appId")]
    public string AppId { get; set; } = "";

    /// <summary>The style applied.</summary>
    [JsonPropertyName("style")]
    public string Style { get; set; } = "raw";

    /// <summary>The recording length.</summary>
    [JsonPropertyName("durationMs")]
    public long DurationMs { get; set; }

    /// <summary>Unix ms it was saved.</summary>
    [JsonPropertyName("createdAtMs")]
    public long CreatedAtMs { get; set; }
}

/// <summary>The answer of <c>format_text</c>.</summary>
/// <param name="Text">The formatted text.</param>
/// <param name="Style">The style the core applied.</param>
public sealed record FormattedDictation(
    [property: JsonPropertyName("text")] string Text,
    [property: JsonPropertyName("style")] string Style);

/// <summary>The answer of <c>history_add</c>.</summary>
/// <param name="Saved">Whether the core kept it (history off, or blank text, keeps nothing).</param>
/// <param name="Item">The saved item, or null.</param>
public sealed record DictationSaveAnswer(
    [property: JsonPropertyName("saved")] bool Saved,
    [property: JsonPropertyName("item")] DictationHistoryItem? Item);

/// <summary>The answer of <c>resolve_hints</c>.</summary>
/// <param name="ContextualStrings">Top hints capped for OS speech recognizers.</param>
/// <param name="WhisperPrompt">Bilingual prompt string for whisper.cpp.</param>
/// <param name="EffectiveTerms">Full prioritized term list.</param>
public sealed record DictationHintsAnswer(
    [property: JsonPropertyName("contextualStrings")] IReadOnlyList<string> ContextualStrings,
    [property: JsonPropertyName("whisperPrompt")] string WhisperPrompt,
    [property: JsonPropertyName("effectiveTerms")] IReadOnlyList<string> EffectiveTerms);

/// <summary>The answer of <c>ai_cleanup_run</c>.</summary>
/// <param name="UsedAi">Whether a model refined the text.</param>
/// <param name="Provider">Provider identifier when used.</param>
/// <param name="Text">Final formatted text.</param>
/// <param name="Style">Applied style.</param>
public sealed record DictationAiCleanupAnswer(
    [property: JsonPropertyName("usedAi")] bool UsedAi,
    [property: JsonPropertyName("provider")] string Provider,
    [property: JsonPropertyName("text")] string Text,
    [property: JsonPropertyName("style")] string Style);

/// <summary>The answer of <c>smart_status</c>.</summary>
/// <param name="PhoneticCorrection">Tier 1 enabled.</param>
/// <param name="AutoContext">Context harvesting enabled.</param>
/// <param name="AiCleanup">Configured cleanup mode.</param>
/// <param name="AutoDownloadTurbo">Auto-download Turbo in hybrid mode.</param>
/// <param name="ReplacementCount">Number of custom replacement rules.</param>
/// <param name="LocalAiAvailable">Whether a local AI engine is already ready.</param>
/// <param name="FlashAiAvailable">Whether Flash AI has a usable provider.</param>
public sealed record DictationSmartStatusAnswer(
    [property: JsonPropertyName("phoneticCorrection")] bool PhoneticCorrection,
    [property: JsonPropertyName("autoContext")] bool AutoContext,
    [property: JsonPropertyName("aiCleanup")] string AiCleanup,
    [property: JsonPropertyName("autoDownloadTurbo")] bool AutoDownloadTurbo,
    [property: JsonPropertyName("replacementCount")] int ReplacementCount,
    [property: JsonPropertyName("localAiAvailable")] bool LocalAiAvailable,
    [property: JsonPropertyName("flashAiAvailable")] bool FlashAiAvailable);

/// <summary>Reads the core's Dictation answers and writes its commands, with no reflection (NativeAOT).</summary>
public static class DictationJson
{
    /// <summary><c>format_text</c> for a transcript and its target app.</summary>
    public static string Format(string text, string appId, string? styleOverride = null, string? language = null, IReadOnlyList<string>? contextTerms = null) => FocusJson.Command("format_text", w =>
    {
        w.WriteString("text", text);
        w.WriteString("app_id", appId);
        if (styleOverride is not null)
        {
            w.WriteString("style_override", styleOverride);
        }
        if (!string.IsNullOrWhiteSpace(language))
        {
            w.WriteString("language", language);
        }
        if (contextTerms is { Count: > 0 })
        {
            w.WriteStartArray("context_terms");
            foreach (var term in contextTerms)
            {
                w.WriteStringValue(term);
            }
            w.WriteEndArray();
        }
    });

    /// <summary><c>resolve_hints</c>.</summary>
    public static string ResolveHints(string appId, string language, IReadOnlyList<string> contextTerms) => FocusJson.Command("resolve_hints", w =>
    {
        w.WriteString("app_id", appId);
        w.WriteString("language", language);
        w.WriteStartArray("context_terms");
        foreach (var term in contextTerms)
        {
            w.WriteStringValue(term);
        }
        w.WriteEndArray();
    });

    /// <summary><c>ai_cleanup_run</c>.</summary>
    public static string AiCleanupRun(string text, string appId, string language, string style, IReadOnlyList<string> contextTerms, bool localOnly) => FocusJson.Command("ai_cleanup_run", w =>
    {
        w.WriteString("text", text);
        w.WriteString("app_id", appId);
        w.WriteString("language", language);
        w.WriteString("style", style);
        w.WriteBoolean("local_only", localOnly);
        w.WriteStartArray("context_terms");
        foreach (var term in contextTerms)
        {
            w.WriteStringValue(term);
        }
        w.WriteEndArray();
    });

    /// <summary><c>history_add</c>.</summary>
    public static string HistoryAdd(string text, string appId, string style, long durationMs) => FocusJson.Command("history_add", w =>
    {
        w.WriteString("text", text);
        w.WriteString("app_id", appId);
        w.WriteString("style", style);
        w.WriteNumber("duration_ms", durationMs);
    });

    /// <summary><c>history_list</c>.</summary>
    public static string HistoryList(int? limit = null) => FocusJson.Command("history_list", w =>
    {
        if (limit is { } n)
        {
            w.WriteNumber("limit", n);
        }
    });

    /// <summary><c>history_delete</c>.</summary>
    public static string HistoryDelete(string id) => FocusJson.Command("history_delete", w => w.WriteString("id", id));

    /// <summary>A command with only its op (<c>history_clear</c>, <c>default_vocabulary</c>).</summary>
    public static string Op(string op) => FocusJson.Op(op);

    /// <summary>A <c>format_text</c> answer.</summary>
    public static FormattedDictation Formatted(string json) =>
        JsonSerializer.Deserialize(json, DictationJsonContext.Default.FormattedDictation) ?? new FormattedDictation("", "raw");

    /// <summary>A <c>history_add</c> answer.</summary>
    public static DictationSaveAnswer Saved(string json) =>
        JsonSerializer.Deserialize(json, DictationJsonContext.Default.DictationSaveAnswer) ?? new DictationSaveAnswer(false, null);

    /// <summary>A <c>history_list</c> answer.</summary>
    public static IReadOnlyList<DictationHistoryItem> History(string json) =>
        JsonSerializer.Deserialize(json, DictationJsonContext.Default.ListDictationHistoryItem) ?? [];

    /// <summary>A <c>default_vocabulary</c> answer.</summary>
    public static IReadOnlyList<string> Vocabulary(string json) =>
        JsonSerializer.Deserialize(json, DictationJsonContext.Default.ListString) ?? [];

    /// <summary>A <c>resolve_hints</c> answer.</summary>
    public static DictationHintsAnswer Hints(string json) =>
        JsonSerializer.Deserialize(json, DictationJsonContext.Default.DictationHintsAnswer) ?? new DictationHintsAnswer([], "", []);

    /// <summary>An <c>ai_cleanup_run</c> answer.</summary>
    public static DictationAiCleanupAnswer AiCleanup(string json) =>
        JsonSerializer.Deserialize(json, DictationJsonContext.Default.DictationAiCleanupAnswer) ?? new DictationAiCleanupAnswer(false, "", "", "raw");

    /// <summary>A <c>smart_status</c> answer.</summary>
    public static DictationSmartStatusAnswer SmartStatus(string json) =>
        JsonSerializer.Deserialize(json, DictationJsonContext.Default.DictationSmartStatusAnswer) ?? new DictationSmartStatusAnswer(true, true, "auto", true, 0, false, false);
}

/// <summary>The source-generated serializer for the Dictation payloads.</summary>
[JsonSerializable(typeof(FormattedDictation))]
[JsonSerializable(typeof(DictationSaveAnswer))]
[JsonSerializable(typeof(DictationHintsAnswer))]
[JsonSerializable(typeof(DictationAiCleanupAnswer))]
[JsonSerializable(typeof(DictationSmartStatusAnswer))]
[JsonSerializable(typeof(List<DictationHistoryItem>))]
[JsonSerializable(typeof(List<string>))]
internal sealed partial class DictationJsonContext : JsonSerializerContext;

/// <summary>The waveform pill's place: the same top-centre dock and size as the Read Aloud pill, so the HUDs match.</summary>
public static class DictationPill
{
    /// <summary>The pill's rectangle in pixels inside <paramref name="area"/> (x, y, width, height) at <paramref name="scale"/>.</summary>
    public static (int X, int Y, int Width, int Height) Bounds((int X, int Y, int Width, int Height) area, double scale)
    {
        var b = Flash.Kit.Speech.ReadAloudModel.TopCenterBounds(new Flash.Kit.Speech.ReadAloudBounds(area.X, area.Y, area.Width, area.Height), scale);
        return (b.X, b.Y, b.Width, b.Height);
    }

    /// <summary>The capsule pill's rectangle in physical pixels inside <paramref name="area"/> at <paramref name="scale"/>.</summary>
    /// <param name="area">The work area of the monitor.</param>
    /// <param name="scale">The monitor's scale.</param>
    /// <param name="topInset">Pixels at the top of the area that the desktop shell (the top bar or the island) holds.</param>
    public static (int X, int Y, int Width, int Height) CapsuleBounds((int X, int Y, int Width, int Height) area, double scale, int topInset = 0)
    {
        var s = scale > 0 ? scale : 1.0;
        var width = (int)Math.Round(FlashTokens.Dictation.PillWidth * s);
        var height = (int)Math.Round(FlashTokens.Dictation.PillHeight * s);
        var margin = (int)Math.Round(FlashTokens.Space.L * s);
        var x = area.X + Math.Max(0, (area.Width - width) / 2);
        var y = area.Y + Math.Max(0, topInset) + margin;
        return (x, y, width, height);
    }

    /// <summary>Symmetrically weighted waveform bar height in DIPs for <paramref name="level"/> (<c>0..1</c>).</summary>
    public static double BarHeight(double level, int index, int count, bool breathing = false)
    {
        var min = FlashTokens.Dictation.BarMinHeight;
        var max = FlashTokens.Dictation.BarMaxHeight;
        var n = Math.Max(1, count);
        var center = (n - 1) / 2.0;
        var dist = center > 0 ? Math.Abs(index - center) / center : 0.0;
        var envelope = Math.Max(0.22, 1.0 - (dist * 0.72));
        var amp = breathing ? 0.35 + (0.25 * Math.Sin((index * 0.65) + (level * Math.PI * 2.0))) : Math.Clamp(level, 0.0, 1.0);
        return min + ((max - min) * envelope * Math.Clamp(amp, 0.0, 1.0));
    }

    /// <summary>What the pill reads for a style.</summary>
    public static string StyleBadge(string style) => DictationValues.Label(style, DictationValues.Styles);
}

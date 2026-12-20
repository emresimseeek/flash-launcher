using Flash.Core;
using Flash.Kit.Dictation;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Dictation: the engine and its local models, the hotkey mode, audio ducking, per-app styling, the custom
/// vocabulary on top of the built-in terms, and the local history. Settings writes go through the core, which
/// checks them; history text is the user's and is never logged.
/// </summary>
public sealed class DictationPageModel : PageModel
{
    /// <summary>The sections whose change reloads this model (a DictationChanged event reloads "dictation" too).</summary>
    public static IReadOnlyList<string> Sections { get; } = ["dictation", "dictation_locale", "dictation_smart"];

    /// <summary>How many history items the page lists.</summary>
    public const int HistoryLimit = 100;

    private readonly SettingsServices _services;

    /// <summary>A model over the core and the app's model folder.</summary>
    public DictationPageModel(ICoreClient core, SettingsServices services) : base(core)
    {
        _services = services;
        if (services.WhisperModels is { } models)
        {
            models.Changed += OnModelsChanged;
        }
    }

    /// <summary>The settings now.</summary>
    public DictationSettings Settings { get; private set; } = new();

    /// <summary>The hotkey mode's setting value.</summary>
    public string HotkeyModeValue => Settings.HotkeyMode switch
    {
        DictationHotkeyMode.Hold => "hold",
        DictationHotkeyMode.DoubleTap => "double_tap",
        _ => "toggle",
    };

    /// <summary>The audio behaviour's setting value.</summary>
    public string DuckValue => Settings.Duck switch
    {
        DuckMode.Off => "off",
        DuckMode.Mute => "mute",
        _ => "duck",
    };

    /// <summary>The built-in technical terms.</summary>
    public IReadOnlyList<string> DefaultVocabulary { get; private set; } = [];

    /// <summary>The user's own terms.</summary>
    public IReadOnlyList<string> Vocabulary { get; private set; } = [];

    /// <summary>Per-app style rules, sorted by app id.</summary>
    public IReadOnlyList<AppRule> AppStyles { get; private set; } = [];

    /// <summary>Custom heard-to-replacement rules, sorted by heard phrase.</summary>
    public IReadOnlyList<AppRule> Replacements { get; private set; } = [];

    /// <summary>The newest dictations first.</summary>
    public IReadOnlyList<DictationHistoryItem> History { get; private set; } = [];

    /// <summary>The local models, or null when the app has none.</summary>
    public WhisperModelManager? Models => _services.WhisperModels;

    /// <summary>The whisper.cpp program Local Whisper would run, or null.</summary>
    public string? LocalWhisperBinary => _services.LocalWhisperBinary();

    /// <summary>The line about the chosen engine.</summary>
    public string EngineNote => Settings.Engine switch
    {
        DictationValues.WhisperLocal => LocalWhisperNote(LocalWhisperBinary, Models is { } m && m.IsInstalled(Settings.WhisperModel)),
        DictationValues.HybridWhisper => LocalWhisperBinary is null
            ? "Uses Windows Speech now; place whisper-cli.exe beside Flash or in the model folder to enable Whisper Turbo refinement."
            : Models is { } hm && hm.IsInstalled(DictationValues.TurboModel)
                ? "Ready: Windows Speech answers instantly and Whisper Large v3 Turbo refines locally."
                : "Windows Speech runs immediately; Large v3 Turbo downloads automatically when enabled.",
        DictationValues.AppleOnDevice => "Strictly on-device speech recognition: refuses online fallback when an offline language pack is unavailable.",
        _ => "Uses the Windows speech recognizer (allows online fallback if an offline pack is unavailable in Settings › Privacy & security › Speech).",
    };

    /// <summary>The Local Whisper line: what is missing, or where the program is. Audio stays on this PC either way.</summary>
    public static string LocalWhisperNote(string? binary, bool modelInstalled) => (binary, modelInstalled) switch
    {
        (_, false) => LocalWhisperEngine.MissingModelText,
        (null, _) => LocalWhisperEngine.MissingBinaryText,
        _ => $"Ready: runs {Path.GetFileName(binary)} on this PC. Recordings are deleted right after they are transcribed.",
    };

    /// <summary>Compact status summary line for the top readiness card.</summary>
    public string ReadinessSummary
    {
        get
        {
            var engineLabel = DictationValues.Label(Settings.Engine, DictationValues.Engines);
            var langLabel = DictationValues.Label(Settings.Language, DictationValues.Languages);
            var modelNote = Settings.Engine == DictationValues.WhisperLocal
                ? LocalWhisperBinary is null ? "whisper-cli.exe not found" : Models is { } m && m.IsInstalled(Settings.WhisperModel) ? $"Model {Settings.WhisperModel} installed" : $"Model {Settings.WhisperModel} not downloaded"
                : "System speech ready";
            return $"{engineLabel} · {langLabel} · {modelNote}";
        }
    }

    /// <inheritdoc />
    public override void Reload()
    {
        Settings = DictationSettings.Read(Read);
        Vocabulary = Read("dictation.vocabulary") is { } v && Toml.StringArray(v) is { } list ? list : [];
        AppStyles = (Read("dictation.app_styles") is { } s ? Toml.StringMap(s) : null)?
            .Select(p => new AppRule(p.Key, p.Value))
            .OrderBy(r => r.AppId, StringComparer.OrdinalIgnoreCase)
            .ToList() ?? [];
        Replacements = (Read("dictation_smart.replacements") is { } rep ? Toml.StringMap(rep) : null)?
            .Select(p => new AppRule(p.Key, p.Value))
            .OrderBy(r => r.AppId, StringComparer.OrdinalIgnoreCase)
            .ToList() ?? [];
        try
        {
            if (DefaultVocabulary.Count == 0)
            {
                DefaultVocabulary = DictationJson.Vocabulary(Core.DictationCommandJson(DictationJson.Op("default_vocabulary")));
            }
            History = DictationJson.History(Core.DictationCommandJson(DictationJson.HistoryList(HistoryLimit)));
        }
        catch (FlashException e)
        {
            AppLog.Warn($"dictation page not read kind={e.Kind}");
        }
        RaiseChanged();
    }

    /// <summary>Turns Dictate on or off.</summary>
    public void SetEnabled(bool on) => WriteBool("enabled", "dictation.enabled", on);

    /// <summary>Picks the engine.</summary>
    public void SetEngine(string engine) => WriteChoice("engine", "dictation.engine", engine, DictationValues.Engines);

    /// <summary>Picks the local model.</summary>
    public void SetWhisperModel(string model) => WriteChoice("engine", "dictation.whisper_model", model, DictationValues.Models);

    /// <summary>Sets the dictation language (<c>[dictation_locale].language</c>: <c>"auto"</c> or a BCP-47 tag).</summary>
    public void SetLanguage(string language)
    {
        var normalized = DictationValues.NormalizeLanguage(language);
        _ = Write("language", () => Core.SetSetting("dictation_locale.language", Toml.Quote(normalized)));
    }

    /// <summary>Picks the hotkey mode.</summary>
    public void SetHotkeyMode(string mode) => WriteChoice("hotkey", "dictation.hotkey_mode", mode, DictationValues.HotkeyModes);

    /// <summary>Picks the audio behaviour.</summary>
    public void SetDuck(string mode) => WriteChoice("duck", "dictation.duck_audio", mode, DictationValues.DuckModes);

    /// <summary>Keeps history or not.</summary>
    public void SetKeepHistory(bool on) => WriteBool("history", "dictation.keep_history", on);

    /// <summary>Styles by target app or not.</summary>
    public void SetAutoStyling(bool on) => WriteBool("styling", "dictation.auto_styling", on);

    /// <summary>Turns Tier 1 phonetic/technical correction on or off.</summary>
    public void SetPhoneticCorrection(bool on) => WriteBool("smart", "dictation_smart.phonetic_correction", on);

    /// <summary>Turns transient RAM-only app context hints on or off.</summary>
    public void SetAutoContext(bool on) => WriteBool("smart", "dictation_smart.auto_context", on);

    /// <summary>Picks the Tier 2 AI cleanup mode.</summary>
    public void SetAiCleanup(string mode) => WriteChoice("smart", "dictation_smart.ai_cleanup", mode, DictationValues.AiCleanupModes);

    /// <summary>Turns background Turbo model download in hybrid mode on or off.</summary>
    public void SetAutoDownloadTurbo(bool on) => WriteBool("smart", "dictation_smart.auto_download_turbo", on);

    /// <summary>Adds or updates a custom <c>heard -&gt; replacement</c> correction rule.</summary>
    public bool SetReplacement(string heard, string replacement)
    {
        var key = heard.Trim();
        var val = replacement.Trim();
        if (key.Length == 0 || val.Length == 0)
        {
            return false;
        }
        var map = Replacements.ToDictionary(r => r.AppId, r => r.Value, StringComparer.Ordinal);
        map[key] = val;
        return Write("replacements", () => Core.SetSetting("dictation_smart.replacements", Toml.Map(map)));
    }

    /// <summary>Removes a custom replacement rule.</summary>
    public bool RemoveReplacement(string heard)
    {
        var map = Replacements.Where(r => r.AppId != heard).ToDictionary(r => r.AppId, r => r.Value, StringComparer.Ordinal);
        return Write("replacements", () => Core.SetSetting("dictation_smart.replacements", Toml.Map(map)));
    }

    /// <summary>Adds a custom term; blank, repeated or built-in terms are not added twice.</summary>
    public bool AddTerm(string term)
    {
        var t = term.Trim();
        if (t.Length == 0 || Vocabulary.Contains(t, StringComparer.OrdinalIgnoreCase))
        {
            return false;
        }
        var next = Vocabulary.Append(t).ToList();
        return Write("vocabulary", () => Core.SetSetting("dictation.vocabulary", Toml.Array(next)));
    }

    /// <summary>Removes a custom term.</summary>
    public bool RemoveTerm(string term)
    {
        var next = Vocabulary.Where(v => !string.Equals(v, term, StringComparison.Ordinal)).ToList();
        return Write("vocabulary", () => Core.SetSetting("dictation.vocabulary", Toml.Array(next)));
    }

    /// <summary>Sets one app's style; blank app ids are ignored.</summary>
    public bool SetAppStyle(string appId, string style)
    {
        var id = appId.Trim();
        if (id.Length == 0)
        {
            return false;
        }
        var map = AppStyles.ToDictionary(r => r.AppId, r => r.Value, StringComparer.Ordinal);
        map[id] = DictationValues.Pick(style, DictationValues.Styles, "raw");
        return Write("styles", () => Core.SetSetting("dictation.app_styles", Toml.Map(map)));
    }

    /// <summary>Removes one app's style.</summary>
    public bool RemoveAppStyle(string appId)
    {
        var map = AppStyles.Where(r => r.AppId != appId).ToDictionary(r => r.AppId, r => r.Value, StringComparer.Ordinal);
        return Write("styles", () => Core.SetSetting("dictation.app_styles", Toml.Map(map)));
    }

    /// <summary>Copies a history item's text.</summary>
    public void Copy(int index)
    {
        if (index >= 0 && index < History.Count)
        {
            _services.CopyText(History[index].Text);
        }
    }

    /// <summary>Pastes a history item's text into the app in front.</summary>
    public void Paste(int index)
    {
        if (index >= 0 && index < History.Count)
        {
            _services.PasteText(History[index].Text);
        }
    }

    /// <summary>Deletes a history item.</summary>
    public bool DeleteHistory(int index) =>
        index >= 0 && index < History.Count
        && Write("history", () => Core.DictationCommandJson(DictationJson.HistoryDelete(History[index].Id)));

    /// <summary>Deletes every history item.</summary>
    public bool ClearHistory() => Write("history", () => Core.DictationCommandJson(DictationJson.Op("history_clear")));

    /// <summary>Downloads a local model (user-initiated; the only network use of Dictation).</summary>
    public async Task DownloadModel(string model)
    {
        if (Models is not { } models)
        {
            return;
        }
        var ok = await models.DownloadAsync(model).ConfigureAwait(true);
        SetError("model", ok ? null : "The model could not be downloaded. Check the connection and try again.");
        RaiseChanged();
    }

    /// <summary>Deletes a local model.</summary>
    public void DeleteModel(string model)
    {
        if (Models is { } models)
        {
            SetError("model", models.Delete(model) || !models.IsInstalled(model) ? null : "The model file could not be removed.");
            RaiseChanged();
        }
    }

    private void OnModelsChanged()
    {
        if (Disposed)
        {
            _services.WhisperModels!.Changed -= OnModelsChanged;
            return;
        }
        RaiseChanged();
    }

    /// <inheritdoc />
    protected override void Released()
    {
        if (_services.WhisperModels is { } models)
        {
            models.Changed -= OnModelsChanged;
        }
    }

    private void WriteChoice(string control, string key, string value, IReadOnlyList<(string Value, string Label)> choices) =>
        Write(control, () => Core.SetSetting(key, Toml.Quote(DictationValues.Pick(value, choices, choices[0].Value))));

    private void WriteBool(string control, string key, bool on) => Write(control, () => Core.SetSetting(key, on ? "true" : "false"));
}

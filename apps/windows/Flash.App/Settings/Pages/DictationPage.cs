using Flash.Kit.Dictation;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Dictation: on or off, the engine and its local models, the hotkey mode, audio while dictating, per-app
/// styles, the custom vocabulary and the local history. Built in code from the page model; every look comes
/// from the settings styles and tokens.
/// </summary>
internal sealed partial class DictationPage : UserControl
{
    private readonly DictationPageModel _model;
    private readonly StackPanel _body = new();

    public DictationPage(SettingsPageHost host, DictationPageModel model)
    {
        _ = host;
        _model = model;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        var s = _model.Settings;
        _body.Children.Clear();
        _body.Children.Add(Card(
            Row("Dictate", Switch(s.Enabled, "Dictate", _model.SetEnabled, "flash.settings.dictation.enabled"),
                _model.ErrorOf("enabled") is { } e ? Error(e) : Note("Dictate types where the cursor is; Dictate to Note saves a new note. Spoken text is never logged.")),
            Row("Readiness", Note(_model.ReadinessSummary),
                Note("Audio and transcripts stay private and are never logged."))));

        _body.Children.Add(Heading("Engine"));
        _body.Children.Add(EngineCard());

        _body.Children.Add(Heading("Smart recognition"));
        _body.Children.Add(SmartCard());

        _body.Children.Add(Heading("Hotkey and audio"));
        _body.Children.Add(Card(
            Row("Hotkey mode", Choices("dictationHotkey", DictationValues.HotkeyModes, _model.HotkeyModeValue, _model.SetHotkeyMode, "flash.settings.dictation.hotkey"),
                _model.ErrorOf("hotkey") is { } h ? Error(h) : Note("Toggle: press to start and again to stop. Hold: record while held. Double-Tap: press twice quickly to start.")),
            Row("System audio", Choices("dictationDuck", DictationValues.DuckModes, _model.DuckValue, _model.SetDuck, "flash.settings.dictation.duck"),
                _model.ErrorOf("duck") is { } d ? Error(d) : Note("Lowered or muted while you speak, and always put back exactly as it was."))));

        _body.Children.Add(Heading("Styling"));
        _body.Children.Add(StylesCard());

        _body.Children.Add(Heading("Vocabulary"));
        _body.Children.Add(VocabularyCard());

        _body.Children.Add(Heading("Custom replacements"));
        _body.Children.Add(ReplacementsCard());

        _body.Children.Add(Heading("History"));
        _body.Children.Add(HistoryCard());
    }

    private UIElement EngineCard()
    {
        var s = _model.Settings;
        var rows = new List<UIElement>
        {
            Row("Engine", Choices("dictationEngine", DictationValues.Engines, s.Engine, _model.SetEngine, "flash.settings.dictation.engine"),
                _model.ErrorOf("engine") is { } e ? Error(e) : Note(_model.EngineNote)),
            Row("Language", LanguagePicker(s.Language),
                _model.ErrorOf("language") is { } langErr
                    ? Error(langErr)
                    : Note("Auto follows the system locale, or pick a specific BCP-47 language tag (stored in [dictation_locale].language).")),
        };
        if (_model.Models is { } models)
        {
            rows.Add(Row("Local model", Choices("dictationModel",
                DictationValues.Models.Select(m => (m.Value, $"{m.Label} ({WhisperModelManager.SizeMb(m.Value)} MB)")).ToList(),
                s.WhisperModel, _model.SetWhisperModel, "flash.settings.dictation.model")));
            var model = s.WhisperModel;
            var action = models.IsDownloading(model)
                ? Button("Cancel", () => models.CancelDownload(model), automationId: "flash.settings.dictation.model-cancel")
                : models.IsInstalled(model)
                    ? Button("Delete Model", () => _model.DeleteModel(model), automationId: "flash.settings.dictation.model-delete")
                    : Button("Download", () => _ = Download(model), primary: true, automationId: "flash.settings.dictation.model-download");
            rows.Add(Row(models.StatusLine(model), action,
                _model.ErrorOf("model") is { } m ? Error(m) : Note("Models are saved under %LOCALAPPDATA%\\Flash\\models\\whisper and downloaded only when you press Download.")));
        }
        return Card(rows.ToArray());
    }

    private UIElement LanguagePicker(string current)
    {
        var combo = SettingsUi.Combo();
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(combo, "flash.settings.dictation.language");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(combo, "Dictation language");
        var options = DictationValues.Languages.ToList();
        if (!options.Any(o => string.Equals(o.Value, current, StringComparison.OrdinalIgnoreCase)))
        {
            options.Add((current, current));
        }
        var selectedIndex = 0;
        for (var i = 0; i < options.Count; i++)
        {
            combo.Items.Add(new ComboBoxItem { Content = options[i].Label, Tag = options[i].Value });
            if (string.Equals(options[i].Value, current, StringComparison.OrdinalIgnoreCase))
            {
                selectedIndex = i;
            }
        }
        combo.SelectedIndex = selectedIndex;
        combo.SelectionChanged += (_, _) =>
        {
            if (combo.SelectedItem is ComboBoxItem { Tag: string tag }
                && !string.Equals(tag, _model.Settings.Language, StringComparison.OrdinalIgnoreCase))
            {
                _model.SetLanguage(tag);
            }
        };
        return combo;
    }

    private async Task Download(string model)
    {
        try
        {
            await _model.DownloadModel(model).ConfigureAwait(true);
        }
        catch (InvalidOperationException e)
        {
            AppLog.Warn($"model download failed type={e.GetType().Name}");
        }
    }

    private UIElement StylesCard()
    {
        var rules = _model.AppStyles;
        var list = List(rules.Count, i => (rules[i].AppId, DictationValues.Label(rules[i].Value, DictationValues.Styles), false), "flash.settings.dictation.styles");
        var app = Field("", "App id (winword.exe)", "flash.settings.dictation.style-app");
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(rules.Count == 0 ? Note("No rules.") : list);
        stack.Children.Add(app);
        var style = Choices("dictationNewStyle", DictationValues.Styles, "formal", _ => { }, "flash.settings.dictation.style-choice");
        style.HorizontalAlignment = HorizontalAlignment.Left;
        stack.Children.Add(style);
        stack.Children.Add(Buttons(
            Button("Add Rule", () => _model.SetAppStyle(app.Text, CheckedValue(style, DictationValues.Styles, "formal")), automationId: "flash.settings.dictation.style-add"),
            Button("Remove", () =>
            {
                if (list.SelectedIndex >= 0 && list.SelectedIndex < rules.Count)
                {
                    _model.RemoveAppStyle(rules[list.SelectedIndex].AppId);
                }
            }, automationId: "flash.settings.dictation.style-remove")));
        stack.Children.Add(Error(_model.ErrorOf("styles")));
        return Card(
            Row("Style by app", Switch(_model.Settings.AutoStyling, "Style by app", _model.SetAutoStyling, "flash.settings.dictation.auto-styling"),
                Note("Mail and documents get Formal, chat Casual, terminals and editors Code. Rules below win.")),
            stack);
    }

    private UIElement VocabularyCard()
    {
        var terms = _model.Vocabulary;
        var builtIn = _model.DefaultVocabulary;
        var list = List(terms.Count, i => (terms[i], null, false), "flash.settings.dictation.vocabulary");
        var field = Field("", "Term (Kubernetes)", "flash.settings.dictation.term");
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Note(builtIn.Count == 0
            ? "Your terms are spelled exactly as written here."
            : $"{builtIn.Count} technical terms are built in ({string.Join(", ", builtIn.Take(6))}…). Add your own below."));
        stack.Children.Add(terms.Count == 0 ? Note("No custom terms.") : list);
        stack.Children.Add(Buttons(
            field,
            Button("Add", () => _model.AddTerm(field.Text), automationId: "flash.settings.dictation.term-add"),
            Button("Remove", () =>
            {
                if (list.SelectedIndex >= 0 && list.SelectedIndex < terms.Count)
                {
                    _model.RemoveTerm(terms[list.SelectedIndex]);
                }
            }, automationId: "flash.settings.dictation.term-remove")));
        stack.Children.Add(Error(_model.ErrorOf("vocabulary")));
        return Card(stack);
    }

    private UIElement HistoryCard()
    {
        var items = _model.History;
        var list = List(items.Count, i => (items[i].Text, Caption(items[i]), false), "flash.settings.dictation.history");
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(items.Count == 0 ? Note("No dictations yet.") : list);
        stack.Children.Add(Buttons(
            Button("Copy Text", () => _model.Copy(list.SelectedIndex), automationId: "flash.settings.dictation.history-copy"),
            Button("Paste Text", () => _model.Paste(list.SelectedIndex), automationId: "flash.settings.dictation.history-paste"),
            Button("Delete Entry", () => _model.DeleteHistory(list.SelectedIndex), automationId: "flash.settings.dictation.history-delete"),
            Button("Clear All", () => _model.ClearHistory(), automationId: "flash.settings.dictation.history-clear")));
        stack.Children.Add(Error(_model.ErrorOf("history")));
        return Card(
            Row("Keep history", Switch(_model.Settings.KeepHistory, "Keep history", _model.SetKeepHistory, "flash.settings.dictation.keep-history"),
                Note("Kept only on this PC.")),
            stack);
    }

    private static string Caption(DictationHistoryItem item)
    {
        var app = item.AppId.Length > 0 ? item.AppId : "Note";
        var seconds = Math.Max(1, item.DurationMs / 1000);
        return $"{app} · {DictationValues.Label(item.Style, DictationValues.Styles)} · {seconds} s";
    }

    private UIElement SmartCard()
    {
        var s = _model.Settings;
        return Card(
            Row("Smart tech & phonetic fixes", Switch(s.PhoneticCorrection, "Smart tech & phonetic fixes", _model.SetPhoneticCorrection, "flash.settings.dictation.smart-phonetic"),
                Note("220+ built-in dev terms plus Turkish/English phonetic corrections (Nginx, cache, Layer 1).")),
            Row("Auto context hints", Switch(s.AutoContext, "Auto context hints", _model.SetAutoContext, "flash.settings.dictation.smart-context"),
                Note("Uses the active app name in memory to bias technical recognition (never logged).")),
            Row("AI cleanup", Choices("dictationAiCleanup", DictationValues.AiCleanupModes, s.AiCleanup, _model.SetAiCleanup, "flash.settings.dictation.smart-ai"),
                _model.ErrorOf("smart") is { } err ? Error(err) : Note("Auto uses an already-running local AI engine and falls back cleanly to Tier 1.")),
            Row("Auto-download Base model (142 MB)", Switch(s.AutoDownloadTurbo, "Auto-download Base model (142 MB)", _model.SetAutoDownloadTurbo, "flash.settings.dictation.smart-turbo"),
                Note("Silently downloads Base (142 MB) when Smart Hybrid is selected.")));
    }

    private UIElement ReplacementsCard()
    {
        var rules = _model.Replacements;
        var list = List(rules.Count, i => (rules[i].AppId, $"→ {rules[i].Value}", false), "flash.settings.dictation.replacements");
        var heard = Field("", "Heard (enciniks)", "flash.settings.dictation.replacement-heard");
        var target = Field("", "Replacement (Nginx)", "flash.settings.dictation.replacement-target");
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(rules.Count == 0 ? Note("No custom replacements.") : list);
        stack.Children.Add(heard);
        stack.Children.Add(target);
        stack.Children.Add(Buttons(
            Button("Add Rule", () => _model.SetReplacement(heard.Text, target.Text), automationId: "flash.settings.dictation.replacement-add"),
            Button("Remove", () =>
            {
                if (list.SelectedIndex >= 0 && list.SelectedIndex < rules.Count)
                {
                    _model.RemoveReplacement(rules[list.SelectedIndex].AppId);
                }
            }, automationId: "flash.settings.dictation.replacement-remove")));
        stack.Children.Add(Error(_model.ErrorOf("replacements")));
        return Card(stack);
    }
}

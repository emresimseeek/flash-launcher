using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Settings;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.Windows.Storage.Pickers;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Presets &amp; Commands: every built-in and custom preset with search, each opening the Preset Editor dialog
/// (title, prompt, provider and model override, slug, output mode, hotkey); a built-in opens as a copy. Import and
/// Export go through the system file pickers.
/// </summary>
internal sealed partial class AiPage
{
    private readonly StackPanel _presetRows = new();
    private readonly TextBlock _presetLine = StatusLine();
    private TextBox? _presetSearch;
    private string _presetShape = "";
    private bool _editorOpen;

    private void BuildPresets(StackPanel panel)
    {
        _presetSearch = Field("", "Search presets or /slug", "flash.settings.ai.presets.search");
        _presetSearch.TextChanged += (_, _) =>
        {
            _presetShape = "";
            RefreshPresets();
        };
        var tools = FieldWithActions(
            _presetSearch,
            Button("New Preset", () => _ = EditPresetAsync(null), primary: true, automationId: "flash.settings.ai.presets.new"),
            Button("Import…", () => _ = ImportAsync(), automationId: "flash.settings.ai.import"),
            Button("Export…", () => _ = ExportAsync(), automationId: "flash.settings.ai.export"));
        panel.Children.Add(Heading("Presets"));
        panel.Children.Add(Card(
            StackedRow("Find or Add", Note("Presets run from the launcher, Quick AI, the Selection AI palette and /slug in AI Chat. Prompts use {selection}, {clipboard} and {argument}."), tools),
            _presetRows));
        panel.Children.Add(_presetLine);
    }

    private void RefreshPresets()
    {
        if (_presetSearch is null)
        {
            return;
        }
        var presets = _model.Presets(_presetSearch.Text);
        var shape = string.Join(',', presets.Select(p => $"{p.Id}:{p.Title}:{p.Slug}:{p.Provider}:{p.Model}:{p.OutputMode}:{_model.PresetHotkey(p.Id)?.Canonical}"));
        if (shape != _presetShape)
        {
            _presetShape = shape;
            _presetRows.Children.Clear();
            foreach (var preset in presets)
            {
                _presetRows.Children.Add(new Border { Style = StyleOf("SettingsDivider") });
                _presetRows.Children.Add(PresetRow(preset));
            }
            if (presets.Count == 0)
            {
                _presetRows.Children.Add(new Border { Style = StyleOf("SettingsDivider") });
                _presetRows.Children.Add(Row("No presets match", null, Note("Clear the search, or add a preset.")));
            }
        }
        SetLine(_presetLine, _model.ErrorOf("transfer") ?? _model.ErrorOf("commands"), "FlashStatusDangerBrush");
    }

    private Grid PresetRow(AiCommand preset)
    {
        var parts = new List<string> { preset.IsBuiltin ? "Built in" : "Custom" };
        if (preset.Slug.Length > 0)
        {
            parts.Add("/" + preset.Slug);
        }
        parts.Add(preset.Model.Length > 0 ? preset.Model : "Default model");
        parts.Add(AiValues.OutputModes.FirstOrDefault(m => m.Value == AiValues.OutputMode(preset.OutputMode)).Label);
        if (_model.PresetHotkey(preset.Id) is { } combo)
        {
            parts.Add(combo.Canonical);
        }
        var actions = preset.IsBuiltin
            ? Buttons(Button("Duplicate", () => _ = EditPresetAsync(preset with { Id = "", Title = preset.Title + " Copy", IsBuiltin = false }), automationId: $"flash.settings.ai.presets.duplicate.{preset.Id}"))
            : Buttons(
                Button("Edit", () => _ = EditPresetAsync(preset), automationId: $"flash.settings.ai.presets.edit.{preset.Id}"),
                Button("Delete Preset", () => _ = DeletePresetAsync(preset), automationId: $"flash.settings.ai.presets.delete.{preset.Id}"));
        var row = Row(preset.Title, actions, Note(string.Join(" · ", parts)));
        AutomationProperties.SetAutomationId(row, $"flash.settings.ai.preset.{preset.Id}");
        return row;
    }

    // The Preset Editor: one dialog with every field of a preset; Save writes it through the core's checks.
    private async Task EditPresetAsync(AiCommand? preset)
    {
        if (_editorOpen || XamlRoot is null)
        {
            return;
        }
        _editorOpen = true;
        try
        {
            var draft = preset ?? new AiCommand { OutputMode = AiValues.OutputInline };
            var title = Field(draft.Title, "Title, like Make It Shorter", "flash.settings.ai.editor.title");
            var prompt = Multiline(draft.Prompt, "Prompt, like Shorten this text: {selection}", "flash.settings.ai.editor.prompt");
            var providers = new List<(string Value, string Label)> { ("", "Default (Quick AI route)") };
            providers.AddRange(_model.ReadyProviders.Select(p => (p.Id, AiValues.DisplayName(p))));
            if (draft.Provider.Length > 0 && providers.All(p => p.Value != AiValues.ProviderId(draft.Provider)))
            {
                providers.Add((AiValues.ProviderId(draft.Provider), draft.Provider));
            }
            var provider = Choices("aiEditorProvider", providers, AiValues.ProviderId(draft.Provider), _ => { }, "flash.settings.ai.editor.provider");
            var model = Field(draft.Model, "Model id, empty for the provider's default", "flash.settings.ai.editor.model");
            var slug = Field(draft.Slug, "Slug, like short (typed as /short)", "flash.settings.ai.editor.slug");
            var output = Choices("aiEditorOutput", AiValues.OutputModes, AiValues.OutputMode(draft.OutputMode), _ => { }, "flash.settings.ai.editor.output");
            var temperature = Field(draft.Temperature, "Temperature, empty for the default", "flash.settings.ai.editor.temperature");
            var error = Error(null);
            // Right padding keeps the ScrollViewer's vertical scrollbar clear of the field borders.
            var form = new StackPanel
            {
                Spacing = SettingsLayout.SheetSpacing,
                Width = FlashTokens.Ai.PresetSheetWidth,
                Padding = new Thickness(0, 0, SettingsLayout.RowPadding, 0),
            };
            form.Children.Add(Labeled("Title", title));
            form.Children.Add(Labeled("Prompt", prompt));
            form.Children.Add(Labeled("Provider", provider));
            form.Children.Add(Labeled("Model", model));
            form.Children.Add(Labeled("Slug", slug));
            form.Children.Add(Labeled("Output", output));
            form.Children.Add(Labeled("Temperature", temperature));
            if (draft.Id.Length > 0)
            {
                form.Children.Add(Labeled("Hotkey", HotkeyRecorder(draft)));
            }
            else
            {
                form.Children.Add(Note("Save the preset first, then set its hotkey here."));
            }
            form.Children.Add(error);
            var dialog = new ContentDialog
            {
                XamlRoot = XamlRoot,
                RequestedTheme = ActualTheme,
                Title = draft.Id.Length == 0 ? "New Preset" : "Edit Preset",
                Content = new ScrollViewer { Content = form, MaxHeight = FlashTokens.Settings.Height },
                PrimaryButtonText = "Save",
                CloseButtonText = "Cancel",
                DefaultButton = ContentDialogButton.Primary,
            };
            dialog.PrimaryButtonClick += (_, args) =>
            {
                var saved = _model.SaveCommand(draft.Id, title.Text, prompt.Text,
                    CheckedValue(provider, providers, ""), model.Text, temperature.Text, slug.Text,
                    CheckedValue(output, AiValues.OutputModes, AiValues.OutputInline));
                if (!saved)
                {
                    // The dialog stays open with the core's line, so nothing typed is lost.
                    args.Cancel = true;
                    error.Text = _model.ErrorOf("commands") ?? "The preset could not be saved";
                    error.Visibility = Visibility.Visible;
                }
            };
            _ = await dialog.ShowAsync();
        }
        finally
        {
            _editorOpen = false;
        }
    }

    private ShortcutRecorderControl HotkeyRecorder(AiCommand preset) =>
        new(_recorder, _model.PresetHotkey(preset.Id), $"flash.settings.ai.editor.hotkey", $"Hotkey for {preset.Title}", isClearable: true)
        {
            Taken = combo => _model.SetPresetHotkey(preset.Id, combo),
            Cleared = () => _model.ClearPresetHotkey(preset.Id),
        };

    // The pickers parent to the settings window this page sits in.
    private Microsoft.UI.WindowId WindowId() => XamlRoot?.ContentIslandEnvironment?.AppWindowId ?? default;

    private static StackPanel Labeled(string label, UIElement control)
    {
        var stack = new StackPanel { Spacing = SettingsLayout.PillGap };
        stack.Children.Add(Text(label, "SettingsBodyMedium"));
        if (control is FrameworkElement element && element is TextBox or PasswordBox or ComboBox or Grid)
        {
            element.HorizontalAlignment = HorizontalAlignment.Stretch;
        }
        stack.Children.Add(control);
        return stack;
    }

    private async Task DeletePresetAsync(AiCommand preset)
    {
        if (XamlRoot is null)
        {
            return;
        }
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot,
            RequestedTheme = ActualTheme,
            Title = $"Delete {preset.Title}?",
            Content = "Its hotkey and /slug stop working.",
            PrimaryButtonText = "Delete Preset",
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Close,
        };
        if (await dialog.ShowAsync() == ContentDialogResult.Primary)
        {
            _ = _model.DeleteCommand(preset.Id);
        }
    }

    // The file the user picks is read here and handed to the core as a document; its path is never logged.
    private async Task ImportAsync()
    {
        try
        {
            var picker = new FileOpenPicker(WindowId());
            picker.FileTypeFilter.Add(".json");
            var picked = await picker.PickSingleFileAsync();
            if (picked?.Path is not { Length: > 0 } path)
            {
                return;
            }
            var json = await File.ReadAllTextAsync(path).ConfigureAwait(true);
            if (_model.ImportCommands(json) is { } count)
            {
                SetLine(_presetLine, $"Imported {count} preset{(count == 1 ? "" : "s")}");
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
        {
            AppLog.Warn($"ai presets import failed type={e.GetType().Name}");
            SetLine(_presetLine, "That file could not be read", "FlashStatusDangerBrush");
        }
    }

    private async Task ExportAsync()
    {
        if (_model.ExportCommands() is not { } json)
        {
            return;
        }
        try
        {
            var picker = new FileSavePicker(WindowId()) { SuggestedFileName = "Flash AI Presets", ShowOverwritePrompt = true };
            picker.FileTypeChoices.Add("JSON", new List<string> { ".json" });
            var result = await picker.PickSaveFileAsync();
            if (result?.Path is not { Length: > 0 } path)
            {
                return;
            }
            await File.WriteAllTextAsync(path, json).ConfigureAwait(true);
            SetLine(_presetLine, $"Exported {_model.CustomCommands.Count} preset{(_model.CustomCommands.Count == 1 ? "" : "s")}");
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
        {
            AppLog.Warn($"ai presets export failed type={e.GetType().Name}");
            SetLine(_presetLine, "The presets could not be saved there", "FlashStatusDangerBrush");
        }
    }
}

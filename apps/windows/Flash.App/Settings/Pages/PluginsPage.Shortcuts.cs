using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace Flash.App.Settings.Pages;

/// <summary>The selected plugin's commands with their aliases and shortcuts, and the sheets the page opens:
/// aliases, install from Git, and a new plugin from a template.</summary>
internal sealed partial class PluginsPage
{
    private static readonly string[] _templates = ["list", "detail", "form", "oauth"];
    private StackPanel? _gitSheet;
    private TextBox? _gitField;
    private TextBlock? _gitProgress;
    private TextBlock? _gitError;
    private TextBlock? _gitNote;
    private bool _isGitSheetFetching;

    private StackPanel EntryPart(PluginEntryRow entry)
    {
        var key = entry.ItemKey;
        var recorder = new ShortcutRecorderControl(_recorder, entry.Hotkey, "flash.plugins.hotkey", $"Shortcut for {entry.Title}", isClearable: true)
        {
            Taken = combo => _model.SetEntryHotkey(key, combo),
            Cleared = () => _model.ClearEntryHotkey(key),
        };
        _recorders.Add(recorder);
        var part = new StackPanel { Spacing = SettingsLayout.SectionGap };
        part.Children.Add(SettingsUi.Text(entry.Title, "SettingsBodyMedium"));
        part.Children.Add(SettingsUi.Note(entry.Aliases.Count == 0 ? "No aliases" : string.Join(", ", entry.Aliases)));
        part.Children.Add(SettingsUi.Buttons(
            SettingsUi.Button("Aliases…", () => EditAliases(entry), automationId: "flash.plugins.aliases"),
            recorder));
        // A shortcut that does not work now is a problem to fix, so it reads red as a refused one does.
        var control = PageModel.HotkeyControl(key);
        part.Children.Add(SettingsUi.ShortcutLine(_model.ErrorOf(control) ?? entry.Problem, _model.WarningOf(control)));
        part.Children.Add(SettingsUi.Error(_model.ErrorOf(PageModel.AliasControl(key))));
        return part;
    }

    private void EditAliases(PluginEntryRow entry) =>
        _ = _host.OpenSheet(AliasSheet.Build(_host, entry.Title, entry.Aliases,
            alias => _model.AddAlias(entry.ItemKey, alias),
            alias => _ = _model.RemoveAlias(entry.ItemKey, alias),
            () => _model.ErrorOf(PageModel.AliasControl(entry.ItemKey))));

    // The sheet stays open while the clone runs and says how it went, as the Mac's does; only a clone that
    // brought something to review closes it, for the review sheet to take its place.
    private void OpenGitSheet()
    {
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        var heading = SettingsUi.Text("Install Plugin from Git", "SettingsHeading");
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
        sheet.Children.Add(heading);
        sheet.Children.Add(SettingsUi.Note("Enter an https:// Git repository URL. Flash clones it into a staging folder and shows you its permissions before installing."));
        var field = SettingsUi.Field("", "https://github.com/owner/plugin.git", "flash.plugins.git.url");
        // The placeholder is an example, not a name a screen reader should read as the field's.
        AutomationProperties.SetName(field, "Git repository URL");
        field.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                FetchFromSheet(field.Text);
            }
        };
        sheet.Children.Add(field);
        var progress = SettingsUi.Text(PluginsPageModel.FetchingText, "SettingsNote", "flash.plugins.git.progress");
        sheet.Children.Add(progress);
        var error = SettingsUi.Error(null, "flash.plugins.git.error");
        sheet.Children.Add(error);
        var note = SettingsUi.Text(null, "SettingsNote", "flash.plugins.git.note");
        AutomationProperties.SetLiveSetting(note, AutomationLiveSetting.Polite);
        sheet.Children.Add(note);
        sheet.Children.Add(SettingsUi.Buttons(
            SettingsUi.Button("Fetch & Review", () => FetchFromSheet(field.Text), primary: true, automationId: "flash.plugins.git.fetch"),
            SettingsUi.Button("Cancel", _host.CloseSheet)));
        sheet.Unloaded += (_, _) => ForgetGitSheet(sheet);
        if (_host.OpenSheet(sheet))
        {
            _model.OpenGitFetch();
            _isGitSheetFetching = false;
            (_gitSheet, _gitField, _gitProgress, _gitError, _gitNote) = (sheet, field, progress, error, note);
            RefreshGitSheet();
        }
    }

    private void RefreshGitSheet()
    {
        if (_gitSheet is null || _gitField is null || _gitProgress is null || _gitError is null || _gitNote is null)
        {
            return;
        }
        if (_model.IsReviewOpen && _isGitSheetFetching)
        {
            // Let go first: the review sheet that opens next must never be taken for this one.
            ForgetGitSheet(_gitSheet);
            _host.CloseSheet();
            return;
        }
        var isFetchingHere = _model.IsFetching && _model.FetchingPluginId is null;
        _gitField.IsEnabled = !isFetchingHere;
        _gitProgress.Visibility = isFetchingHere ? Visibility.Visible : Visibility.Collapsed;
        Show(_gitError, _model.GitError);
        Show(_gitNote, _model.GitNote);
    }

    // Only a review this sheet's own clone brought closes it; one from an update started before the sheet
    // opened waits for the sheet to close instead.
    private void FetchFromSheet(string url)
    {
        _ = _model.FetchFromSheet(url);
        // The model marks an accepted clone as running before its first await; a refused one leaves this be.
        _isGitSheetFetching |= _model.IsFetching && _model.FetchingPluginId is null;
    }

    // A sheet closed late (its Unloaded comes after a newer one opened) must not touch the newer one.
    private void ForgetGitSheet(StackPanel sheet)
    {
        if (ReferenceEquals(_gitSheet, sheet))
        {
            _gitSheet = null;
            _isGitSheetFetching = false;
            _model.CloseGitFetch();
        }
    }

    private static void Show(TextBlock line, string? text)
    {
        line.Text = text ?? "";
        line.Visibility = text is null ? Visibility.Collapsed : Visibility.Visible;
    }

    private void OpenCreateSheet()
    {
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        sheet.Children.Add(SettingsUi.Text("Create Plugin", "SettingsHeading"));
        sheet.Children.Add(SettingsUi.Note("A starter scaffold for a new local developer plugin."));
        var picker = SettingsUi.Combo();
        foreach (var template in _templates)
        {
            picker.Items.Add(template);
        }
        picker.SelectedIndex = 0;
        AutomationProperties.SetName(picker, "Template");
        sheet.Children.Add(picker);
        var name = SettingsUi.Field("", "My Plugin", "flash.plugins.create.name");
        sheet.Children.Add(name);
        sheet.Children.Add(SettingsUi.Buttons(
            SettingsUi.Button("Create", () =>
            {
                var template = picker.SelectedItem is string picked ? picked : _templates[0];
                if (_model.CreatePlugin(template, name.Text, out _))
                {
                    _host.CloseSheet();
                }
            }, primary: true, automationId: "flash.plugins.create.confirm"),
            SettingsUi.Button("Cancel", _host.CloseSheet)));
        _ = _host.OpenSheet(sheet);
    }
}

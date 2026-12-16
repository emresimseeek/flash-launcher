using Flash.Core;
using Flash.Design;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Settings.Pages;

/// <summary>The detail column: the selected plugin's summary and actions, then its connection, settings,
/// shortcuts and help, each under its own heading with a hairline between them, as the Mac app lays them out.
/// The column is narrow at the window's smallest size, so a label stands over its control.</summary>
internal sealed partial class PluginsPage
{
    private readonly StackPanel _detail = new() { Spacing = SettingsLayout.PanePadding };
    private readonly List<ShortcutRecorderControl> _recorders = [];

    private Border BuildDetailPane()
    {
        _detail.Padding = new Thickness(SettingsLayout.PanePadding);
        var scroller = new ScrollViewer
        {
            HorizontalScrollMode = ScrollMode.Disabled,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Content = _detail,
        };
        AutomationProperties.SetAutomationId(scroller, "flash.plugins.detail");
        return new Border
        {
            Style = SettingsUi.StyleOf("SettingsCard"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            Child = scroller,
        };
    }

    private void RebuildDetail()
    {
        CancelRecording();
        _recorders.Clear();
        _detail.Children.Clear();
        if (_model.SelectedPlugin is not { Id.Length: > 0 } plugin)
        {
            var empty = SettingsUi.Note(PluginListModel.SelectText);
            empty.HorizontalAlignment = HorizontalAlignment.Center;
            empty.VerticalAlignment = VerticalAlignment.Center;
            _detail.VerticalAlignment = VerticalAlignment.Center;
            _detail.Children.Add(empty);
            if (_openStore is { } openStore)
            {
                var cta = SettingsUi.Button("Browse Plugin Store \u2192", openStore, primary: true, automationId: "flash.plugins.detail.browseStore");
                cta.HorizontalAlignment = HorizontalAlignment.Center;
                _detail.Children.Add(cta);
            }
            return;
        }
        _detail.VerticalAlignment = VerticalAlignment.Top;
        _detail.Children.Add(Summary(plugin));
        if (plugin.HasSignIn)
        {
            AddSection("Connection", Connection());
        }
        if (_model.SelectedSettings.Count > 0)
        {
            var form = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
            foreach (var setting in _model.SelectedSettings)
            {
                form.Children.Add(SettingPart(plugin.Id, setting));
            }
            AddSection("Settings", form);
        }
        if (_model.Entries.Count > 0)
        {
            var shortcuts = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
            foreach (var entry in _model.Entries)
            {
                shortcuts.Children.Add(EntryPart(entry));
            }
            AddSection("Shortcuts & Aliases", shortcuts);
        }
        if (_model.SelectedHelp.Count > 0)
        {
            var help = new StackPanel { Spacing = SettingsLayout.SectionGap };
            SettingsUi.Document(help, _model.SelectedHelp);
            AddSection("Help", help);
        }
    }

    private void AddSection(string title, UIElement body)
    {
        _detail.Children.Add(new Border { Style = SettingsUi.StyleOf("SettingsDivider") });
        var section = new StackPanel { Spacing = SettingsLayout.SectionGap };
        var heading = SettingsUi.Text(title, "SettingsSubheading");
        // Under the plugin name, which is the column's level-2 heading.
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level3);
        section.Children.Add(heading);
        section.Children.Add(body);
        _detail.Children.Add(section);
    }

    // Stacked rather than side by side: at the window's smallest size the column is too narrow for a row.
    private static StackPanel Labeled(string label, UIElement control, UIElement? under = null)
    {
        var part = new StackPanel { Spacing = SettingsLayout.SectionGap };
        part.Children.Add(SettingsUi.Text(label, "SettingsBodyMedium"));
        part.Children.Add(control);
        if (under is not null)
        {
            part.Children.Add(under);
        }
        return part;
    }

    private StackPanel Summary(InstalledPlugin plugin)
    {
        var summary = new StackPanel { Spacing = SettingsLayout.SectionGap };
        var title = new Grid { ColumnSpacing = SettingsLayout.SectionGap };
        title.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        title.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var name = SettingsUi.Text(plugin.Name.Length > 0 ? plugin.Name : plugin.Id, "SettingsHeading", "flash.plugins.detail.name");
        name.TextTrimming = TextTrimming.CharacterEllipsis;
        name.TextWrapping = TextWrapping.NoWrap;
        AutomationProperties.SetHeadingLevel(name, AutomationHeadingLevel.Level2);
        title.Children.Add(name);
        if (plugin.Version.Length > 0)
        {
            var version = SettingsUi.Keycaps(new[] { $"v{plugin.Version}" });
            version.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(version, 1);
            title.Children.Add(version);
        }
        summary.Children.Add(title);
        if (plugin.Author.Length > 0)
        {
            summary.Children.Add(SettingsUi.Note($"by {plugin.Author}"));
        }
        if (plugin.Description.Length > 0)
        {
            summary.Children.Add(SettingsUi.Note(plugin.Description));
        }
        var row = PluginListModel.RowOf(plugin);
        summary.Children.Add(row.Tone == PluginRowTone.Attention
            ? SettingsUi.Error(row.Status, "flash.plugins.detail.status")
            : SettingsUi.Text(row.Status, "SettingsNote", "flash.plugins.detail.status"));
        if (plugin.State == PluginState.Revoked)
        {
            summary.Children.Add(SettingsUi.Error("This plugin was revoked by the Flash Store kill-list and cannot run."));
        }
        summary.Children.Add(Actions(plugin));
        if (string.Equals(_model.FetchingPluginId, plugin.Id, StringComparison.Ordinal))
        {
            summary.Children.Add(SettingsUi.Text(PluginsPageModel.FetchingText, "SettingsNote", "flash.plugins.update.progress"));
        }
        if (row.HasSwitch)
        {
            summary.Children.Add(SwitchLine("Enabled",
                SettingsUi.Switch(row.IsOn, $"Enable {row.Title}", on => _ = _model.SetEnabled(plugin.Id, on), "flash.plugins.enabled")));
        }
        if (plugin.HasMenuBar)
        {
            summary.Children.Add(SwitchLine("Show in Tray Menu",
                SettingsUi.Switch(plugin.MenuBarOn, $"Show {row.Title} in the tray menu", on => _ = _model.SetMenuBarEnabled(plugin.Id, on), "flash.plugins.menuBar")));
        }
        if (plugin.InputSelection || plugin.InputClipboard)
        {
            summary.Children.Add(SwitchLine("Selected text and clipboard",
                SettingsUi.Switch(plugin.InputAllowed, $"Let {row.Title} read the selected text and clipboard", on => _ = _model.SetInputAllowed(plugin.Id, on), "flash.plugins.input")));
        }
        if (_model.IsDeveloperMode)
        {
            var where = SettingsUi.Note(plugin.IsGit && plugin.Source.Length > 0 ? plugin.Source : plugin.Folder);
            where.IsTextSelectionEnabled = true;
            where.TextTrimming = TextTrimming.CharacterEllipsis;
            where.TextWrapping = TextWrapping.NoWrap;
            summary.Children.Add(where);
        }
        return summary;
    }

    // Review is the primary action while the folder changed since it was approved; otherwise it reads as the
    // permissions it shows.
    private StackPanel Actions(InstalledPlugin plugin)
    {
        var buttons = new List<UIElement>();
        if (plugin.Folder.Length > 0)
        {
            var isChanged = plugin.State == PluginState.Changed;
            buttons.Add(SettingsUi.Button(isChanged ? "Review…" : "Permissions…", () => _ = _model.ReviewFolder(plugin.Folder),
                primary: isChanged, automationId: "flash.plugins.review"));
        }
        if (plugin.IsGit && plugin.Source.Length > 0)
        {
            // Left enabled while a fetch runs, so a second click is refused out loud rather than ignored.
            buttons.Add(SettingsUi.Button("Update", () => _ = _model.UpdatePlugin(plugin.Id), automationId: "flash.plugins.update"));
        }
        buttons.Add(SettingsUi.Button("Remove", () => _ = _model.RemovePlugin(plugin.Id), automationId: "flash.plugins.remove"));
        return SettingsUi.Buttons([.. buttons]);
    }

    private StackPanel Connection()
    {
        var oauth = _model.OAuth;
        var part = new StackPanel { Spacing = SettingsLayout.SectionGap };
        part.Children.Add(SettingsUi.Note(oauth.StatusLine));
        if (oauth.ReasonLine is { Length: > 0 } reason)
        {
            part.Children.Add(SettingsUi.Error(reason));
        }
        if (oauth.ActionError is { Length: > 0 } err)
        {
            part.Children.Add(SettingsUi.Error(err));
        }
        foreach (var note in oauth.FlagNotes)
        {
            part.Children.Add(SettingsUi.Note(note));
        }
        if (oauth.Record.State == OAuthState.CodeShown && oauth.Record.UserCode.Length > 0)
        {
            var code = oauth.CodeExpiresLine is { Length: > 0 } exp ? $"{oauth.Record.UserCode} ({exp})" : oauth.Record.UserCode;
            part.Children.Add(Labeled("Verification Code", SettingsUi.Button("Copy code", () => _ = oauth.CopyUserCode()), SettingsUi.Note(code)));
        }
        if (oauth.Record.SetupRedirectUri.Length > 0)
        {
            part.Children.Add(Labeled("Redirect URI", SettingsUi.Button("Copy URI", () => _ = oauth.CopySetupRedirectUri()), SettingsUi.Note(oauth.Record.SetupRedirectUri)));
        }
        var buttons = new List<UIElement>();
        if (oauth.Record.State == OAuthState.SignedIn)
        {
            buttons.Add(SettingsUi.Button("Disconnect", () => _ = oauth.SignOut()));
            if (oauth.Record.ManageUrl.Length > 0)
            {
                buttons.Add(SettingsUi.Button("Manage account", () => _ = oauth.OpenManageUrl()));
            }
        }
        else if (oauth.Record.State is OAuthState.InBrowser or OAuthState.CodeShown or OAuthState.Starting or OAuthState.Finishing)
        {
            if (oauth.Record.OpenUrl.Length > 0)
            {
                buttons.Add(SettingsUi.Button("Browser", () => _ = oauth.OpenBrowserAgain(), primary: true));
            }
            buttons.Add(SettingsUi.Button("Cancel", () => _ = oauth.SignOut()));
        }
        else
        {
            buttons.Add(SettingsUi.Button("Sign in", () => _ = oauth.SignIn(), primary: true));
        }
        part.Children.Add(SettingsUi.Buttons([.. buttons]));
        return part;
    }

    private StackPanel SettingPart(string pluginId, PluginSetting setting)
    {
        var label = setting.Title.Length > 0 ? setting.Title : setting.Key;
        var note = setting.Description.Length > 0 ? SettingsUi.Note(setting.Description) : null;
        switch (setting.Kind)
        {
            case PluginSettingKind.Toggle:
                var isOn = string.Equals(setting.Value, "true", StringComparison.OrdinalIgnoreCase);
                var line = new StackPanel { Spacing = SettingsLayout.SectionGap };
                line.Children.Add(SwitchLine(label, SettingsUi.Switch(isOn, label, v => _ = _model.SaveSetting(pluginId, setting.Key, setting.Kind, v ? "true" : "false"))));
                if (note is not null)
                {
                    line.Children.Add(note);
                }
                return line;

            case PluginSettingKind.Choice:
                var currentChoice = PluginsPageModel.DecodeTomlFragment(
                    setting.Kind,
                    setting.Value.Length > 0 ? setting.Value : setting.DefaultValue);
                var combo = SettingsUi.Combo();
                foreach (var choice in setting.Choices)
                {
                    combo.Items.Add(choice);
                }
                // Picked after the items are in, so the current choice shows.
                combo.SelectedItem = currentChoice;
                combo.SelectionChanged += (_, _) =>
                {
                    if (combo.SelectedItem is string picked && picked != currentChoice)
                    {
                        _ = _model.SaveSetting(pluginId, setting.Key, setting.Kind, picked);
                    }
                };
                AutomationProperties.SetName(combo, label);
                return Labeled(label, combo, note);

            case PluginSettingKind.Secret:
                var pwd = new PasswordBox
                {
                    PlaceholderText = setting.IsSecretProvided ? "Stored" : setting.Placeholder,
                    MinWidth = FlashTokens.Settings.ControlMinWidth,
                    Height = FlashTokens.Settings.ControlHeight,
                    VerticalAlignment = VerticalAlignment.Center,
                    BorderThickness = new Thickness(SettingsLayout.Border),
                };
                AutomationProperties.SetName(pwd, label);
                var saveSecret = SettingsUi.Button("Save", () => _ = _model.SaveSetting(pluginId, setting.Key, setting.Kind, pwd.Password));
                return Labeled(label, SettingsUi.FieldWithActions(pwd, saveSecret), note);

            default:
                var currentValue = PluginsPageModel.DecodeTomlFragment(setting.Kind, setting.Value);
                var defaultDisplay = PluginsPageModel.DecodeTomlFragment(setting.Kind, setting.DefaultValue);
                var field = SettingsUi.Field(currentValue, setting.Placeholder.Length > 0 ? setting.Placeholder : defaultDisplay);
                AutomationProperties.SetName(field, label);
                var save = SettingsUi.Button("Save", () => _ = _model.SaveSetting(pluginId, setting.Key, setting.Kind, field.Text));
                return Labeled(label, SettingsUi.FieldWithActions(field, save), note);
        }
    }
}

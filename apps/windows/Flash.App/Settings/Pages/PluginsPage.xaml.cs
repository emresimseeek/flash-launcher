using Flash.Core;
using Flash.Design;
using Flash.Kit.NowPlaying;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Settings -> Plugins page: installed plugin list, enable/disable switches, trust and permission
/// review for local folders, manifest settings editor, OAuth sign-in, tray menu toggle,
/// create plugin scaffold, and removal.
/// </summary>
internal sealed partial class PluginsPage : UserControl
{
    private readonly PluginsPageModel _model;
    private readonly Func<Task<string?>> _pickFolder;
    private readonly MediaPreferences? _media;
    private ToggleButton? _traySwitch;
    private ToggleButton? _lyricsSwitch;

    public PluginsPage(PluginsPageModel model, Func<Task<string?>> pickFolder, MediaPreferences? media = null)
    {
        _model = model;
        _pickFolder = pickFolder;
        _media = media;
        InitializeComponent();
        _model.Changed += () => DispatcherQueue.TryEnqueue(Rebuild);
        _model.Reload();
        if (media is not null)
        {
            // The flyout's Hide and the controller's lyrics key move these switches too; the page follows
            // while it is shown and lets go when it leaves.
            Loaded += (_, _) =>
            {
                media.Changed += ShowMediaSwitches;
                ShowMediaSwitches();
            };
            Unloaded += (_, _) => media.Changed -= ShowMediaSwitches;
        }
    }

    /// <summary>Selects a specific plugin when Settings opens at a plugin target.</summary>
    public bool FocusTarget(string? detail)
    {
        if (!string.IsNullOrWhiteSpace(detail))
        {
            _model.SelectPlugin(detail);
            return true;
        }
        return false;
    }

    private void Rebuild()
    {
        Body.Children.Clear();
        Body.Children.Add(SettingsUi.Title("Plugins"));

        if (_model.StatusLine is { Length: > 0 } status)
        {
            Body.Children.Add(SettingsUi.Note(status));
        }
        if (_model.ErrorLine is { Length: > 0 } error)
        {
            Body.Children.Add(SettingsUi.Error(error, "flash.plugins.error"));
        }

        Body.Children.Add(SettingsUi.Buttons(
            SettingsUi.Button("Install from Folder...", OnInstallFolderClicked, primary: true, automationId: "flash.plugins.install")));

        if (_model.IsReviewOpen)
        {
            Body.Children.Add(SettingsUi.Heading("Review Permissions"));
            Body.Children.Add(BuildReviewCard());
        }

        Body.Children.Add(SettingsUi.Heading("Installed"));
        Body.Children.Add(BuildInstalledCard());

        if (_model.SelectedPlugin is { } selected)
        {
            Body.Children.Add(SettingsUi.Heading(selected.Name.Length > 0 ? selected.Name : selected.Id));
            Body.Children.Add(BuildSelectedCard(selected));
            if (selected.HasSignIn)
            {
                Body.Children.Add(SettingsUi.Heading("Account Sign-In"));
                Body.Children.Add(BuildOAuthCard());
            }
        }

        Body.Children.Add(SettingsUi.Heading("Create Plugin"));
        Body.Children.Add(BuildCreatePluginCard());

        if (_media is { } media)
        {
            Body.Children.Add(SettingsUi.Heading("Media Controller"));
            _traySwitch = SettingsUi.Switch(media.IsTrayEnabled, "Tray Player", on => media.IsTrayEnabled = on, "flash.plugins.mediaTray");
            _lyricsSwitch = SettingsUi.Switch(media.ShowsLyrics, "Synced Lyrics", on => media.ShowsLyrics = on, "flash.plugins.mediaLyrics");
            Body.Children.Add(SettingsUi.Card(
                SettingsUi.Row("Tray Player", _traySwitch),
                SettingsUi.Row("Synced Lyrics", _lyricsSwitch)));
        }
    }

    // The switches act on a click only, so setting them here raises no change of their own.
    private void ShowMediaSwitches()
    {
        if (_media is not { } media)
        {
            return;
        }
        if (_traySwitch is { } tray)
        {
            tray.IsChecked = media.IsTrayEnabled;
        }
        if (_lyricsSwitch is { } lyrics)
        {
            lyrics.IsChecked = media.ShowsLyrics;
        }
    }

    private async void OnInstallFolderClicked()
    {
        var folder = await _pickFolder();
        if (!string.IsNullOrWhiteSpace(folder))
        {
            _ = _model.ReviewFolder(folder);
        }
    }

    private Border BuildReviewCard()
    {
        var rows = new List<UIElement>();
        foreach (var item in _model.ReviewItems)
        {
            if (item.Part is ReviewPart.Hash or ReviewPart.Confirm)
            {
                continue;
            }
            var label = item.Label.Length > 0 ? item.Label : item.Part.ToString();
            var value = item.IsWarning
                ? SettingsUi.Error(item.Text)
                : SettingsUi.Note(item.Text);
            rows.Add(SettingsUi.Row(label, null, value));
        }
        rows.Add(SettingsUi.Row(
            "Decision",
            SettingsUi.Buttons(
                SettingsUi.Button(_model.ReviewConfirmLabel, () => _ = _model.ApproveReviewed(), primary: true, automationId: "flash.plugins.review.approve"),
                SettingsUi.Button("Cancel", _model.CancelReview, automationId: "flash.plugins.review.cancel"))));
        return SettingsUi.Card([.. rows]);
    }

    private Border BuildInstalledCard()
    {
        if (_model.Plugins.Count == 0)
        {
            return SettingsUi.Card(SettingsUi.Row("No plugins installed", null, SettingsUi.Note("Install a local plugin folder to get started.")));
        }

        var rows = new List<UIElement>();
        foreach (var plugin in _model.Plugins)
        {
            var id = plugin.Id;
            var enabled = plugin.State != PluginState.Off;
            var isSelected = string.Equals(_model.SelectedPluginId, id, StringComparison.Ordinal);
            var title = plugin.Name.Length > 0 ? plugin.Name : id;
            var subtitle = plugin.Detail.Length > 0
                ? $"{PluginsPageModel.StateLabel(plugin.State)}: {plugin.Detail}"
                : $"{PluginsPageModel.StateLabel(plugin.State)}  {plugin.Version}".Trim();

            var controls = SettingsUi.Buttons(
                SettingsUi.Switch(enabled, $"Enable {title}", on => _ = _model.SetEnabled(id, on)),
                SettingsUi.Button(isSelected ? "Selected" : "Configure", () => _model.SelectPlugin(id), primary: isSelected),
                SettingsUi.Button("Remove", () => _ = _model.RemovePlugin(id)));

            rows.Add(SettingsUi.Row(title, controls, SettingsUi.Note(subtitle)));
        }
        return SettingsUi.Card([.. rows]);
    }

    private Border BuildSelectedCard(InstalledPlugin plugin)
    {
        var rows = new List<UIElement>();
        if (plugin.State == PluginState.Revoked)
        {
            rows.Add(SettingsUi.Row(
                "Safety Notice",
                null,
                SettingsUi.Error("This plugin was revoked by the Flash Store kill-list and cannot run.")));
        }
        if (plugin.Description.Length > 0)
        {
            rows.Add(SettingsUi.Row("About", null, SettingsUi.Note(plugin.Description)));
        }
        if (plugin.HasMenuBar)
        {
            rows.Add(SettingsUi.Row(
                "Tray Menu",
                SettingsUi.Switch(plugin.MenuBarOn, $"Tray menu for {plugin.Name}", on => _ = _model.SetMenuBarEnabled(plugin.Id, on)),
                SettingsUi.Note("Show this plugin's items in the Flash tray menu.")));
        }
        if (plugin.Folder.Length > 0)
        {
            rows.Add(SettingsUi.Row(
                "Permissions",
                SettingsUi.Button("Review Folder", () => _ = _model.ReviewFolder(plugin.Folder)),
                SettingsUi.Note(plugin.Folder)));
        }

        foreach (var setting in _model.SelectedSettings)
        {
            rows.Add(BuildSettingRow(plugin.Id, setting));
        }

        if (_model.SelectedSettings.Count == 0)
        {
            rows.Add(SettingsUi.Row("Settings", null, SettingsUi.Note("This plugin declares no settings.")));
        }

        return SettingsUi.Card([.. rows]);
    }

    private Border BuildOAuthCard()
    {
        var oauth = _model.OAuth;
        var rows = new List<UIElement>
        {
            SettingsUi.Row("Status", null, SettingsUi.Note(oauth.StatusLine)),
        };

        if (oauth.ReasonLine is { Length: > 0 } reason)
        {
            rows.Add(SettingsUi.Row("Details", null, SettingsUi.Error(reason)));
        }
        if (oauth.ActionError is { Length: > 0 } err)
        {
            rows.Add(SettingsUi.Row("Error", null, SettingsUi.Error(err)));
        }
        foreach (var note in oauth.FlagNotes)
        {
            rows.Add(SettingsUi.Row("Note", null, SettingsUi.Note(note)));
        }

        if (oauth.Record.State == OAuthState.CodeShown && oauth.Record.UserCode.Length > 0)
        {
            var codeNote = oauth.CodeExpiresLine is { Length: > 0 } exp
                ? SettingsUi.Note($"{oauth.Record.UserCode} ({exp})")
                : SettingsUi.Note(oauth.Record.UserCode);
            rows.Add(SettingsUi.Row(
                "Verification Code",
                SettingsUi.Button("Copy code", () => _ = oauth.CopyUserCode()),
                codeNote));
        }

        if (oauth.Record.SetupRedirectUri.Length > 0)
        {
            rows.Add(SettingsUi.Row(
                "Redirect URI",
                SettingsUi.Button("Copy URI", () => _ = oauth.CopySetupRedirectUri()),
                SettingsUi.Note(oauth.Record.SetupRedirectUri)));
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

        rows.Add(SettingsUi.Row("Action", SettingsUi.Buttons([.. buttons])));
        return SettingsUi.Card([.. rows]);
    }

    private Border BuildCreatePluginCard()
    {
        var templatePicker = new ComboBox
        {
            MinWidth = FlashTokens.Settings.ControlMinWidth,
        };
        foreach (var tmpl in new[] { "list", "detail", "form", "oauth" })
        {
            templatePicker.Items.Add(tmpl);
        }
        templatePicker.SelectedIndex = 0;

        var nameField = SettingsUi.Field("", "My Plugin");
        var createBtn = SettingsUi.Button(
            "Create",
            () =>
            {
                var tmpl = templatePicker.SelectedItem as string ?? "list";
                _ = _model.CreatePlugin(tmpl, nameField.Text, out _);
            },
            primary: true);

        return SettingsUi.Card(
            SettingsUi.Row("Template", templatePicker, SettingsUi.Note("Starter scaffold for a new local developer plugin.")),
            SettingsUi.Row("Plugin Name", SettingsUi.Buttons(nameField, createBtn)));
    }

    private UIElement BuildSettingRow(string pluginId, PluginSetting setting)
    {
        var label = setting.Title.Length > 0 ? setting.Title : setting.Key;
        var note = setting.Description.Length > 0 ? SettingsUi.Note(setting.Description) : null;
        switch (setting.Kind)
        {
            case PluginSettingKind.Toggle:
                var isOn = string.Equals(setting.Value, "true", StringComparison.OrdinalIgnoreCase);
                return SettingsUi.Row(label, SettingsUi.Switch(isOn, label, v => _ = _model.SaveSetting(pluginId, setting.Key, setting.Kind, v ? "true" : "false")), note);

            case PluginSettingKind.Choice:
                var currentChoice = PluginsPageModel.DecodeTomlFragment(
                    setting.Kind,
                    setting.Value.Length > 0 ? setting.Value : setting.DefaultValue);
                var combo = new ComboBox
                {
                    MinWidth = FlashTokens.Settings.ControlMinWidth,
                    SelectedItem = currentChoice,
                };
                foreach (var choice in setting.Choices)
                {
                    combo.Items.Add(choice);
                }
                combo.SelectionChanged += (_, _) =>
                {
                    if (combo.SelectedItem is string picked && picked != currentChoice)
                    {
                        _ = _model.SaveSetting(pluginId, setting.Key, setting.Kind, picked);
                    }
                };
                return SettingsUi.Row(label, combo, note);

            case PluginSettingKind.Secret:
                var pwd = new PasswordBox
                {
                    PlaceholderText = setting.IsSecretProvided ? "Stored" : setting.Placeholder,
                    MinWidth = FlashTokens.Settings.ControlMinWidth,
                };
                var saveSecret = SettingsUi.Button("Save", () => _ = _model.SaveSetting(pluginId, setting.Key, setting.Kind, pwd.Password));
                return SettingsUi.Row(label, SettingsUi.Buttons(pwd, saveSecret), note);

            default:
                var currentValue = PluginsPageModel.DecodeTomlFragment(setting.Kind, setting.Value);
                var defaultDisplay = PluginsPageModel.DecodeTomlFragment(setting.Kind, setting.DefaultValue);
                var field = SettingsUi.Field(currentValue, setting.Placeholder.Length > 0 ? setting.Placeholder : defaultDisplay);
                var save = SettingsUi.Button("Save", () => _ = _model.SaveSetting(pluginId, setting.Key, setting.Kind, field.Text));
                return SettingsUi.Row(label, SettingsUi.Buttons(field, save), note);
        }
    }
}

using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Update;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>General: launcher shortcut, startup, updates &amp; track, launcher behavior and backup/reset.</summary>
internal sealed partial class GeneralPage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly GeneralPageModel _model;
    private readonly ShortcutRecorder _recorder;
    private ShortcutRecorderControl? _shortcut;
    private TextBlock? _updateTitle;
    private TextBlock? _updateLine;
    private Button? _updateButton;

    public GeneralPage(SettingsPageHost host, GeneralPageModel model, ShortcutRecorder recorder)
    {
        _host = host;
        _model = model;
        _recorder = recorder;
        InitializeComponent();
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        model.Ergonomics.Changed += () => DispatcherQueue.TryEnqueue(Build);
        // The update row changes in place: a rebuild per download percent would drop the focus and a recording.
        if (model.Updates is { } updates)
        {
            void Changed(UpdateState state) => DispatcherQueue.TryEnqueue(() => ShowUpdate(state));
            void TrackChanged(ReleaseChannel _) => DispatcherQueue.TryEnqueue(() => ShowUpdate(updates.State));
            Loaded += (_, _) =>
            {
                updates.Changed += Changed;
                updates.TrackChanged += TrackChanged;
                ShowUpdate(updates.State);
            };
            Unloaded += (_, _) =>
            {
                updates.Changed -= Changed;
                updates.TrackChanged -= TrackChanged;
            };
        }
        Build();
    }

    /// <summary>Cancels a recording in progress.</summary>
    public void CancelRecording() => _shortcut?.Cancel();

    private void Build()
    {
        Body.Children.Clear();

        if (_model.IsCoreUnavailable)
        {
            Body.Children.Add(Heading("Recovery Mode"));
            var actions = new List<UIElement>();
            if (_model.IsDatabaseTooNew
                && _model.Updates is not { IsStoreManaged: true }
                && _model.Updates?.InstalledChannel != ReleaseChannel.Nightly)
            {
                actions.Add(Button("Switch to Nightly", _model.SwitchToNightlyToRecover, primary: true, automationId: "flash.settings.recovery-switch-nightly"));
            }
            actions.Add(Button("Reveal Logs", _model.OpenLogs, automationId: "flash.settings.recovery-reveal-logs"));
            Body.Children.Add(Card(
                Row("Database Recovery", Buttons(actions.ToArray()),
                    Note(_model.CoreStartError ?? "Flash core could not start."))));
        }

        _shortcut = new ShortcutRecorderControl(_recorder, _model.LauncherCombo, "flash.settings.launcher-shortcut", "Launcher shortcut")
        {
            Taken = combo => _model.SetLauncherCombo(combo),
            Cleared = () => _model.ClearLauncherCombo(),
        };
        var shortcutNote = ShortcutLine(_model.ErrorOf(GeneralPageModel.ShortcutControl) ?? _model.LauncherStatus, _model.WarningOf(GeneralPageModel.ShortcutControl));
        var login = _model.Login;
        var loginSwitch = login?.Switch ?? LoginSwitch.For(LoginState.Unavailable);
        var loginToggle = Switch(loginSwitch.IsOn, "Open Flash at login", on => _ = ToggleLogin(on), "flash.settings.login");
        loginToggle.IsEnabled = loginSwitch.CanToggle;
        Body.Children.Add(CoreCard(Card(
            Row("Launcher shortcut", _shortcut, shortcutNote),
            Row("Open Flash at login", loginToggle, Note(loginSwitch.Note)))));

        // Store Policy 10.2.7: packaged Microsoft Store builds delegate updates to the Store and hide external
        // self-update controls and Stable/Nightly track switching.
        if (_model.Updates is { } updater && UpdateRow.ShowsSelfUpdater(updater.IsStoreManaged))
        {
            Body.Children.Add(Heading("Updates"));
            Body.Children.Add(UpdateCard(updater));
        }

        Body.Children.Add(Heading("Launcher"));
        Body.Children.Add(CoreCard(ErgonomicsSections.EscapeCard(_model.Ergonomics)));

        var count = Field(_model.SuggestionCount.ToString(System.Globalization.CultureInfo.InvariantCulture), "Number of suggestions", "flash.settings.suggestion-count");
        count.LostFocus += (_, _) =>
        {
            if (int.TryParse(count.Text, System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var n) && n != _model.SuggestionCount)
            {
                _model.SetSuggestionCount(n);
            }
        };
        Body.Children.Add(Heading("Home & Suggestions"));
        Body.Children.Add(CoreCard(Card(
            Row("Show suggestions", Switch(_model.ShowSuggestions, "Show suggestions", _model.SetShowSuggestions, "flash.settings.show-suggestions"), Error(_model.ErrorOf(GeneralPageModel.SuggestionsControl))),
            Row("Number of suggestions", count, Error(_model.ErrorOf(GeneralPageModel.CountControl))),
            PinsRow())));

        if (_model.GameMode is { } guard)
        {
            Body.Children.Add(Heading("Games"));
            Body.Children.Add(CoreCard(GameModeCard(guard)));
        }

        if (_model.QuickLook is { } quickLook)
        {
            Body.Children.Add(Heading("Files"));
            Body.Children.Add(CoreCard(Card(
                Row("Space Quick Look", Switch(quickLook.IsEnabled, "Preview files with Space in File Explorer", quickLook.SetEnabled, "flash.settings.space-quick-look"),
                    Note("Press Space on a file in File Explorer to preview it. Never while renaming, in a dialog or in a game.")))));
        }

        Body.Children.Add(Heading("Backup & Reset"));
        Body.Children.Add(CoreCard(Card(
            Row("Backup & Sync",
                Button("Open Backup & Sync", () => _host.ShowPage?.Invoke(SettingsTarget.AdvancedPage), automationId: "flash.settings.general.backup-sync"),
                Note("Encrypted local backups, folder sync, migration and Cloud E2EE live in Advanced.")),
            Row("Hidden suggestions", Disabled(Button("Reset Hidden Suggestions", _model.ResetHidden, automationId: "flash.settings.reset-hidden"), !_model.CanResetHidden), Error(_model.ErrorOf(GeneralPageModel.HiddenControl))),
            Row("Search history", Button("Clear…", ConfirmClear, automationId: "flash.settings.clear-history"), Error(_model.ErrorOf(GeneralPageModel.HistoryControl))))));
    }

    private UIElement CoreCard(UIElement card) =>
        _model.IsCoreUnavailable
            ? new ContentControl
            {
                Content = card,
                IsEnabled = false,
                IsTabStop = false,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
            }
            : card;

    private Border UpdateCard(UpdateService updater)
    {
        var rows = new List<UIElement> { UpdateRowView(updater) };
        if (UpdateRow.ShowsTrackSelector(updater.IsStoreManaged))
        {
            rows.Add(Row("Update track",
                Choices("update-track", ReleaseChannels.TrackOptions, ReleaseChannels.Name(updater.SelectedTrack),
                    value => updater.SetSelectedTrack(ReleaseChannels.Parse(value)), "flash.settings.update-track"),
                Note("Switch between Stable releases and daily Nightly builds.")));
        }
        return Card(rows.ToArray());
    }

    // The list is saved when the field loses focus, as the suggestion count is.
    private static Border GameModeCard(Flash.Kit.GameMode.GameModeGuard guard)
    {
        var excluded = Field(guard.Settings.ExcludedText, "game.exe, other.exe", "flash.settings.game-mode-excluded");
        excluded.LostFocus += (_, _) => guard.SetExcluded(excluded.Text);
        return Card(
            Row("Game Mode Guard", Switch(guard.Settings.Enabled, "Pause Flash hotkeys in fullscreen games", guard.SetEnabled, "flash.settings.game-mode"),
                Note("While a fullscreen game is in front, the launcher and command shortcuts go to the game.")),
            Row("Never treat as games", excluded, Note("Program names, separated by commas.")));
    }

    private UIElement PinsRow()
    {
        var pins = _model.Pins;
        var list = List(pins.Count, i => (pins[i].Title, pins[i].Missing ? "Not installed" : null, pins[i].Missing), "flash.settings.pins");
        int Selected() => list.SelectedIndex;
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(Text("Pinned"));
        stack.Children.Add(pins.Count == 0 ? Note("Nothing pinned yet. Pin favorites from the actions menu.") : list);
        stack.Children.Add(Buttons(
            Button("Move up", () => _model.MovePin(Selected(), -1)),
            Button("Move down", () => _model.MovePin(Selected(), 1)),
            Button("Remove", () => _model.RemovePin(Selected()))));
        stack.Children.Add(Error(_model.ErrorOf(GeneralPageModel.PinsControl)));
        return stack;
    }

    private UIElement UpdateRowView(UpdateService updater)
    {
        _updateLine = Note("");
        _updateButton = Button("Check for Updates", () => PressUpdate(updater), automationId: "flash.settings.update");
        var row = Row(UpdateRow.Title(updater.RunningVersion, updater.Channel), _updateButton, _updateLine);
        _updateTitle = RowTitle(row);
        ShowUpdate(updater.State);
        return row;
    }

    private void ShowUpdate(UpdateState state)
    {
        if (_updateLine is null || _updateButton is null || _model.Updates is not { } updater)
        {
            return;
        }
        if (_updateTitle is not null)
        {
            _updateTitle.Text = UpdateRow.Title(updater.RunningVersion, updater.Channel);
        }
        _updateLine.Text = UpdateRow.Line(state, updater.Channel);
        var (label, _, enabled) = UpdateRow.Button(state);
        _updateButton.Content = label;
        _updateButton.IsEnabled = enabled;
        AutomationProperties.SetName(_updateButton, label);
    }

    private static void PressUpdate(UpdateService updater)
    {
        switch (UpdateRow.Button(updater.State).Action)
        {
            case UpdateRowAction.Install or UpdateRowAction.Show:
                _ = updater.InstallAsync();
                break;
            default:
                updater.CheckNow();
                break;
        }
    }

    private static Button Disabled(Button button, bool disabled)
    {
        button.IsEnabled = !disabled;
        return button;
    }

    private void ConfirmClear()
    {
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        sheet.Children.Add(Text(GeneralPageModel.ClearHistoryQuestion));
        sheet.Children.Add(Buttons(
            Button("Clear", () =>
            {
                _host.CloseSheet();
                _model.ClearHistory();
            }, primary: true),
            Button("Cancel", _host.CloseSheet)));
        _ = _host.OpenSheet(sheet);
    }

    private async Task ToggleLogin(bool on)
    {
        if (_model.Login is { } login)
        {
            await login.ToggleAsync(on);
            Build();
        }
    }
}

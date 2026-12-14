using Flash.Kit.Launcher;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Update;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>General: the launcher shortcut, login, appearance and the empty window.</summary>
internal sealed partial class GeneralPage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly GeneralPageModel _model;
    private readonly ShortcutRecorder _recorder;
    private ShortcutRecorderControl? _shortcut;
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
            Loaded += (_, _) => updates.Changed += Changed;
            Unloaded += (_, _) => updates.Changed -= Changed;
        }
        Build();
    }

    /// <summary>Cancels a recording in progress.</summary>
    public void CancelRecording() => _shortcut?.Cancel();

    private void Build()
    {
        Body.Children.Clear();
        Body.Children.Add(Title("General"));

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
        Body.Children.Add(Card(
            Row("Launcher shortcut", _shortcut, shortcutNote),
            Row("Open Flash at login", loginToggle, Note(loginSwitch.Note))));

        if (_model.Updates is { } updater)
        {
            Body.Children.Add(Heading("Updates"));
            Body.Children.Add(Card(UpdateRowView(updater)));
        }

        Body.Children.Add(Heading("Launcher"));
        Body.Children.Add(ErgonomicsSections.EscapeCard(_model.Ergonomics));

        if (_model.GameMode is { } guard)
        {
            Body.Children.Add(Heading("Games"));
            Body.Children.Add(GameModeCard(guard));
        }

        if (_model.QuickLook is { } quickLook)
        {
            Body.Children.Add(Heading("Files"));
            Body.Children.Add(Card(
                Row("Space Quick Look", Switch(quickLook.IsEnabled, "Preview files with Space in File Explorer", quickLook.SetEnabled, "flash.settings.space-quick-look"),
                    Note("Press Space on a file in File Explorer to preview it. Never while renaming, in a dialog or in a game."))));
        }

        if (_model.DesktopShell is { } shell)
        {
            Body.Children.Add(Heading("Desktop Shell"));
            Body.Children.Add(DesktopShellCard(shell));
            Body.Children.Add(Heading("Flash Dock"));
            Body.Children.Add(DockCard(shell));
        }

        // As on the Mac, appearance follows the shortcut and login section, the window size before the tone.
        Body.Children.Add(Heading("Appearance"));
        Body.Children.Add(Card(
            Row("Theme", AppearancePicker.Themes(_model), Error(_model.ErrorOf(GeneralPageModel.ThemeControl))),
            Row("Accent", AppearancePicker.Accents(_model), Error(_model.ErrorOf(GeneralPageModel.AccentControl))),
            Row("Window size", Choices("windowsize", GeneralPageModel.WindowSizes, _model.WindowSize, _model.SetWindowSize, "flash.settings.window-size"), Error(_model.ErrorOf(GeneralPageModel.WindowSizeControl))),
            Row("Emoji skin tone", SkinToneRow(), Error(_model.ErrorOf(GeneralPageModel.SkinToneControl)))));

        Body.Children.Add(Heading("Empty window"));
        var count = Field(_model.SuggestionCount.ToString(System.Globalization.CultureInfo.InvariantCulture), "Number of suggestions", "flash.settings.suggestion-count");
        count.LostFocus += (_, _) =>
        {
            if (int.TryParse(count.Text, System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var n) && n != _model.SuggestionCount)
            {
                _model.SetSuggestionCount(n);
            }
        };
        Body.Children.Add(Card(
            Row("Window", Choices("mode", new (string, string)[] { ("expanded", "Expanded"), ("compact", "Compact") }, _model.WindowMode, _model.SetWindowMode), Error(_model.ErrorOf(GeneralPageModel.ModeControl))),
            Row("Show suggestions", Switch(_model.ShowSuggestions, "Show suggestions", _model.SetShowSuggestions), Error(_model.ErrorOf(GeneralPageModel.SuggestionsControl))),
            Row("Number of suggestions", count, Error(_model.ErrorOf(GeneralPageModel.CountControl))),
            PinsRow(),
            Row("Hidden suggestions", Disabled(Button("Reset Hidden Suggestions", _model.ResetHidden), !_model.CanResetHidden), Error(_model.ErrorOf(GeneralPageModel.HiddenControl))),
            Row("Search history", Button("Clear…", ConfirmClear, automationId: "flash.settings.clear-history"), Error(_model.ErrorOf(GeneralPageModel.HistoryControl)))));
    }

    // A waving hand alone does not say which tone it is to a screen reader, so each pill carries the tone's
    // name; the pills are square, as the Mac's tone buttons are.
    private StackPanel SkinToneRow()
    {
        var tones = EmojiGrid.SkinTones;
        var options = new List<(string, string)>();
        foreach (var tone in tones)
        {
            options.Add((tone.Value, tone.Sample));
        }
        var row = Choices("skintone", options, _model.EmojiSkinTone, _model.SetEmojiSkinTone, "flash.settings.skin-tone");
        row.Spacing = Flash.Design.FlashTokens.Space.Xs;
        for (var i = 0; i < row.Children.Count && i < tones.Count; i++)
        {
            if (row.Children[i] is RadioButton pill)
            {
                pill.Width = Flash.Design.FlashTokens.Settings.TonePillSize;
                pill.Height = Flash.Design.FlashTokens.Settings.TonePillSize;
                pill.Padding = new Thickness(0);
                pill.FontSize = Flash.Design.FlashTokens.Emoji.PreviewGlyphSize;
                AutomationProperties.SetAutomationId(pill, $"flash.settings.skin-tone.{tones[i].Value}");
                AutomationProperties.SetName(pill, tones[i].Title);
                ToolTipService.SetToolTip(pill, tones[i].Title);
            }
        }
        return row;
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
        ShowUpdate(updater.State);
        return Row(UpdateRow.Title(updater.RunningVersion, updater.Channel), _updateButton, _updateLine);
    }

    private void ShowUpdate(UpdateState state)
    {
        if (_updateLine is null || _updateButton is null || _model.Updates is not { } updater)
        {
            return;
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

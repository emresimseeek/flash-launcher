using Flash.App.Settings;
using Flash.Kit.HotKey;
using Flash.Kit.Welcome;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using static Flash.App.Welcome.WelcomeParts;
using O = Flash.Design.FlashTokens.Onboarding;
using T = Flash.Design.FlashTokens;

namespace Flash.App.Welcome;

/// <summary>The four pages, rebuilt each time one shows so they always read the services' state now.</summary>
internal sealed partial class WelcomeWindow
{
    // The squircle the Start menu shows, at its largest rendered size so the hero stays sharp.
    private static readonly Uri _heroIcon = new("ms-appx:///Assets/Square44x44Logo.targetsize-256.png");

    private TextBlock? _hotkeyFeedback;

    // Step 1: the app icon, the title, the line, the shortcut it answers to and three highlights.
    private StackPanel WelcomePage()
    {
        var page = Page();
        page.Children.Add(new Image
        {
            Source = new BitmapImage(_heroIcon),
            Width = O.HeroIconSize,
            Height = O.HeroIconSize,
            Margin = new Thickness(0, 0, 0, O.HeroIconBottom),
            HorizontalAlignment = HorizontalAlignment.Center,
        });
        var title = Text(WelcomeModel.Title, "WelcomeHeroTitle");
        title.Margin = new Thickness(0, 0, 0, O.HeroTitleBottom);
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level1);
        page.Children.Add(title);
        var tagline = Text(WelcomeModel.Tagline, "WelcomeBody");
        tagline.MaxWidth = O.SubtitleMaxWidth;
        page.Children.Add(tagline);
        var shortcut = Text(_services.ShortcutLine, "WelcomeLabel");
        shortcut.HorizontalAlignment = HorizontalAlignment.Center;
        shortcut.Margin = new Thickness(0, T.Space.M, 0, 0);
        AutomationProperties.SetAutomationId(shortcut, "flash.welcome.shortcut");
        page.Children.Add(shortcut);
        var pills = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = O.PillGap,
            HorizontalAlignment = HorizontalAlignment.Center,
            Margin = new Thickness(0, O.PillsTop, 0, 0),
        };
        var glyphs = new[] { Symbol.Find, Symbol.Comment, Symbol.Permissions };
        for (var i = 0; i < WelcomeModel.Highlights.Count; i++)
        {
            pills.Children.Add(Pill(glyphs[i % glyphs.Length], WelcomeModel.Highlights[i]));
        }
        page.Children.Add(pills);
        return page;
    }

    // Step 2: three cards; a fixed card writes its combo at once, the custom one records one.
    private StackPanel HotkeyPage()
    {
        var page = Page();
        page.Children.Add(Header(WelcomeModel.HotkeyTitle, WelcomeModel.HotkeySubtitle));
        var cards = new StackPanel { Orientation = Orientation.Horizontal, Spacing = O.CardGap, HorizontalAlignment = HorizontalAlignment.Center };
        cards.Children.Add(HotkeyCard(HotkeyChoice.AltSpace, "Alt + Space", "Fast, one-handed, and free in most apps.", recommended: true,
            Keycaps(WelcomeModel.Keycaps(WelcomeModel.ComboOf(HotkeyChoice.AltSpace)), large: false)));
        cards.Children.Add(HotkeyCard(HotkeyChoice.CtrlSpace, "Ctrl + Space", "A common launcher shortcut. Some input methods use it.", recommended: false,
            Keycaps(WelcomeModel.Keycaps(WelcomeModel.ComboOf(HotkeyChoice.CtrlSpace)), large: false)));
        var recorder = CustomRecorder();
        cards.Children.Add(HotkeyCard(HotkeyChoice.Custom, "Custom", "Record any shortcut you like.", recommended: false,
            (UIElement?)recorder ?? Keycaps(_model.Choice == HotkeyChoice.Custom ? WelcomeModel.Keycaps(_combo) : (string[])["…"], large: false), recorder));
        page.Children.Add(cards);
        _hotkeyFeedback = Text(null, "WelcomeFeedback");
        _hotkeyFeedback.Margin = new Thickness(0, T.Space.L, 0, 0);
        _hotkeyFeedback.MaxWidth = O.SetupMaxWidth;
        AutomationProperties.SetAutomationId(_hotkeyFeedback, "flash.welcome.hotkey.feedback");
        AutomationProperties.SetLiveSetting(_hotkeyFeedback, AutomationLiveSetting.Polite);
        page.Children.Add(_hotkeyFeedback);
        return page;
    }

    private ShortcutRecorderControl? CustomRecorder()
    {
        if (_services.Recorder is not { } recorder || _services.SetHotkey is null)
        {
            return null;
        }
        var shown = _model.Choice == HotkeyChoice.Custom ? _combo : null;
        return new ShortcutRecorderControl(recorder, shown, "flash.welcome.hotkey.recorder", "Custom launcher shortcut")
        {
            Taken = combo => Apply(combo, HotkeyChoice.Custom),
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
    }

    private Button HotkeyCard(HotkeyChoice choice, string title, string note, bool recommended, UIElement stageContent, ShortcutRecorderControl? recorder = null)
    {
        var selected = _model.Choice == choice;
        var stage = new Border
        {
            Style = SettingsUi.StyleOf("WelcomeStage"),
            CornerRadius = new CornerRadius(O.StageRadius),
            BorderThickness = Hairline,
            Height = O.StageHeight,
            Child = stageContent,
        };
        if (stageContent is FrameworkElement content)
        {
            content.HorizontalAlignment = HorizontalAlignment.Center;
            content.VerticalAlignment = VerticalAlignment.Center;
        }
        var heading = new StackPanel { Orientation = Orientation.Horizontal, Spacing = O.TitleGap };
        heading.Children.Add(Text(title, "WelcomeCardTitle"));
        if (recommended)
        {
            heading.Children.Add(Badge("Recommended"));
        }
        var body = new StackPanel { Spacing = O.CardInnerGap };
        body.Children.Add(stage);
        var words = new StackPanel { Spacing = T.Space.Xs };
        words.Children.Add(heading);
        words.Children.Add(Text(note, "WelcomeCardNote"));
        body.Children.Add(words);
        var face = Card(body, selected);
        face.Width = O.CardWidth;
        face.Padding = new Thickness(O.CardPadding);
        var button = new Button { Style = SettingsUi.StyleOf("WelcomeBareButton"), Content = face };
        AutomationProperties.SetName(button, recommended ? $"{title}, recommended" : title);
        AutomationProperties.SetAutomationId(button, choice switch
        {
            HotkeyChoice.AltSpace => "flash.welcome.hotkey.alt-space",
            HotkeyChoice.CtrlSpace => "flash.welcome.hotkey.ctrl-space",
            _ => "flash.welcome.hotkey.custom",
        });
        AutomationProperties.SetItemStatus(button, selected ? "Selected" : "");
        if (!selected)
        {
            button.PointerEntered += (_, _) => face.Style = SettingsUi.StyleOf("WelcomeCardHover");
            button.PointerExited += (_, _) => face.Style = SettingsUi.StyleOf("WelcomeCard");
        }
        button.Click += (_, _) =>
        {
            if (WelcomeModel.ComboOf(choice) is { } combo)
            {
                _ = Apply(combo, choice);
            }
            else
            {
                recorder?.Begin();
            }
        };
        return button;
    }

    // Writes a combo through Settings' checks; a refusal stays on the page and keeps the card that was chosen.
    private string? Apply(Combo combo, HotkeyChoice choice)
    {
        if (_services.SetHotkey is not { } set)
        {
            return null;
        }
        var (error, warning) = set(combo);
        if (error is null)
        {
            _combo = combo;
            _model.Select(choice);
            // The recorder that took the combo is still in its own handler: the page is rebuilt after it.
            _ = DispatcherQueue.TryEnqueue(() =>
            {
                if (_model.Step == WelcomeStep.Hotkey)
                {
                    Show();
                    Feedback(warning, warn: true);
                }
            });
            return warning;
        }
        Feedback(error, warn: false);
        return error;
    }

    private void Feedback(string? line, bool warn)
    {
        if (_hotkeyFeedback is { } feedback)
        {
            feedback.Style = SettingsUi.StyleOf(warn ? "WelcomeFeedbackWarning" : "WelcomeFeedback");
            feedback.Text = line ?? "";
        }
    }

    // Step 3: the optional Windows switches, two cards to a row; a service that is off hides its card.
    private StackPanel SetupPage()
    {
        var page = Page();
        page.Children.Add(Header(WelcomeModel.SetupTitle, WelcomeModel.SetupSubtitle));
        var cards = new List<Border>();
        if (_services.Login is { } login)
        {
            var state = login.Switch;
            var toggle = SettingsUi.Switch(state.IsOn, "Open Flash at login", on => _ = ToggleLogin(on), "flash.welcome.login");
            toggle.IsEnabled = state.CanToggle;
            cards.Add(SetupCard(Symbol.Go, "Open at login", state.Note ?? "Start Flash when you sign in to Windows.", toggle));
        }
        if (_services.QuickLook is { } quickLook)
        {
            cards.Add(SetupCard(Symbol.Preview, "Space Quick Look", "Press Space on a file in File Explorer to preview it.",
                SettingsUi.Switch(quickLook.IsEnabled, "Preview files with Space in File Explorer", quickLook.SetEnabled, "flash.welcome.quick-look")));
        }
        if (_services.GameMode is { } guard)
        {
            cards.Add(SetupCard(Symbol.Pause, "Game Mode Guard", "Pause Flash hotkeys while a fullscreen game runs.",
                SettingsUi.Switch(guard.Settings.Enabled, "Pause Flash hotkeys in fullscreen games", guard.SetEnabled, "flash.welcome.game-mode")));
        }
        if (_services.Shell is { } shell)
        {
            var s = shell.Settings;
            cards.Add(SetupCard(Symbol.Target, "Flash Island", "Preview: a floating pill for timers and media.",
                SettingsUi.Switch(s.IslandEnabled, "Show the floating island at the top of the screen", shell.SetIsland, "flash.welcome.island")));
            cards.Add(SetupCard(Symbol.FullScreen, "Flash Top Bar", "Preview: a thin bar with the clock and quick chips.",
                SettingsUi.Switch(s.TopBarEnabled, "Show the thin bar across the top of the screen", shell.SetTopBar, "flash.welcome.top-bar")));
            cards.Add(SetupCard(Symbol.AllApps, "Flash Dock", "Preview: your apps and folders on a screen edge.",
                SettingsUi.Switch(s.Dock.Enabled, "Show the dock on a screen edge", shell.SetDock, "flash.welcome.dock")));
        }
        var grid = new Grid { ColumnSpacing = O.SetupCardGap, RowSpacing = O.SetupCardGap, MaxWidth = O.SetupMaxWidth };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        for (var i = 0; i < cards.Count; i++)
        {
            if (i % 2 == 0)
            {
                grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            }
            Grid.SetRow(cards[i], i / 2);
            Grid.SetColumn(cards[i], i % 2);
            grid.Children.Add(cards[i]);
        }
        page.Children.Add(grid);
        return page;
    }

    private async Task ToggleLogin(bool on)
    {
        if (_services.Login is { } login)
        {
            await login.ToggleAsync(on);
            Show();
        }
    }

    private async Task RefreshLogin()
    {
        if (_services.Login is { } login)
        {
            await login.RefreshAsync();
            if (_model.Step == WelcomeStep.Setup)
            {
                Show();
            }
        }
    }

    // Step 4: the chosen shortcut as large keycaps, the line that names it, and the confetti over it all.
    private StackPanel ReadyPage()
    {
        var page = Page();
        var caps = Keycaps(WelcomeModel.Keycaps(_combo), large: true);
        caps.Margin = new Thickness(0, 0, 0, O.ReadyKeyBottom);
        AutomationProperties.SetAccessibilityView(caps, AccessibilityView.Raw);
        page.Children.Add(caps);
        var title = Text(WelcomeModel.ReadyTitle(_combo), "WelcomeTitle");
        title.Margin = new Thickness(0, 0, 0, O.ReadyTitleBottom);
        AutomationProperties.SetHeadingLevel(title, AutomationHeadingLevel.Level1);
        AutomationProperties.SetAutomationId(title, "flash.welcome.ready");
        page.Children.Add(title);
        var line = Text(WelcomeModel.ReadySubtitle, "WelcomeBody");
        line.MaxWidth = O.SubtitleMaxWidth;
        page.Children.Add(line);
        return page;
    }
}

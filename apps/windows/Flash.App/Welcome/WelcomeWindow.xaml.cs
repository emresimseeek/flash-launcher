using Flash.App.Settings;
using Flash.Kit.HotKey;
using Flash.Kit.Welcome;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Shapes;
using Windows.System;
using O = Flash.Design.FlashTokens.Onboarding;
using T = Flash.Design.FlashTokens;

namespace Flash.App.Welcome;

/// <summary>
/// The first-run window: four pages (welcome, hotkey, Windows setup, ready) on the obsidian window surface,
/// with the step's aura behind them, step dots and a navigation capsule below, and confetti on the last page.
/// Every way out, the window's own close button included, keeps it from coming back on its own.
/// </summary>
internal sealed partial class WelcomeWindow : Window
{
    private readonly WelcomeServices _services;
    private readonly WelcomeModel _model;
    private Combo? _combo;

    /// <summary>Raised when the window closed.</summary>
    public event Action? Gone;

    public WelcomeWindow(WelcomeServices services)
    {
        _services = services;
        _model = services.Model;
        _combo = services.Registered;
        _model.Select(WelcomeModel.ChoiceOf(_combo));
        InitializeComponent();
        _ = WindowGlue.Apply(this, TitleBarArea, T.Settings.WelcomeWidth, T.Settings.WelcomeHeight, resizable: false);
        Layout.Padding = new Thickness(O.PadH, O.PadV, O.PadH, O.PadV);
        Footer.Height = O.FooterHeight;
        Rim.BorderThickness = new Thickness(T.Launcher.DividerWidth);
        StyleFooter();
        Root.Loaded += (_, _) =>
        {
            TitleBarArea.Height = AppWindow.TitleBar.Height / (Root.XamlRoot?.RasterizationScale ?? 1);
            PaintAura();
        };
        Root.ActualThemeChanged += (_, _) => PaintAura();
        Root.PreviewKeyDown += OnKey;
        Activated += (_, e) =>
        {
            if (e.WindowActivationState != WindowActivationState.Deactivated && _model.Step == WelcomeStep.Setup)
            {
                _ = RefreshLogin();
            }
        };
        Closed += (_, _) =>
        {
            _services.Recorder?.Cancel();
            StopConfetti();
            if (!_model.IsFinished)
            {
                _model.Finish();
            }
            Gone?.Invoke();
        };
        PrimaryButton.Click += (_, _) => Primary();
        BackButton.Click += (_, _) => Back();
        SkipButton.Click += (_, _) => Finish(null);
        Hover(BackButton, BackFace, "WelcomeSecondaryFace", "WelcomeSecondaryFaceHover");
        Hover(SkipButton, SkipFace, "WelcomeSecondaryFace", "WelcomeSecondaryFaceHover");
        Hover(PrimaryButton, PrimaryFace, "WelcomePrimaryFace", "WelcomePrimaryFaceHover");
        _model.StepChanged += _ => Show();
        Show();
        // The first focus goes to the primary action Enter runs, not to the first control in tab order, so a
        // keyboard start rings Get Started rather than Skip setup.
        Root.Loaded += (_, _) => PrimaryButton.Focus(FocusState.Programmatic);
    }

    /// <summary>The window root, whose theme follows the appearance setting.</summary>
    public FrameworkElement RootElement => Root;

    // The capsule and its two buttons: pill shapes, the keycaps' hairlines, the gap between label and keycap.
    private void StyleFooter()
    {
        var hairline = new Thickness(T.Launcher.DividerWidth);
        var pill = new CornerRadius(O.CapsuleButtonHeight);
        Capsule.CornerRadius = pill;
        Capsule.BorderThickness = hairline;
        Capsule.Padding = new Thickness(O.CapsulePad);
        CapsuleRow.Spacing = O.CapsulePad;
        Dots.Spacing = O.DotGap;
        DotsPart.Margin = new Thickness(T.Space.Xs, 0, T.Space.L, 0);
        foreach (var (face, padH, content) in new[] { (BackFace, O.CapsuleSecondaryPadH, BackContent), (PrimaryFace, O.CapsulePrimaryPadH, PrimaryContent), (SkipFace, O.CapsuleSecondaryPadH, (StackPanel?)null) })
        {
            face.CornerRadius = pill;
            face.Height = O.CapsuleButtonHeight;
            face.Padding = new Thickness(padH, 0, padH, 0);
            if (content is not null)
            {
                content.Spacing = O.CapsuleButtonGap;
            }
        }
        // The system focus ring follows a control's corner radius: a bare button around a pill face takes the pill's,
        // so the ring is a rounded accent pill just outside the face, never a sharp rectangle.
        foreach (var button in new[] { BackButton, PrimaryButton, SkipButton })
        {
            button.CornerRadius = pill;
            button.FocusVisualMargin = new Thickness(-T.Launcher.FocusRingWidth);
            button.FocusVisualPrimaryThickness = new Thickness(T.Launcher.FocusRingWidth);
            button.FocusVisualSecondaryThickness = new Thickness(0);
        }
        if (SkipFace.Child is FrameworkElement skipText)
        {
            skipText.VerticalAlignment = VerticalAlignment.Center;
        }
        foreach (var cap in new[] { BackKeycap, PrimaryKeycap })
        {
            cap.CornerRadius = new CornerRadius(O.CapsuleKeycapRadius);
            cap.BorderThickness = hairline;
            cap.Height = O.CapsuleKeycapHeight;
            cap.MinWidth = O.CapsuleKeycapHeight;
            cap.Padding = new Thickness(O.CapsuleKeycapPadH, 0, O.CapsuleKeycapPadH, 0);
        }
        CapsuleDivider.Width = T.Launcher.DividerWidth;
        CapsuleDivider.Height = O.CapsuleDividerHeight;
    }

    // Repaints the page, the dots and the footer for the model's step.
    private void Show()
    {
        _services.Recorder?.Cancel();
        StepHost.Children.Clear();
        StepHost.Children.Add(_model.Step switch
        {
            WelcomeStep.Welcome => WelcomePage(),
            WelcomeStep.Hotkey => HotkeyPage(),
            WelcomeStep.Setup => SetupPage(),
            _ => ReadyPage(),
        });
        Dots.Children.Clear();
        for (var i = 0; i < WelcomeModel.StepCount; i++)
        {
            Dots.Children.Add(new Ellipse
            {
                Width = O.DotSize,
                Height = O.DotSize,
                Style = SettingsUi.StyleOf(i == (int)_model.Step ? "WelcomeDotActive" : "WelcomeDot"),
            });
        }
        AutomationProperties.SetName(DotsPart, _model.StepLabel);
        PrimaryLabel.Text = _model.PrimaryTitle;
        AutomationProperties.SetName(PrimaryButton, _model.PrimaryTitle);
        // The last page's button finishes the window: it carries the id the first-launch scenario presses.
        AutomationProperties.SetAutomationId(PrimaryButton, _model.Step == WelcomeStep.Ready ? "flash.welcome.done" : "flash.welcome.next");
        var back = _model.CanGoBack ? Visibility.Visible : Visibility.Collapsed;
        BackButton.Visibility = back;
        CapsuleDivider.Visibility = back;
        SkipButton.Visibility = _model.Step == WelcomeStep.Ready ? Visibility.Collapsed : Visibility.Visible;
        PaintAura();
        if (_model.Step == WelcomeStep.Ready)
        {
            StartConfetti();
        }
        else
        {
            StopConfetti();
        }
    }

    private void Primary()
    {
        if (_model.GoNext())
        {
            Finish(_services.OpenLauncher);
        }
    }

    private void Back() => _model.GoBack();

    // Enter and Esc drive the capsule, except while the custom card's recorder listens for a combo.
    private void OnKey(object sender, KeyRoutedEventArgs e)
    {
        if (_services.Recorder?.Recording == true)
        {
            return;
        }
        if (e.Key == VirtualKey.Enter && e.OriginalSource is not ButtonBase)
        {
            Primary();
            e.Handled = true;
        }
        else if (e.Key == VirtualKey.Escape && _model.CanGoBack)
        {
            Back();
            e.Handled = true;
        }
    }

    // Each way out keeps the window from coming back on its own.
    private void Finish(Action? then)
    {
        _model.Finish();
        Close();
        then?.Invoke();
    }

    // A face that brightens under the pointer: the bare button has no visual states of its own.
    private static void Hover(Button button, Border face, string rest, string hover)
    {
        button.PointerEntered += (_, _) => face.Style = SettingsUi.StyleOf(hover);
        button.PointerExited += (_, _) => face.Style = SettingsUi.StyleOf(rest);
    }
}

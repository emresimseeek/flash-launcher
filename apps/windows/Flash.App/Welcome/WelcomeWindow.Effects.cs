using System.Diagnostics;
using Flash.App.Look;
using Flash.Design;
using Flash.Kit.Welcome;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using AuraColour = Flash.Design.FlashTokens.Color.OnboardingAura;
using ConfettiColour = Flash.Design.FlashTokens.Color.Confetti;
using O = Flash.Design.FlashTokens.Onboarding;

namespace Flash.App.Welcome;

/// <summary>The step aura and the last page's confetti: both decoration, both drawn from tokens, both left
/// out in high contrast, and the confetti also when Windows turns animations off.</summary>
internal sealed partial class WelcomeWindow
{
    // Where the aura's mid stop sits and where it has faded out, as fractions of its radius (the Mac's stops).
    private const double AuraMidStop = 0.46;
    private const double AuraEndStop = 0.78;

    private readonly Windows.UI.ViewManagement.UISettings _uiSettings = new();
    private readonly Windows.UI.ViewManagement.AccessibilitySettings _accessibility = new();
    private DispatcherQueueTimer? _confettiTimer;
    private ConfettiField? _confetti;
    private readonly List<Rectangle> _pieces = [];

    private bool Dark => Root.ActualTheme != ElementTheme.Light;

    private void PaintAura()
    {
        if (_accessibility.HighContrast)
        {
            Aura.Visibility = Visibility.Collapsed;
            return;
        }

        var (primary, mid) = _model.Step switch
        {
            WelcomeStep.Welcome => (AuraColour.Step1Primary, AuraColour.Step1Mid),
            WelcomeStep.Hotkey => (AuraColour.Step2Primary, AuraColour.Step2Primary),
            WelcomeStep.Setup => (AuraColour.Step3Primary, AuraColour.Step3Primary),
            _ => (AuraColour.Step4Primary, AuraColour.Step4Mid),
        };
        var brush = new RadialGradientBrush();
        brush.GradientStops.Add(new GradientStop { Color = Tint(primary, O.AuraPeakOpacity), Offset = 0 });
        brush.GradientStops.Add(new GradientStop { Color = Tint(mid, O.AuraMidOpacity), Offset = AuraMidStop });
        brush.GradientStops.Add(new GradientStop { Color = Tint(mid, 0), Offset = AuraEndStop });
        Aura.Background = brush;
        Aura.Width = O.AuraWidth;
        Aura.Height = O.AuraHeight;
        // The hotkey page's aura sits behind its title; every other page's behind the middle.
        Aura.VerticalAlignment = _model.Step == WelcomeStep.Hotkey ? VerticalAlignment.Top : VerticalAlignment.Center;
        Aura.Visibility = Visibility.Visible;
    }

    private Windows.UI.Color Tint(ThemedColor role, double opacity)
    {
        var colour = TokenColor.For(role, Dark);
        colour.A = (byte)Math.Round(byte.MaxValue * opacity);
        return colour;
    }

    private void StartConfetti()
    {
        if (_confettiTimer is not null || !_uiSettings.AnimationsEnabled || _accessibility.HighContrast || Root.ActualWidth <= 0)
        {
            return;
        }

        ThemedColor[] palette = [ConfettiColour.SapphireLight, ConfettiColour.Sapphire, ConfettiColour.White, ConfettiColour.Emerald, ConfettiColour.Violet, ConfettiColour.Gold, ConfettiColour.Coral];
        var brushes = palette.Select(role => TokenColor.Brush(Dark ? role.Dark : role.Light)).ToArray();
        _confetti = new ConfettiField(Root.ActualWidth, Root.ActualHeight, (int)O.ConfettiCount, brushes.Length, O.ConfettiSpeed, O.ConfettiGravity, O.ConfettiSeconds, Environment.TickCount);
        foreach (var piece in _confetti.Pieces)
        {
            var rect = new Rectangle
            {
                Width = O.ConfettiWidth,
                Height = O.ConfettiHeight,
                Fill = brushes[piece.Colour],
                RenderTransformOrigin = new Windows.Foundation.Point(0.5, 0.5),
                RenderTransform = new CompositeTransform(),
            };
            _pieces.Add(rect);
            ConfettiLayer.Children.Add(rect);
        }
        Place();
        var clock = Stopwatch.StartNew();
        var last = TimeSpan.Zero;
        _confettiTimer = DispatcherQueue.CreateTimer();
        _confettiTimer.Interval = TimeSpan.FromMilliseconds(16);
        _confettiTimer.Tick += (_, _) =>
        {
            var now = clock.Elapsed;
            _confetti?.Advance((now - last).TotalSeconds);
            last = now;
            if (_confetti is null || _confetti.IsDone)
            {
                StopConfetti();
                return;
            }
            Place();
        };
        _confettiTimer.Start();
    }

    private void Place()
    {
        if (_confetti is not { } field)
        {
            return;
        }
        var fade = 1 - (field.Progress * field.Progress);
        for (var i = 0; i < _pieces.Count && i < field.Pieces.Count; i++)
        {
            var p = field.Pieces[i];
            if (_pieces[i].RenderTransform is CompositeTransform t)
            {
                t.TranslateX = p.X;
                t.TranslateY = p.Y;
                t.Rotation = p.Angle;
            }
            _pieces[i].Opacity = fade;
        }
    }

    private void StopConfetti()
    {
        _confettiTimer?.Stop();
        _confettiTimer = null;
        _confetti = null;
        _pieces.Clear();
        ConfettiLayer.Children.Clear();
    }
}

using Flash.App.Notes;
using Flash.Design;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;

namespace Flash.App.AI;

/// <summary>
/// The three-dot "thinking" pulse: the lit dot walks left to right while the model has not answered yet. A
/// dispatcher timer steps it only while the dots are in the visual tree, so a hidden window or a finished answer
/// costs no ticks. Every size and brush is a token.
/// </summary>
internal static class AiThinkingPulse
{
    // One step of the walk; three steps make one sweep, close to the Mac's pulse period.
    private static readonly TimeSpan _step = TimeSpan.FromMilliseconds(220);

    /// <summary>A pulse, optionally followed by a caption ("Thinking…").</summary>
    public static StackPanel Create(string? caption = null)
    {
        var row = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetName(row, caption ?? "Thinking");
        var dots = new[] { Dot(), Dot(), Dot() };
        foreach (var dot in dots)
        {
            row.Children.Add(dot);
        }
        if (caption is not null)
        {
            var text = NotesLook.Line(caption, "SettingsNote", FlashTokens.Font.Size.Footer, "FlashTextTertiaryBrush");
            text.Margin = new Thickness(FlashTokens.Space.Xs, 0, 0, 0);
            row.Children.Add(text);
        }
        var lit = 0;
        var timer = new DispatcherTimer { Interval = _step };
        timer.Tick += (_, _) =>
        {
            lit = (lit + 1) % dots.Length;
            Paint(dots, lit);
        };
        Paint(dots, lit);
        row.Loaded += (_, _) => timer.Start();
        row.Unloaded += (_, _) => timer.Stop();
        return row;
    }

    private static void Paint(Ellipse[] dots, int lit)
    {
        for (var i = 0; i < dots.Length; i++)
        {
            dots[i].Fill = NotesLook.Brush(i == lit ? "FlashAccentFillBrush" : i == (lit + dots.Length - 1) % dots.Length
                ? "FlashAccentTextBrush" : "FlashTextTertiaryBrush");
        }
    }

    private static Ellipse Dot() => new()
    {
        Width = FlashTokens.Ai.PulseDotSize,
        Height = FlashTokens.Ai.PulseDotSize,
        VerticalAlignment = VerticalAlignment.Center,
    };
}

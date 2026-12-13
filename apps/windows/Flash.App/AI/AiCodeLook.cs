using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.AI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.AI;

/// <summary>
/// The AI replies' fenced code cards (language header, Copy Code, syntax colours from the Kit's one-pass
/// tokenizer) and the jewel badges of the chat (a tinted tile or circle holding one symbol). Every brush is a
/// theme brush, so the colours follow dark, light and high contrast.
/// </summary>
internal static class AiCodeLook
{
    /// <summary>A recessed code card: the language and a Copy Code pill over the coloured, selectable code.</summary>
    public static Border CodeBlock(string text, string language, Action<string> copyCode, string copyId)
    {
        var langLabel = new TextBlock
        {
            Text = string.IsNullOrWhiteSpace(language) ? "code" : language,
            FontFamily = NotesLook.Mono,
            FontSize = FlashTokens.Font.Size.Keycap,
            Foreground = NotesLook.Brush("FlashTextTertiaryBrush"),
            VerticalAlignment = VerticalAlignment.Center,
        };
        Button? copy = null;
        copy = NotesLook.Pill(copyId, "Copy Code", () =>
        {
            copyCode(text);
            if (copy is not null)
            {
                copy.Content = NotesLook.Face(Symbol.Accept, "Copied", "FlashAccentPaletteGreenTextBrush");
            }
        });
        copy.Content = NotesLook.Face(Symbol.Copy, "Copy Code", "FlashTextSecondaryBrush");
        NotesLook.Paint(copy, isActive: false, "FlashFillControlBrush");

        var header = new Grid
        {
            Height = FlashTokens.Ai.CodeHeaderHeight,
            Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, 0),
            Background = NotesLook.Brush("FlashBgCardBrush"),
        };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(langLabel, 0);
        Grid.SetColumn(copy, 1);
        header.Children.Add(langLabel);
        header.Children.Add(copy);

        var body = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Padding = new Thickness(FlashTokens.Space.S),
            Content = Highlighted(text, language),
        };

        var stack = new StackPanel { Spacing = 0 };
        stack.Children.Add(header);
        stack.Children.Add(NotesLook.Hairline(isVertical: false));
        stack.Children.Add(body);

        return new Border
        {
            Background = NotesLook.Brush("FlashFillCodeBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.Ai.CodeCardRadius),
            Child = stack,
        };
    }

    /// <summary>The code as one selectable paragraph of coloured runs, one run per merged token.</summary>
    public static RichTextBlock Highlighted(string text, string language)
    {
        var block = new RichTextBlock
        {
            FontFamily = NotesLook.Mono,
            FontSize = FlashTokens.Font.Size.Code,
            Foreground = NotesLook.Brush("FlashTextPrimaryBrush"),
            IsTextSelectionEnabled = true,
            TextWrapping = TextWrapping.NoWrap,
        };
        AutomationProperties.SetName(block, string.IsNullOrWhiteSpace(language) ? "Code" : $"{language} code");
        var paragraph = new Paragraph();
        var brushes = new Brush?[Enum.GetValues<CodeTokenKind>().Length];
        foreach (var token in CodeSyntaxTokenizer.Tokenize(text, language))
        {
            var run = new Run { Text = text.Substring(token.Start, token.Length) };
            if (token.Kind != CodeTokenKind.Plain)
            {
                run.Foreground = brushes[(int)token.Kind] ??= NotesLook.Brush(CodeSyntaxTokenizer.BrushKeyOf(token.Kind));
            }
            if (token.Kind == CodeTokenKind.Comment)
            {
                run.FontStyle = Windows.UI.Text.FontStyle.Italic;
            }
            paragraph.Inlines.Add(run);
        }
        block.Blocks.Add(paragraph);
        return block;
    }

    /// <summary>
    /// A jewel badge: <paramref name="symbol"/> on a solid palette fill (the fill's own on-fill ink), as a
    /// rounded tile of <paramref name="radius"/> or, with a radius of the full size (clamped), a circle.
    /// </summary>
    public static Border Jewel(Symbol symbol, string tone, double size, double radius, double glyph) => new()
    {
        Width = size,
        Height = size,
        CornerRadius = new CornerRadius(radius),
        Background = NotesLook.Brush($"FlashAccentPalette{tone}FillBrush"),
        VerticalAlignment = VerticalAlignment.Center,
        Child = new Viewbox
        {
            Width = glyph,
            Height = glyph,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Child = new SymbolIcon { Symbol = symbol, Foreground = NotesLook.Brush($"FlashAccentPalette{tone}OnFillBrush") },
        },
    };
}

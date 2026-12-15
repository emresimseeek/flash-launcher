using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Notes;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;

namespace Flash.App.AI;

/// <summary>
/// An AI answer drawn as Markdown that grows in place: each update parses the text into blocks and keeps every
/// view whose block reads the same as before, so a streaming answer rebuilds only its last block (often one
/// paragraph or one code card), never the whole reply. Headings, paragraphs, code cards with Copy and Wrap Lines,
/// tables, numbered, bulleted and nested lists, task lists, quotes and rules. Every metric and brush is a token.
/// </summary>
internal sealed class AiMarkdownView
{
    private readonly List<(AiBlock Block, FrameworkElement View)> _shown = [];
    private readonly Action<string> _copyCode;
    private readonly string _automationPrefix;
    private string _text = "";

    /// <summary>An empty view; <paramref name="copyCode"/> copies a code block's text.</summary>
    public AiMarkdownView(Action<string> copyCode, string automationPrefix)
    {
        _copyCode = copyCode;
        _automationPrefix = automationPrefix;
        AutomationProperties.SetAutomationId(Root, automationPrefix + ".markdown");
    }

    /// <summary>The panel the blocks sit in.</summary>
    public StackPanel Root { get; } = new() { Spacing = FlashTokens.Space.S };

    /// <summary>How many block views were built since the view was made (a test and a trace read it).</summary>
    public int BuiltBlocks { get; private set; }

    /// <summary>Shows <paramref name="text"/>, rebuilding only the blocks that changed since the last update.</summary>
    public void Update(string text)
    {
        if (text == _text)
        {
            return;
        }
        _text = text;
        var blocks = AiMarkdownBlocks.Parse(text);
        var keep = 0;
        while (keep < _shown.Count && keep < blocks.Count && blocks[keep].DrawsLike(_shown[keep].Block))
        {
            keep++;
        }
        while (_shown.Count > keep)
        {
            Root.Children.RemoveAt(_shown.Count - 1);
            _shown.RemoveAt(_shown.Count - 1);
        }
        for (var i = keep; i < blocks.Count; i++)
        {
            var view = Build(blocks[i], i);
            BuiltBlocks++;
            _shown.Add((blocks[i], view));
            Root.Children.Add(view);
        }
    }

    /// <summary>A whole answer drawn once (a kept message).</summary>
    public static StackPanel Render(string text, Action<string> copyCode, string automationPrefix)
    {
        var view = new AiMarkdownView(copyCode, automationPrefix);
        view.Update(text);
        return view.Root;
    }

    private FrameworkElement Build(AiBlock block, int index) => block.Kind switch
    {
        AiBlockKind.Heading => Inline(block.Text, block.Level switch
        {
            1 => ("SettingsPageTitle", FlashTokens.Font.Size.Heading1),
            2 => ("SettingsHeading", FlashTokens.Font.Size.Heading2),
            _ => ("SettingsSubheading", FlashTokens.Font.Size.Heading3),
        }, "FlashTextPrimaryBrush"),
        AiBlockKind.Code => AiCodeLook.CodeBlock(block.Text, block.Language, _copyCode, $"{_automationPrefix}.code-copy.{index}"),
        AiBlockKind.Table => Table(block),
        AiBlockKind.Bullet => Item(Marker("•", "FlashAccentTextBrush"), block),
        AiBlockKind.Ordered => Item(Marker(block.Marker + ".", "FlashTextSecondaryBrush"), block),
        AiBlockKind.Task => Item(TaskBox(block.Checked), block, block.Checked ? "FlashTextTertiaryBrush" : "FlashTextPrimaryBrush"),
        AiBlockKind.Quote => Beside(new Border { Width = FlashTokens.Page.QuoteBarWidth, Background = NotesLook.Brush("FlashAccentFillBrush") },
            Inline(block.Text, ("SettingsBody", FlashTokens.Font.Size.Body), "FlashTextSecondaryBrush")),
        AiBlockKind.Rule => Rule(),
        _ => Inline(block.Text, ("SettingsBody", FlashTokens.Font.Size.Body), "FlashTextPrimaryBrush"),
    };

    /// <summary>A selectable, wrapping line with the inline styles (bold, italic, code spans, links).</summary>
    public static TextBlock Inline(string text, (string Style, double Size) look, string brush)
    {
        var line = AiLook.Wrapped("", look.Style, look.Size, brush);
        foreach (var span in InlineMarkdown.Parse(text))
        {
            var run = new Run { Text = span.Text };
            if (span.Style.HasFlag(InlineStyle.Bold))
            {
                run.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Bold);
            }
            if (span.Style.HasFlag(InlineStyle.Italic))
            {
                run.FontStyle = Windows.UI.Text.FontStyle.Italic;
            }
            if (span.Style.HasFlag(InlineStyle.Code))
            {
                run.FontFamily = NotesLook.Mono;
                run.FontSize = FlashTokens.Font.Size.Code;
                run.Foreground = NotesLook.Brush("FlashAccentTextBrush");
            }
            if (span.Style.HasFlag(InlineStyle.Strikethrough))
            {
                run.TextDecorations = Windows.UI.Text.TextDecorations.Strikethrough;
            }
            if (span.Link is not { } address)
            {
                line.Inlines.Add(run);
                continue;
            }
            var link = new Hyperlink { NavigateUri = address, Foreground = NotesLook.Brush("FlashAccentTextBrush") };
            link.Inlines.Add(run);
            line.Inlines.Add(link);
        }
        return line;
    }

    private static Grid Item(FrameworkElement marker, AiBlock block, string brush = "FlashTextPrimaryBrush")
    {
        var row = Beside(marker, Inline(block.Text, ("SettingsBody", FlashTokens.Font.Size.Body), brush));
        row.Margin = new Thickness(block.Level * FlashTokens.Space.L, 0, 0, 0);
        return row;
    }

    private static TextBlock Marker(string text, string brush)
    {
        var marker = AiLook.Wrapped(text, "SettingsBody", FlashTokens.Font.Size.Body, brush);
        marker.IsTextSelectionEnabled = false;
        marker.MinWidth = FlashTokens.Space.L;
        return marker;
    }

    // A read-only tick box: the answer reports a state, it is not a form.
    private static Border TaskBox(bool ticked) => new()
    {
        Width = FlashTokens.Font.Size.Body,
        Height = FlashTokens.Font.Size.Body,
        Margin = new Thickness(0, FlashTokens.Space.Xs - SettingsLayout.Border, 0, 0),
        VerticalAlignment = VerticalAlignment.Top,
        CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
        BorderThickness = new Thickness(SettingsLayout.Border),
        BorderBrush = NotesLook.Brush(ticked ? "FlashAccentFillBrush" : "FlashStrokeControlBrush"),
        Background = NotesLook.Brush(ticked ? "FlashAccentFillBrush" : "FlashFillFieldBrush"),
        Child = ticked ? NotesLook.Glyph(Symbol.Accept, FlashTokens.Font.Size.Keycap, "FlashAccentOnFillBrush") : null,
    };

    private static Border Rule() => new()
    {
        Height = FlashTokens.Launcher.DividerWidth,
        Margin = new Thickness(0, FlashTokens.Space.S, 0, FlashTokens.Space.S),
        Background = NotesLook.Brush("FlashStrokeDividerBrush"),
    };

    // A table in a rounded frame: the header row on the card fill, hairlines between rows, columns sized to their
    // content and scrolled sideways when the answer is narrower than the table.
    private static FrameworkElement Table(AiBlock block)
    {
        var grid = new Grid();
        var columns = block.Rows.Count == 0 ? 0 : block.Rows[0].Count;
        for (var c = 0; c < columns; c++)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        }
        for (var r = 0; r < block.Rows.Count; r++)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var header = r == 0;
            for (var c = 0; c < columns; c++)
            {
                var text = Inline(block.Rows[r][c], (header ? "SettingsBodyMedium" : "SettingsBody", FlashTokens.Font.Size.Footer), "FlashTextPrimaryBrush");
                text.TextAlignment = block.Aligns[c] switch
                {
                    AiTableAlign.Center => TextAlignment.Center,
                    AiTableAlign.Right => TextAlignment.Right,
                    _ => TextAlignment.Left,
                };
                var cell = new Border
                {
                    Padding = new Thickness(FlashTokens.Ai.TableCellPadH, FlashTokens.Ai.TableCellPadV, FlashTokens.Ai.TableCellPadH, FlashTokens.Ai.TableCellPadV),
                    Background = NotesLook.Brush(header ? "FlashBgCardBrush" : "FlashBgWindowBrush"),
                    BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
                    BorderThickness = new Thickness(c == 0 ? 0 : SettingsLayout.Border, r == 0 ? 0 : SettingsLayout.Border, 0, 0),
                    Child = text,
                };
                Grid.SetRow(cell, r);
                Grid.SetColumn(cell, c);
                grid.Children.Add(cell);
            }
        }
        var frame = new Border
        {
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            CornerRadius = new CornerRadius(FlashTokens.Ai.CodeCardRadius),
            HorizontalAlignment = HorizontalAlignment.Left,
            Child = grid,
        };
        AutomationProperties.SetName(frame, $"Table, {block.Rows.Count} rows");
        return new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            HorizontalScrollMode = ScrollMode.Auto,
            VerticalScrollMode = ScrollMode.Disabled,
            Content = frame,
        };
    }

    private static Grid Beside(FrameworkElement lead, FrameworkElement text)
    {
        var grid = new Grid { ColumnSpacing = FlashTokens.Space.S };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(text, 1);
        grid.Children.Add(lead);
        grid.Children.Add(text);
        return grid;
    }
}

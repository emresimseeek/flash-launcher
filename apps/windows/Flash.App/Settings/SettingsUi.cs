using System.Runtime.CompilerServices;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Flash.App.Settings;

/// <summary>
/// The settings surfaces' building blocks, built in code without bindings: each takes its look from a
/// SettingsStyles style and its offsets from SettingsLayout, so a page holds no design value of its own.
/// </summary>
internal static class SettingsUi
{
    // The card veil each window asked for, by its XAML root; a card in any other window draws opaque.
    private static readonly ConditionalWeakTable<XamlRoot, StrongBox<double>> _cardVeils = new();

    // Marks a card's fill, so a veil change can find the fills already on screen.
    private const string CardFillTag = "flash.settings.card-fill";

    // More choices than this read as a drop-down, as Windows 11 Settings shows a long list of options.
    private const int SegmentLimit = 5;
    /// <summary>A style of the app's resources. A pattern check, never a cast: explicit casts of objects
    /// read back from WinUI threw under NativeAOT.</summary>
    internal static Style StyleOf(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Style style ? style : null!;

    /// <summary>A data template of the app's resources, read the same way.</summary>
    // No managed code constructs a DataTemplate, so without this the trimmed app could not cast the
    // resource and every settings list drew its rows' indexes instead of the template.
    [WinRT.DynamicWindowsRuntimeCast(typeof(DataTemplate))]
    internal static DataTemplate TemplateOf(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is DataTemplate template ? template : null!;

    /// <summary>A text in one of the settings text styles; null text collapses it.</summary>
    public static TextBlock Text(string? text, string style = "SettingsBody", string? automationId = null)
    {
        var block = new TextBlock { Style = StyleOf(style), Text = text ?? "", Visibility = text is null ? Visibility.Collapsed : Visibility.Visible };
        if (automationId is not null)
        {
            AutomationProperties.SetAutomationId(block, automationId);
        }
        return block;
    }

    /// <summary>A title inside a surface (the store's detail); a settings page's own title is the window
    /// header's.</summary>
    public static TextBlock Title(string text)
    {
        var title = Text(text, "SettingsPageTitle");
        title.Margin = new Thickness(0, SettingsLayout.TitleTop, 0, SettingsLayout.GroupGap);
        AutomationProperties.SetHeadingLevel(title, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level1);
        return title;
    }

    /// <summary>A group heading.</summary>
    public static TextBlock Heading(string text)
    {
        var heading = Text(text, "SettingsHeading");
        heading.Margin = new Thickness(0, SettingsLayout.GroupGap, 0, SettingsLayout.HeadingGap);
        AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        return heading;
    }

    /// <summary>An error line under a control (collapsed when null); announced politely when shown.</summary>
    public static TextBlock Error(string? text, string? automationId = null)
    {
        var line = Text(text, "SettingsError", automationId);
        AutomationProperties.SetLiveSetting(line, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        return line;
    }

    /// <summary>An amber line under a control for a change that went through with a caution (collapsed when
    /// null); announced politely when shown, as an error is.</summary>
    public static TextBlock Warning(string? text, string? automationId = null)
    {
        var line = Text(text, "SettingsWarning", automationId);
        AutomationProperties.SetLiveSetting(line, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        return line;
    }

    /// <summary>The line under a shortcut recorder: red when the combo was refused, else amber when Windows
    /// also answers it, else nothing.</summary>
    public static TextBlock ShortcutLine(string? error, string? warning) =>
        error is not null ? Error(error, "flash.settings.shortcut-error") : Warning(warning, "flash.settings.shortcut-warning");

    /// <summary>A compiled document (a plugin page or its help) as settings text, one block per paragraph,
    /// added to <paramref name="into"/>.</summary>
    public static void Document(Panel into, IReadOnlyList<Flash.Core.DocRun> runs)
    {
        if (runs.Count == 0)
        {
            into.Children.Add(Note("No content"));
            return;
        }

        var currentBlock = uint.MaxValue;
        var currentKind = (ushort)0;
        var paragraph = new List<string>();

        void Flush()
        {
            if (paragraph.Count == 0)
            {
                return;
            }
            var joined = string.Concat(paragraph).TrimEnd();
            paragraph.Clear();
            if (joined.Length == 0)
            {
                return;
            }
            // DocRun.Block: 1 = heading, 3 = code block, 5 = metadata/key-value, others = body/list.
            var style = currentKind switch
            {
                1 => "SettingsHeading",
                5 => "SettingsNote",
                _ => "SettingsBody",
            };
            var text = Text(joined, style);
            text.TextWrapping = TextWrapping.Wrap;
            if (currentKind == 3)
            {
                into.Children.Add(Card(new Border
                {
                    Padding = new Thickness(SettingsLayout.FieldPadding),
                    Child = text,
                }));
            }
            else
            {
                into.Children.Add(text);
            }
        }

        foreach (var run in runs)
        {
            if (run.BlockNo != currentBlock)
            {
                Flush();
                currentBlock = run.BlockNo;
                currentKind = run.Block;
            }
            if (run.Text.Length > 0)
            {
                paragraph.Add(run.Text);
            }
        }
        Flush();
    }

    /// <summary>A note under a control or a group.</summary>
    public static TextBlock Note(string? text) => Text(text, "SettingsNote");

    /// <summary>A card of rows with hairline dividers between them, as Windows 11 Settings groups its rows: the
    /// stroke and the rows sit over a fill whose opacity is the window's card veil, so Mica breathes through.</summary>
    public static Border Card(params UIElement[] rows)
    {
        var stack = new StackPanel();
        for (var i = 0; i < rows.Length; i++)
        {
            if (i > 0)
            {
                stack.Children.Add(new Border { Style = StyleOf("SettingsDivider") });
            }
            stack.Children.Add(rows[i]);
        }
        var body = new Grid();
        body.Children.Add(CardFill());
        body.Children.Add(stack);
        return new Border { Style = StyleOf("SettingsCardFrame"), BorderThickness = new Thickness(SettingsLayout.Border), Child = body };
    }

    /// <summary>A card's fill: its opacity is the card veil of the window it lands in, read each time it is loaded,
    /// since pages rebuild their cards.</summary>
    public static Border CardFill()
    {
        var fill = new Border { Style = StyleOf("SettingsCardFill"), Tag = CardFillTag };
        fill.Loaded += (_, _) => fill.Opacity = CardVeilOf(fill.XamlRoot);
        return fill;
    }

    /// <summary>Sets the card veil of the window whose root is <paramref name="xamlRoot"/> and repaints the card
    /// fills already under <paramref name="tree"/>.</summary>
    public static void ApplyCardVeil(XamlRoot? xamlRoot, double veil, DependencyObject? tree)
    {
        if (xamlRoot is null)
        {
            return;
        }
        _cardVeils.AddOrUpdate(xamlRoot, new StrongBox<double>(veil));
        if (tree is not null)
        {
            Repaint(tree, veil);
        }
    }

    private static double CardVeilOf(XamlRoot? root) =>
        root is not null && _cardVeils.TryGetValue(root, out var veil) ? veil.Value : 1.0;

    private static void Repaint(DependencyObject node, double veil)
    {
        if (node is Border { Tag: CardFillTag } fill)
        {
            fill.Opacity = veil;
        }
        var count = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChildrenCount(node);
        for (var i = 0; i < count; i++)
        {
            Repaint(Microsoft.UI.Xaml.Media.VisualTreeHelper.GetChild(node, i), veil);
        }
    }

    /// <summary>One row as Windows 11 Settings lays it out: the title with its description under it at the left,
    /// the control at the right, centred on them. A text line under the row (a note, an error, a warning) becomes
    /// the description; any other element under it spans the row below both.</summary>
    public static Grid Row(string label, UIElement? control, UIElement? under = null)
    {
        var grid = new Grid
        {
            MinHeight = Flash.Design.FlashTokens.Settings.RowHeight,
            Padding = new Thickness(SettingsLayout.RowPadding, SettingsLayout.RowPaddingVertical, SettingsLayout.RowPadding, SettingsLayout.RowPaddingVertical),
            ColumnSpacing = SettingsLayout.ColumnGap,
        };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        text.Children.Add(Text(label));
        grid.Children.Add(text);
        if (control is FrameworkElement c)
        {
            c.HorizontalAlignment = HorizontalAlignment.Right;
            c.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(c, 1);
            grid.Children.Add(c);
            grid.SizeChanged += (_, _) => FitControl(grid, c);
        }
        if (under is TextBlock line)
        {
            text.Children.Add(line);
        }
        else if (under is FrameworkElement u)
        {
            u.Margin = new Thickness(0, SettingsLayout.ControlGap, 0, 0);
            Grid.SetRow(u, 2);
            Grid.SetColumnSpan(u, 2);
            grid.Children.Add(u);
        }
        return grid;
    }

    // A control too wide to leave the title its room moves under the title, left-aligned, as Windows 11 Settings
    // wraps a row in a narrow window; it moves back when the row widens.
    private static void FitControl(Grid row, FrameworkElement control)
    {
        control.Measure(new Windows.Foundation.Size(double.PositiveInfinity, double.PositiveInfinity));
        var room = row.ActualWidth - row.Padding.Left - row.Padding.Right - row.ColumnSpacing;
        var under = control.DesiredSize.Width + Flash.Design.FlashTokens.Settings.RowTextMinWidth > room;
        if (under == (Grid.GetRow(control) == 1))
        {
            return;
        }
        Grid.SetRow(control, under ? 1 : 0);
        Grid.SetColumn(control, under ? 0 : 1);
        Grid.SetColumnSpan(control, under ? 2 : 1);
        control.HorizontalAlignment = under ? HorizontalAlignment.Left : HorizontalAlignment.Right;
        control.Margin = under ? new Thickness(0, SettingsLayout.ControlGap, 0, 0) : new Thickness(0);
    }

    /// <summary>A card row whose full-width control bar sits below its title and optional description,
    /// matching <see cref="Row"/>'s exact left, right and vertical rails without wrapping awkwardly.</summary>
    public static StackPanel StackedRow(string label, UIElement? description, FrameworkElement body)
    {
        var stack = new StackPanel
        {
            MinHeight = Flash.Design.FlashTokens.Settings.RowHeight,
            Padding = new Thickness(SettingsLayout.RowPadding, SettingsLayout.RowPaddingVertical, SettingsLayout.RowPadding, SettingsLayout.RowPaddingVertical),
        };
        var header = new StackPanel();
        header.Children.Add(Text(label));
        if (description is not null)
        {
            header.Children.Add(description);
        }
        stack.Children.Add(header);
        body.HorizontalAlignment = HorizontalAlignment.Stretch;
        body.Margin = new Thickness(0, SettingsLayout.ControlGap, 0, 0);
        stack.Children.Add(body);
        return stack;
    }

    /// <summary>A full-width stretched input paired with right-aligned action controls on the right rail.</summary>
    public static Grid FieldWithActions(FrameworkElement field, params UIElement[] actions)
    {
        var grid = new Grid
        {
            ColumnSpacing = SettingsLayout.ControlGap,
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        field.HorizontalAlignment = HorizontalAlignment.Stretch;
        field.VerticalAlignment = VerticalAlignment.Center;
        field.MinWidth = 0;
        grid.Children.Add(field);
        if (actions.Length > 0)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var trailing = actions.Length == 1 && actions[0] is FrameworkElement single
                ? single
                : Buttons(actions);
            trailing.HorizontalAlignment = HorizontalAlignment.Right;
            trailing.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(trailing, 1);
            grid.Children.Add(trailing);
        }
        return grid;
    }

    /// <summary>Two full-width stretched inputs paired with right-aligned action controls on the right rail.</summary>
    public static Grid FieldsWithActions(
        FrameworkElement first,
        GridLength firstWidth,
        FrameworkElement second,
        GridLength secondWidth,
        params UIElement[] actions)
    {
        var grid = new Grid
        {
            ColumnSpacing = SettingsLayout.ControlGap,
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = firstWidth });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = secondWidth });
        first.HorizontalAlignment = HorizontalAlignment.Stretch;
        first.VerticalAlignment = VerticalAlignment.Center;
        first.MinWidth = 0;
        second.HorizontalAlignment = HorizontalAlignment.Stretch;
        second.VerticalAlignment = VerticalAlignment.Center;
        second.MinWidth = 0;
        grid.Children.Add(first);
        Grid.SetColumn(second, 1);
        grid.Children.Add(second);
        if (actions.Length > 0)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var trailing = actions.Length == 1 && actions[0] is FrameworkElement single
                ? single
                : Buttons(actions);
            trailing.HorizontalAlignment = HorizontalAlignment.Right;
            trailing.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(trailing, 2);
            grid.Children.Add(trailing);
        }
        return grid;
    }

    /// <summary>A full-width bar placing <paramref name="leading"/> on the left rail and <paramref name="actions"/> flush right.</summary>
    public static Grid ActionBar(FrameworkElement leading, params UIElement[] actions)
    {
        var grid = new Grid
        {
            ColumnSpacing = SettingsLayout.ControlGap,
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        leading.HorizontalAlignment = HorizontalAlignment.Left;
        leading.VerticalAlignment = VerticalAlignment.Center;
        grid.Children.Add(leading);
        if (actions.Length > 0)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            var trailing = actions.Length == 1 && actions[0] is FrameworkElement single
                ? single
                : Buttons(actions);
            trailing.HorizontalAlignment = HorizontalAlignment.Right;
            trailing.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(trailing, 1);
            grid.Children.Add(trailing);
        }
        return grid;
    }

    /// <summary>A row nested inside an already-padded card stack or sheet: keeps symmetric vertical padding
    /// without adding duplicate left/right insets.</summary>
    public static Grid InlineRow(string label, UIElement? control, UIElement? under = null)
    {
        var row = Row(label, control, under);
        row.Padding = new Thickness(0, SettingsLayout.KeycapGap, 0, SettingsLayout.KeycapGap);
        return row;
    }

    /// <summary>A row's title, for a page that greys a row out.</summary>
    public static TextBlock? RowTitle(Grid row) =>
        row.Children.Count > 0 && row.Children[0] is StackPanel { Children.Count: > 0 } text ? text.Children[0] as TextBlock : null;

    /// <summary>An on/off switch.</summary>
    public static ToggleButton Switch(bool on, string label, Action<bool> toggled, string? automationId = null)
    {
        var button = new ToggleButton
        {
            Style = StyleOf("SettingsSwitch"),
            IsChecked = on,
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Center,
            Padding = new Thickness(SettingsLayout.SwitchInset, 0, SettingsLayout.SwitchInset, 0),
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        AutomationProperties.SetName(button, label);
        if (automationId is not null)
        {
            AutomationProperties.SetAutomationId(button, automationId);
        }
        button.Click += (_, _) => toggled(button.IsChecked == true);
        return button;
    }

    /// <summary>A button; the primary one carries the accent fill.</summary>
    public static Button Button(string text, Action clicked, bool primary = false, string? automationId = null)
    {
        var button = new Button
        {
            Style = StyleOf(primary ? "SettingsPrimaryButton" : "SettingsSecondaryButton"),
            Content = text,
            Padding = new Thickness(SettingsLayout.ButtonPadding, 0, SettingsLayout.ButtonPadding, 0),
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        if (automationId is not null)
        {
            AutomationProperties.SetAutomationId(button, automationId);
        }
        button.Click += (_, _) => clicked();
        return button;
    }

    /// <summary>A text link.</summary>
    public static Button Link(string text, Action clicked)
    {
        var link = new Button { Style = StyleOf("SettingsLink"), Content = text };
        link.Click += (_, _) => clicked();
        return link;
    }

    /// <summary>A row of buttons with the control gap between them.</summary>
    public static StackPanel Buttons(params UIElement[] buttons)
    {
        var stack = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = SettingsLayout.ControlGap,
            VerticalAlignment = VerticalAlignment.Center,
        };
        foreach (var b in buttons)
        {
            if (b is FrameworkElement fe && fe.VerticalAlignment == VerticalAlignment.Stretch)
            {
                fe.VerticalAlignment = VerticalAlignment.Center;
            }
            stack.Children.Add(b);
        }
        return stack;
    }

    /// <summary>One choice of a few; <paramref name="picked"/> runs when the user picks another.</summary>
    public static StackPanel Choices(string group, IReadOnlyList<(string Value, string Label)> options, string selected, Action<string> picked, string? automationId = null)
    {
        if (options.Count > SegmentLimit)
        {
            return ChoiceList(options, selected, picked, automationId);
        }
        var stack = Segmented();
        if (automationId is not null)
        {
            AutomationProperties.SetAutomationId(stack, automationId);
        }
        foreach (var (value, label) in options)
        {
            var choice = new RadioButton
            {
                Style = StyleOf("SettingsChoice"),
                GroupName = group,
                Content = label,
                IsChecked = value == selected,
                Padding = new Thickness(SettingsLayout.ButtonPadding, 0, SettingsLayout.ButtonPadding, 0),
                BorderThickness = new Thickness(SettingsLayout.Border),
            };
            choice.Click += (_, _) =>
            {
                if (value != selected)
                {
                    picked(value);
                }
            };
            stack.Children.Add(choice);
        }
        return stack;
    }

    // A long list of choices as a drop-down, in a panel so callers keep one return type.
    private static StackPanel ChoiceList(IReadOnlyList<(string Value, string Label)> options, string selected, Action<string> picked, string? automationId)
    {
        var box = Combo();
        foreach (var (_, label) in options)
        {
            box.Items.Add(label);
        }
        var index = options.ToList().FindIndex(o => o.Value == selected);
        box.SelectedIndex = index;
        box.SelectionChanged += (_, _) =>
        {
            if (box.SelectedIndex >= 0 && box.SelectedIndex < options.Count && options[box.SelectedIndex].Value != selected)
            {
                picked(options[box.SelectedIndex].Value);
            }
        };
        var stack = new StackPanel();
        stack.Children.Add(box);
        if (automationId is not null)
        {
            AutomationProperties.SetAutomationId(stack, automationId);
            AutomationProperties.SetAutomationId(box, automationId + ".list");
        }
        return stack;
    }

    /// <summary>The frame of a segmented control: its choices sit inside it as segments.</summary>
    public static StackPanel Segmented() => new()
    {
        Style = StyleOf("SettingsSegmented"),
        Spacing = SettingsLayout.SegmentInset,
        Padding = new Thickness(SettingsLayout.SegmentInset - SettingsLayout.Border),
        BorderThickness = new Thickness(SettingsLayout.Border),
        HorizontalAlignment = HorizontalAlignment.Left,
    };

    /// <summary>The value of the radio checked now in a <see cref="Choices"/> group, or <paramref name="fallback"/>: read at
    /// save time, since a pick back to the first value does not call the group's callback.</summary>
    public static string CheckedValue(StackPanel choices, IReadOnlyList<(string Value, string Label)> options, string fallback)
    {
        var radios = choices.Children.OfType<RadioButton>().ToList();
        var index = choices.Children.Count > 0 && choices.Children[0] is ComboBox box ? box.SelectedIndex : radios.FindIndex(r => r.IsChecked == true);
        return index >= 0 && index < options.Count ? options[index].Value : fallback;
    }

    /// <summary>A drop-down in the settings look: the control fill and border, the Flash list and selection.</summary>
    public static ComboBox Combo() => new()
    {
        Style = StyleOf("SettingsComboBox"),
        BorderThickness = new Thickness(SettingsLayout.Border),
    };

    /// <summary>A text field.</summary>
    public static TextBox Field(string text, string placeholder, string? automationId = null)
    {
        var field = new TextBox
        {
            Style = StyleOf("SettingsTextBox"),
            Text = text,
            PlaceholderText = placeholder,
            Padding = new Thickness(SettingsLayout.FieldPadding, SettingsLayout.KeycapPadding, SettingsLayout.FieldPadding, SettingsLayout.KeycapPadding),
            BorderThickness = new Thickness(SettingsLayout.Border),
            MinWidth = Flash.Design.FlashTokens.Settings.ControlMinWidth,
        };
        AutomationProperties.SetName(field, placeholder);
        if (automationId is not null)
        {
            AutomationProperties.SetAutomationId(field, automationId);
        }
        return field;
    }

    /// <summary>Keycaps for a combo's parts.</summary>
    public static StackPanel Keycaps(IEnumerable<string> caps)
    {
        var stack = new StackPanel { Orientation = Orientation.Horizontal, Spacing = SettingsLayout.KeycapGap };
        foreach (var cap in caps)
        {
            stack.Children.Add(new Border
            {
                Style = StyleOf("SettingsKeycap"),
                BorderThickness = new Thickness(SettingsLayout.Border),
                Padding = new Thickness(SettingsLayout.KeycapPadding, 0, SettingsLayout.KeycapPadding, 0),
                Child = new TextBlock { Style = StyleOf("SettingsKeycapText"), Text = cap },
            });
        }
        return stack;
    }

    /// <summary>A list of rows filled on demand, so a long list (thousands of snippets) builds only what
    /// is on screen. <paramref name="row"/> gives one row's title, caption and whether it is greyed.</summary>
    public static ListView List(int count, Func<int, (string Title, string? Caption, bool Greyed)> row, string automationId)
    {
        var items = new System.Collections.ObjectModel.ObservableCollection<object>();
        for (var i = 0; i < count; i++)
        {
            items.Add(i);
        }
        var list = new ListView
        {
            ItemsSource = items,
            ItemTemplate = TemplateOf("SettingsListRowTemplate"),
            ItemContainerStyle = StyleOf("SettingsListItem"),
            SelectionMode = ListViewSelectionMode.Single,
            MinHeight = count == 0 ? 0 : Flash.Design.FlashTokens.Settings.ListMinHeight,
            MaxHeight = Flash.Design.FlashTokens.Settings.ListMinHeight,
        };
        AutomationProperties.SetAutomationId(list, automationId);
        list.ContainerContentChanging += (_, args) =>
        {
            if (args.InRecycleQueue || args.Item is not int index || args.ItemContainer is not { } container
                || container.ContentTemplateRoot is not Grid grid || grid.Children.Count != 2)
            {
                return;
            }
            var (title, caption, greyed) = row(index);
            // The row container's presenter takes no padding (the launcher rows share its style), so the
            // row's own grid carries it.
            grid.Margin = new Thickness(SettingsLayout.RowPadding, 0, SettingsLayout.RowPadding, 0);
            if (grid.Children[0] is TextBlock t)
            {
                t.Text = title;
                if (greyed)
                {
                    t.Style = StyleOf("SettingsGreyed");
                }
                else
                {
                    // A reused container must not keep another row's greyed text.
                    t.ClearValue(FrameworkElement.StyleProperty);
                }
            }
            if (grid.Children[1] is TextBlock c)
            {
                c.Text = caption ?? "";
            }
            AutomationProperties.SetName(container, caption is null ? title : $"{title}, {caption}");
            args.Handled = true;
        };
        return list;
    }
}

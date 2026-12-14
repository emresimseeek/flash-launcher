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

    /// <summary>A card of rows with dividers between them.</summary>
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
        return new Border { Style = StyleOf("SettingsCard"), BorderThickness = new Thickness(SettingsLayout.Border), Child = stack };
    }

    /// <summary>One row: a label at the left, a control at the right, an optional line under both.</summary>
    public static Grid Row(string label, UIElement? control, UIElement? under = null)
    {
        var grid = new Grid { MinHeight = Flash.Design.FlashTokens.Settings.RowHeight, Padding = new Thickness(SettingsLayout.RowPadding, 0, SettingsLayout.RowPadding, 0) };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(Flash.Design.FlashTokens.Settings.RowHeight) });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var text = Text(label);
        text.VerticalAlignment = VerticalAlignment.Center;
        grid.Children.Add(text);
        if (control is FrameworkElement c)
        {
            c.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(c, 1);
            grid.Children.Add(c);
        }
        if (under is FrameworkElement u)
        {
            u.Margin = new Thickness(0, 0, 0, SettingsLayout.ControlGap);
            Grid.SetRow(u, 1);
            Grid.SetColumnSpan(u, 2);
            grid.Children.Add(u);
        }
        return grid;
    }

    /// <summary>An on/off switch.</summary>
    public static ToggleButton Switch(bool on, string label, Action<bool> toggled, string? automationId = null)
    {
        var button = new ToggleButton
        {
            Style = StyleOf("SettingsSwitch"),
            IsChecked = on,
            Padding = new Thickness(SettingsLayout.SwitchInset),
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
        var stack = new StackPanel { Orientation = Orientation.Horizontal, Spacing = SettingsLayout.ControlGap };
        foreach (var b in buttons)
        {
            stack.Children.Add(b);
        }
        return stack;
    }

    /// <summary>One choice of a few; <paramref name="picked"/> runs when the user picks another.</summary>
    public static StackPanel Choices(string group, IReadOnlyList<(string Value, string Label)> options, string selected, Action<string> picked, string? automationId = null)
    {
        var stack = new StackPanel { Orientation = Orientation.Horizontal, Spacing = SettingsLayout.ControlGap };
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

    /// <summary>The value of the radio checked now in a <see cref="Choices"/> group, or <paramref name="fallback"/>: read at
    /// save time, since a pick back to the first value does not call the group's callback.</summary>
    public static string CheckedValue(StackPanel choices, IReadOnlyList<(string Value, string Label)> options, string fallback)
    {
        var radios = choices.Children.OfType<RadioButton>().ToList();
        var index = radios.FindIndex(r => r.IsChecked == true);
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
            Padding = new Thickness(SettingsLayout.FieldPadding),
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

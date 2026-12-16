using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Shapes;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Settings › AI in four tabs under one segmented bar, as on the Mac: Providers &amp; Models, Presets &amp; Commands,
/// Shortcuts &amp; Behavior, and Personalization. Each tab is built once; a model change updates its controls in
/// place (texts, switches, status dots, lists whose items changed), so typing a key or a prompt never loses the
/// focus or the scroll. Every look comes from the settings styles and tokens.
/// </summary>
internal sealed partial class AiPage : UserControl
{
    private static readonly (string Value, string Label)[] _tabs =
    [
        ("providers", "Providers & Models"),
        ("presets", "Presets & Commands"),
        ("behavior", "Shortcuts & Behavior"),
        ("personal", "Personalization"),
    ];

    // A field for an address or a key: two control widths, so it reads whole.
    private const double WideField = FlashTokens.Settings.ControlMinWidth + FlashTokens.Settings.ControlMinWidth;

    private readonly SettingsPageHost _host;
    private readonly AiPageModel _model;
    private readonly ShortcutRecorder _recorder;
    private readonly Action? _openMcpHub;
    private readonly StackPanel _body = new() { Spacing = SettingsLayout.HeadingGap };
    private readonly Dictionary<string, StackPanel> _panels = new(StringComparer.Ordinal);
    private readonly Border _tabBar;
    private readonly ToggleButton _enabled;
    private string _tab = "providers";

    public AiPage(SettingsPageHost host, AiPageModel model, ShortcutRecorder recorder, Action? openMcpHub)
    {
        _host = host;
        _model = model;
        _recorder = recorder;
        _openMcpHub = openMcpHub;
        _tabBar = EqualSegments("aiTabs", _tabs, _tab, ShowTab, "flash.settings.ai.tabs");
        _enabled = Switch(model.State.Enabled, "Flash AI", model.SetEnabled, "flash.settings.ai.enabled");
        _body.Children.Add(Card(Row("Flash AI", _enabled,
            Note("Free and private: local models and CLI agents on this PC, or your own key. Prompts and answers are never logged."))));
        _body.Children.Add(_tabBar);
        foreach (var (value, _) in _tabs)
        {
            var panel = new StackPanel { Spacing = SettingsLayout.HeadingGap, Visibility = value == _tab ? Visibility.Visible : Visibility.Collapsed };
            AutomationProperties.SetAutomationId(panel, $"flash.settings.ai.tab.{value}");
            _panels[value] = panel;
            _body.Children.Add(panel);
        }
        Content = _body;
        BuildProviders(_panels["providers"]);
        model.Changed += () => DispatcherQueue.TryEnqueue(Refresh);
        Loaded += (_, _) => _ = ProbeAsync();
        Unloaded += (_, _) => _model.FlushDrafts();
        Refresh();
    }

    private void ShowTab(string tab)
    {
        _tab = tab;
        if (_panels[tab].Children.Count == 0)
        {
            switch (tab)
            {
                case "presets":
                    BuildPresets(_panels[tab]);
                    break;
                case "behavior":
                    BuildBehavior(_panels[tab]);
                    break;
                case "personal":
                    BuildPersonalization(_panels[tab]);
                    break;
            }
        }
        foreach (var (value, panel) in _panels)
        {
            panel.Visibility = value == tab ? Visibility.Visible : Visibility.Collapsed;
        }
        Refresh();
    }

    // Local servers and CLI agents answer from this PC, so their dots go live as the page opens.
    private async Task ProbeAsync()
    {
        try
        {
            await _model.ProbeOnOpenAsync().ConfigureAwait(true);
        }
        catch (InvalidOperationException e)
        {
            AppLog.Warn($"ai probe failed type={e.GetType().Name}");
        }
    }

    private void Refresh()
    {
        if (_model.Disposed)
        {
            return;
        }
        SetSwitch(_enabled, _model.State.Enabled);
        RefreshProviders();
        RefreshPresets();
        RefreshBehavior();
        RefreshPersonalization();
    }

    // In-place updates: a control the user is in is never written over.

    private static void SetSwitch(ToggleButton toggle, bool on)
    {
        if (toggle.IsChecked != on)
        {
            toggle.IsChecked = on;
        }
    }

    private static void SetField(TextBox box, string text)
    {
        if (box.FocusState == FocusState.Unfocused && box.Text != text)
        {
            box.Text = text;
        }
    }

    private static void SetLine(TextBlock line, string? text, string brush = "FlashTextSecondaryBrush")
    {
        line.Text = text ?? "";
        line.Visibility = string.IsNullOrEmpty(text) ? Visibility.Collapsed : Visibility.Visible;
        line.Foreground = NotesLook.Brush(brush);
    }

    private static void SetChoice(StackPanel choices, IReadOnlyList<(string Value, string Label)> options, string value)
    {
        var index = options.ToList().FindIndex(o => o.Value == value);
        if (choices.Children.Count > 0 && choices.Children[0] is ComboBox box)
        {
            if (box.SelectedIndex != index)
            {
                box.SelectedIndex = index;
            }
            return;
        }
        var radios = choices.Children.OfType<RadioButton>().ToList();
        for (var i = 0; i < radios.Count; i++)
        {
            if (radios[i].IsChecked != (i == index))
            {
                radios[i].IsChecked = i == index;
            }
        }
    }

    // Equal-width segmented tab bar: each tab gets a 1* column inside a single segmented frame so tabs fill
    // the card width symmetrically with centered labels and no trailing gap.
    private static Border EqualSegments(string group, IReadOnlyList<(string Value, string Label)> options, string selected, Action<string> picked, string automationId)
    {
        var grid = new Grid { ColumnSpacing = SettingsLayout.SegmentInset };
        for (var i = 0; i < options.Count; i++)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            var (value, label) = options[i];
            var choice = new RadioButton
            {
                Style = StyleOf("SettingsChoice"),
                GroupName = group,
                Content = label,
                IsChecked = value == selected,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Center,
                Padding = new Thickness(SettingsLayout.ButtonPadding, 0, SettingsLayout.ButtonPadding, 0),
                BorderThickness = new Thickness(SettingsLayout.Border),
            };
            AutomationProperties.SetAutomationId(choice, $"{automationId}.{value}");
            choice.Click += (_, _) => picked(value);
            Grid.SetColumn(choice, i);
            grid.Children.Add(choice);
        }
        var frame = new Border
        {
            Style = StyleOf("SettingsSegmentedFrame"),
            Padding = new Thickness(SettingsLayout.SegmentInset - SettingsLayout.Border),
            BorderThickness = new Thickness(SettingsLayout.Border),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            Child = grid,
        };
        AutomationProperties.SetAutomationId(frame, automationId);
        return frame;
    }

    // A segmented choice built once and kept: every click reports its value, since the page outlives the value it
    // was built with (SettingsUi.Choices compares against that first value and would miss a click back to it).
    private static StackPanel Segments(string group, IReadOnlyList<(string Value, string Label)> options, string selected, Action<string> picked, string automationId)
    {
        var stack = Segmented();
        AutomationProperties.SetAutomationId(stack, automationId);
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
            AutomationProperties.SetAutomationId(choice, $"{automationId}.{value}");
            choice.Click += (_, _) => picked(value);
            stack.Children.Add(choice);
        }
        return stack;
    }

    // A status line under a row whose colour says ok, problem or neutral.
    private static TextBlock StatusLine() => new()
    {
        Style = StyleOf("SettingsNote"),
        TextWrapping = TextWrapping.Wrap,
        Visibility = Visibility.Collapsed,
    };

    // A status dot: green when ready, red after a failed probe, grey before one.
    private static Ellipse Dot() => new()
    {
        Width = NotesLook.DotSize,
        Height = NotesLook.DotSize,
        VerticalAlignment = VerticalAlignment.Center,
    };

    private static void PaintDot(Ellipse dot, AiProvider provider, ProviderTestResult? test)
    {
        var failed = test is { Ok: false } || (test is null && provider.LastErrorKind is { } kind && kind != "ok");
        var key = failed ? "FlashAccentPaletteRedFillBrush" : provider.IsReady || test is { Ok: true } ? "FlashAccentPaletteGreenFillBrush" : "FlashTextTertiaryBrush";
        dot.Fill = NotesLook.Brush(key);
    }

    private static TextBox Multiline(string text, string placeholder, string automationId)
    {
        var box = Field(text, placeholder, automationId);
        box.AcceptsReturn = true;
        box.TextWrapping = TextWrapping.Wrap;
        box.MinHeight = FlashTokens.Settings.EditorMinHeight;
        box.MaxHeight = FlashTokens.Settings.EditorMaxHeight;
        ScrollViewer.SetVerticalScrollBarVisibility(box, ScrollBarVisibility.Auto);
        return box;
    }

    // A note line that sits under a full-width editor, inside the card's padding.
    private static StackPanel Padded(params UIElement[] children)
    {
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding, SettingsLayout.RowPaddingVertical, SettingsLayout.RowPadding, SettingsLayout.RowPaddingVertical) };
        foreach (var child in children)
        {
            stack.Children.Add(child);
        }
        return stack;
    }
}

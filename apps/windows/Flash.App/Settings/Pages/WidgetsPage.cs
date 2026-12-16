using Flash.App.Launcher;
using Flash.Design;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Settings → Widgets: a live launcher canvas (a faux search field over the real Bento surface), the layout
/// and keycap pickers, the active board (order, S/M/W size, configure, remove) and a two-column gallery of
/// the built-in widgets and installed plugins. The canvas is one persistent control re-rendered in place,
/// and while a Configure flyout is open the board is not rebuilt, so edits never close it or steal focus.
/// </summary>
internal sealed partial class WidgetsPage : UserControl
{
    private readonly WidgetsPageModel _model;
    private readonly StackPanel _body = new();
    private readonly WidgetStripControl _preview = new(interactive: false, inset: 0);
    private readonly List<Flash.App.Launcher.Widgets.WidgetCardView> _galleryViews = [];
    private readonly Border _canvas;
    private Border _field = null!;
    private readonly Border _disabledPill;
    private readonly StackPanel _sections = new();
    private string _fingerprint = "";
    private bool _flyoutOpen;
    private bool _rebuildPending;
    private bool _liveSubscribed;

    public WidgetsPage(SettingsPageHost host, WidgetsPageModel model)
    {
        _ = host;
        _model = model;
        _preview.Context.Live = model.WidgetLive;
        _galleryContext.Live = model.WidgetLive;
        _disabledPill = EnablePill();
        _canvas = Canvas();
        PaintCanvas();
        _body.Children.Add(_canvas);
        _body.Children.Add(_sections);
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Refresh);
        Loaded += OnLoaded;
        Unloaded += OnUnloaded;
        // The canvas, board and gallery paint brushes in code; a theme switch builds them again.
        ActualThemeChanged += (_, _) =>
        {
            PaintCanvas();
            _fingerprint = "";
            Refresh();
        };
        Refresh();
    }

    private void OnLoaded(object sender, RoutedEventArgs e)
    {
        if (!_liveSubscribed && _model.WidgetLive is { } live)
        {
            live.Changed += OnLiveChanged;
            _liveSubscribed = true;
        }
        _model.SetPreviewLive(true);
        TickLiveViews();
    }

    private void OnUnloaded(object sender, RoutedEventArgs e)
    {
        if (_liveSubscribed && _model.WidgetLive is { } live)
        {
            live.Changed -= OnLiveChanged;
            _liveSubscribed = false;
        }
        _model.SetPreviewLive(false);
    }

    private void OnLiveChanged() => DispatcherQueue.TryEnqueue(TickLiveViews);

    private void TickLiveViews()
    {
        _preview.Tick();
        foreach (var view in _galleryViews)
        {
            view.Tick();
        }
    }

    private void Refresh()
    {
        var w = _model.Widgets;
        RenderCanvas(w);
        var fingerprint = $"{WidgetValues.Fingerprint(w)}\u001d{string.Join(',', _model.InstalledPlugins.Select(p => p.Value))}\u001d{_model.ErrorOf("widgets")}";
        if (fingerprint == _fingerprint)
        {
            return;
        }
        if (_flyoutOpen)
        {
            _rebuildPending = true;
            return;
        }
        _fingerprint = fingerprint;
        Build(w);
    }

    private void Build(WidgetsSnapshot w)
    {
        _galleryViews.Clear();
        _sections.Children.Clear();
        var displayHeading = Heading("Display");
        if (!w.Enabled)
        {
            displayHeading.Margin = new Thickness(0, 0, 0, SettingsLayout.HeadingGap);
        }
        _sections.Children.Add(displayHeading);
        _sections.Children.Add(DisplayCard(w));
        _sections.Children.Add(Heading("Active Widgets"));
        _sections.Children.Add(BoardCard(w));
        _sections.Children.Add(Heading("Widget Gallery"));
        _sections.Children.Add(Gallery(w, WidgetValues.Builtins.Select(b => (b.Id, b.Label, b.Description)).ToList(), "flash.settings.widgets.gallery"));
        _sections.Children.Add(Heading("Installed Plugins"));
        var plugins = _model.InstalledPlugins
            .Select(p => (WidgetValues.PluginPrefix + p.Value, p.Label, "Pin this plugin's live summary as a widget"))
            .ToList();
        _sections.Children.Add(plugins.Count == 0
            ? Card(Row("No plugins installed", null, Note("Install a plugin from the Store to pin it here as a widget.")))
            : Gallery(w, plugins, "flash.settings.widgets.plugins"));
    }

    // The launcher as it will look: a faux search field over the live widgets, or the opt-in pill when off.
    private Border Canvas()
    {
        _field = new Border
        {
            Height = FlashTokens.Settings.ControlHeight,
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            BorderThickness = new Thickness(SettingsLayout.Border),
            Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, 0),
            Child = Flash.App.Launcher.Widgets.WidgetLook.Line("Search Flash", FlashTokens.Font.Size.Body, "FlashTextTertiaryBrush"),
        };
        var field = _field;
        var stack = new StackPanel { Spacing = FlashTokens.Space.S };
        stack.Children.Add(field);
        stack.Children.Add(_preview.Root);
        stack.Children.Add(_disabledPill);
        var frame = new Border
        {
            Padding = new Thickness(FlashTokens.Space.L),
            Margin = new Thickness(0, 0, 0, FlashTokens.Space.L),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Window),
            BorderThickness = new Thickness(SettingsLayout.Border),
            Child = stack,
        };
        AutomationProperties.SetAutomationId(frame, "flash.settings.widgets.canvas");
        AutomationProperties.SetName(frame, "Live launcher preview");
        return frame;
    }

    private void PaintCanvas()
    {
        _canvas.Background = Flash.App.Launcher.Widgets.WidgetLook.BrushOf("FlashBgWindowBrush");
        _canvas.BorderBrush = Flash.App.Launcher.Widgets.WidgetLook.BrushOf("FlashStrokeControlBrush");
        _field.Background = Flash.App.Launcher.Widgets.WidgetLook.BrushOf("FlashFillFieldBrush");
        _field.BorderBrush = Flash.App.Launcher.Widgets.WidgetLook.BrushOf("FlashStrokeControlBrush");
        if (_field.Child is TextBlock hint)
        {
            hint.Foreground = Flash.App.Launcher.Widgets.WidgetLook.BrushOf("FlashTextTertiaryBrush");
        }
    }

    private void RenderCanvas(WidgetsSnapshot w)
    {
        if (!w.Enabled)
        {
            _canvas.Visibility = Visibility.Collapsed;
            return;
        }
        _canvas.Visibility = Visibility.Visible;
        var shown = _preview.Render(w, showOnEmptyRoot: true);
        _disabledPill.Visibility = shown ? Visibility.Collapsed : Visibility.Visible;
        if (_disabledPill.Child is Button { Content: TextBlock text })
        {
            text.Text = "Add a widget from the gallery below";
        }
    }

    private Border EnablePill()
    {
        var label = Flash.App.Launcher.Widgets.WidgetLook.Line("", FlashTokens.Font.Size.Body, "FlashAccentOnFillBrush", strong: true);
        var button = new Button
        {
            Style = StyleOf("SettingsPrimaryButton"),
            Content = label,
            CornerRadius = new CornerRadius(FlashTokens.Radius.Capsule),
            Padding = new Thickness(FlashTokens.Space.L, 0, FlashTokens.Space.L, 0),
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(button, "flash.settings.widgets.enable-pill");
        button.Click += (_, _) =>
        {
            if (!_model.Widgets.Enabled)
            {
                _ = _model.SetWidgetsEnabled(true);
            }
        };
        return new Border { Padding = new Thickness(0, FlashTokens.Space.L, 0, FlashTokens.Space.L), Child = button };
    }

    private UIElement DisplayCard(WidgetsSnapshot w) => Card(
        Row("Show Root Search Widgets",
            Switch(w.Enabled, "Show Root Search Widgets", on => _ = _model.SetWidgetsEnabled(on), "flash.settings.widgets.enabled"),
            _model.ErrorOf("widgets") is { } err
                ? Error(err)
                : Note("Off by default for a calm launcher. When on, live cards sit above the empty search.")),
        Row("Layout style",
            Ided(Choices("widgetsLayout", Options(WidgetValues.Layouts), w.Layout, v => _ = _model.SetLayout(v), "flash.settings.widgets.layout"), "flash.settings.widgets.layout", WidgetValues.Layouts),
            Note("Compact Strip keeps one row; Bento Grid stacks two rows of mixed sizes.")),
        Row("Shortcut keycaps",
            Ided(Choices("widgetsKeycaps", Options(WidgetValues.ShortcutModes), w.ShortcutDisplay, v => _ = _model.SetShortcutDisplay(v), "flash.settings.widgets.shortcuts"), "flash.settings.widgets.shortcuts", WidgetValues.ShortcutModes),
            Note("Alt+1 to Alt+9 open a widget. Hold Alt shows the keycaps only while Alt is down.")));

    // A choice group's frame is not in the automation tree, so each choice carries its own id.
    private static StackPanel Ided(StackPanel choices, string automationId, IReadOnlyList<WidgetChoice> options)
    {
        var radios = choices.Children.OfType<RadioButton>().ToList();
        for (var i = 0; i < radios.Count && i < options.Count; i++)
        {
            AutomationProperties.SetAutomationId(radios[i], $"{automationId}.{options[i].Value}");
        }
        return choices;
    }

    private static IReadOnlyList<(string Value, string Label)> Options(IReadOnlyList<WidgetChoice> choices) =>
        choices.Select(c => (c.Value, c.Label)).ToArray();

    private void FlyoutOpened() => _flyoutOpen = true;

    private void FlyoutClosed()
    {
        _flyoutOpen = false;
        if (_rebuildPending)
        {
            _rebuildPending = false;
            _fingerprint = "";
            Refresh();
        }
    }
}

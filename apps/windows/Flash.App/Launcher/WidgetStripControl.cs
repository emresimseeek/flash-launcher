using Flash.App.Launcher.Widgets;
using Flash.Design;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Launcher;

/// <summary>
/// The Root Search widgets above the empty search: a 12-column Bento surface of one row per page (strip)
/// or two (grid), each row's cards stretched by their spans so the row ends flush at the right edge.
/// Cards keep their views across snapshots; rows are rebuilt only when the page's ids or spans change, so
/// a live update or a re-sent snapshot never flickers. Collapsed (0 px) when off, empty or hidden.
/// </summary>
internal sealed class WidgetStripControl
{
    private readonly Border _root;
    private readonly StackPanel _rows;
    private readonly StackPanel _pager;
    private readonly StackPanel _dots;
    private readonly Button _prev;
    private readonly Button _next;
    private readonly Dictionary<string, WidgetCardView> _views = new(StringComparer.Ordinal);
    private WidgetsSnapshot? _snapshot;
    private string _structure = "";
    private int _page;
    private bool _altHeld;

    /// <summary>Creates the collapsed surface.</summary>
    /// <param name="interactive">False for the Settings preview: cards draw the same and ignore clicks.</param>
    /// <param name="inset">Horizontal inset: the launcher's content inset, or none inside a settings card.</param>
    public WidgetStripControl(bool interactive = true, double? inset = null)
    {
        Context = new WidgetRenderContext { Interactive = interactive };
        _rows = new StackPanel { Spacing = FlashTokens.Widgets.CardGap };
        _dots = WidgetLook.Row();
        _prev = PagerButton(Symbol.Back, "Previous widget page", "flash.widgets.pager.prev", -1);
        _next = PagerButton(Symbol.Forward, "Next widget page", "flash.widgets.pager.next", 1);
        _pager = WidgetLook.Row(_prev, _dots, _next);
        _pager.HorizontalAlignment = HorizontalAlignment.Center;
        _pager.Visibility = Visibility.Collapsed;
        AutomationProperties.SetAutomationId(_pager, "flash.widgets.pager");
        var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };
        stack.Children.Add(_rows);
        stack.Children.Add(_pager);
        var side = inset ?? FlashTokens.Launcher.ContentInset;
        _root = new Border
        {
            Padding = new Thickness(side, FlashTokens.Widgets.StripPadTop, side, FlashTokens.Widgets.StripPadBottom),
            Visibility = Visibility.Collapsed,
            Child = stack,
        };
        // Cards paint their brushes in code, so a theme switch draws them again from the new theme's tokens.
        _root.ActualThemeChanged += (_, _) => Repaint();
        AutomationProperties.SetAutomationId(_root, "flash.widgets.strip");
        AutomationProperties.SetName(_root, "Root Search Widgets");
    }

    /// <summary>Raised when a card itself is clicked.</summary>
    public event Action<WidgetCard>? CardActivated;

    /// <summary>Live data, artwork and inline-control routing shared by every card.</summary>
    public WidgetRenderContext Context { get; }

    /// <summary>The visual root.</summary>
    public UIElement Root => _root;

    /// <summary>True while the surface is visible.</summary>
    public bool IsShown => _root.Visibility == Visibility.Visible;

    /// <summary>Shows <paramref name="snapshot"/>; collapses when it is off, empty, or <paramref name="showOnEmptyRoot"/> is false.</summary>
    public bool Render(WidgetsSnapshot? snapshot, bool showOnEmptyRoot)
    {
        if (!showOnEmptyRoot || snapshot is not { Enabled: true, Cards.Count: > 0 })
        {
            _root.Visibility = Visibility.Collapsed;
            return false;
        }
        if (_snapshot is { } previous && previous.Layout != snapshot.Layout)
        {
            _page = 0;
        }
        _snapshot = snapshot;
        foreach (var gone in _views.Keys.Where(id => !snapshot.Cards.Any(c => c.Id == id)).ToList())
        {
            Detach(_views[gone].Root);
            _views.Remove(gone);
        }
        foreach (var card in snapshot.Cards)
        {
            if (!_views.TryGetValue(card.Id, out var view))
            {
                view = new WidgetCardView(Context);
                view.Activated += c => CardActivated?.Invoke(c);
                _views[card.Id] = view;
            }
            view.Update(card, snapshot.ShortcutDisplay, _altHeld);
        }
        Layout();
        _root.Visibility = Visibility.Visible;
        return true;
    }

    /// <summary>Shows the <c>Alt+N</c> keycaps while Alt is held (hold mode only).</summary>
    public void SetAltHeld(bool held)
    {
        if (held == _altHeld)
        {
            return;
        }
        _altHeld = held;
        var mode = _snapshot?.ShortcutDisplay ?? WidgetValues.ShortcutsOnModifier;
        foreach (var view in _views.Values)
        {
            view.UpdateKeycaps(mode, held);
        }
    }

    /// <summary>Refreshes the live parts of every card in place.</summary>
    public void Tick()
    {
        if (!IsShown)
        {
            return;
        }
        foreach (var view in _views.Values)
        {
            view.Tick();
        }
    }

    private void Repaint()
    {
        foreach (var view in _views.Values)
        {
            Detach(view.Root);
        }
        _views.Clear();
        _rows.Children.Clear();
        _structure = "";
        RenderPager(0);
        if (_snapshot is { } snapshot && IsShown)
        {
            _ = Render(snapshot, showOnEmptyRoot: true);
        }
    }

    private void Layout()
    {
        if (_snapshot is not { } snapshot)
        {
            return;
        }
        var pages = WidgetLayout.Partition(snapshot.Cards, snapshot.Layout);
        _page = Math.Clamp(_page, 0, Math.Max(pages.Count - 1, 0));
        var rows = pages.Count == 0 ? [] : pages[_page];
        var structure = string.Join('/', rows.Select(r => string.Join(',', r.Select(c => $"{c.Id}:{WidgetLayout.SpanOf(c)}"))))
            + $"#{_page}/{pages.Count}";
        if (structure == _structure)
        {
            return;
        }
        _structure = structure;
        foreach (var view in _views.Values)
        {
            Detach(view.Root);
        }
        _rows.Children.Clear();
        foreach (var row in rows)
        {
            var grid = new Grid { ColumnSpacing = FlashTokens.Widgets.CardGap };
            var column = 0;
            foreach (var card in row)
            {
                // Star columns weighted by span fill the row exactly, at any width, with no right-edge void.
                grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(WidgetLayout.SpanOf(card), GridUnitType.Star) });
                var root = _views[card.Id].Root;
                Grid.SetColumn(root, column++);
                grid.Children.Add(root);
            }
            _rows.Children.Add(grid);
        }
        RenderPager(pages.Count);
    }

    private void RenderPager(int pageCount)
    {
        _pager.Visibility = pageCount > 1 ? Visibility.Visible : Visibility.Collapsed;
        _dots.Children.Clear();
        for (var i = 0; i < pageCount; i++)
        {
            _dots.Children.Add(WidgetLook.Line("●", FlashTokens.Widgets.MicroFontSize, i == _page ? "FlashTextPrimaryBrush" : "FlashTextTertiaryBrush"));
        }
        _prev.IsEnabled = _page > 0;
        _next.IsEnabled = _page < pageCount - 1;
    }

    private Button PagerButton(Symbol symbol, string name, string automationId, int delta)
    {
        var button = new Button
        {
            Style = Flash.App.Settings.SettingsUi.StyleOf("FooterButtonStyle"),
            Content = WidgetLook.GlyphBox(symbol, FlashTokens.Widgets.IconGlyphSize, "FlashTextSecondaryBrush"),
            Width = FlashTokens.Widgets.SecondaryButtonSize,
            Height = FlashTokens.Widgets.SecondaryButtonSize,
            Padding = new Thickness(0),
        };
        AutomationProperties.SetAutomationId(button, automationId);
        AutomationProperties.SetName(button, name);
        button.Click += (_, _) =>
        {
            _page += delta;
            Layout();
        };
        return button;
    }

    private static void Detach(FrameworkElement element)
    {
        if (element.Parent is Panel parent)
        {
            parent.Children.Remove(element);
        }
    }
}

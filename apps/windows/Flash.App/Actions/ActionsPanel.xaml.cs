using Flash.App.Settings;
using Flash.Kit.Actions;
using Flash.Kit.Launcher;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Actions;

/// <summary>
/// The actions panel: the content of a windowed popup of the launcher, so it can extend past the
/// launcher's edges. A second window lost the launcher's activation on every click, because the
/// clicked window's content takes the keyboard focus and so activates its window whatever its styles
/// say; the popup belongs to the launcher's own content, so a click on an item runs it while the
/// launcher stays active and the query field keeps the focus.
/// </summary>
internal sealed partial class ActionsPanel : UserControl
{
    private readonly ActionPanelModel _model;
    private readonly Popup _host;
    private readonly System.Collections.ObjectModel.ObservableCollection<object> _items = [];

    /// <summary>An item was clicked: the app runs it as Enter on it would.</summary>
    public Action<PanelAction>? Clicked { get; set; }

    public ActionsPanel(ActionPanelModel model, Popup host)
    {
        _model = model;
        _host = host;
        InitializeComponent();
        // Windowed, so the panel may extend above the launcher; it closes only with the launcher's own
        // keys and hides, never by a click elsewhere.
        _host.ShouldConstrainToRootBounds = false;
        _host.IsLightDismissEnabled = false;
        _host.Child = this;
        Frame.BorderThickness = new Thickness(ActionsPanelLayout.Divider);
        Header.Margin = new Thickness(ActionsPanelLayout.HeaderLeft, ActionsPanelLayout.TopPadding, ActionsPanelLayout.HeaderLeft, 0);
        Items.Padding = new Thickness(ActionsPanelLayout.ItemInset, 0, ActionsPanelLayout.ItemInset, ActionsPanelLayout.ItemInset);
        FilterRow.Padding = new Thickness(ActionsPanelLayout.FilterLeft, 0, ActionsPanelLayout.FilterLeft, 0);
        Items.ItemsSource = _items;
        Items.ContainerContentChanging += OnContainer;
        Items.ItemClick += (_, e) =>
        {
            if (e.ClickedItem is int index && index < _model.Items.Count)
            {
                _model.Select(index);
                Clicked?.Invoke(_model.Items[index]);
            }
        };
    }

    /// <summary>The root, whose theme follows the appearance setting.</summary>
    public FrameworkElement RootElement => Frame;

    /// <summary>Shows the model's items over the launcher's bottom right, in the launcher's units.</summary>
    public void ShowFor(double launcherWidth, double launcherHeight)
    {
        Render();
        var place = ActionsPanelFrame.Place(launcherWidth, launcherHeight, _model.Items.Count);
        Width = place.Width;
        Height = place.Height;
        _host.HorizontalOffset = place.X;
        _host.VerticalOffset = place.Y;
        _host.IsOpen = true;
    }

    /// <summary>Redraws the header, the items, the selection and the filter.</summary>
    public void Render()
    {
        Header.Text = _model.Header;
        _items.Clear();
        for (var i = 0; i < _model.Items.Count; i++)
        {
            _items.Add(i);
        }
        Items.SelectedIndex = _model.Selected;
        Filter.Text = _model.Filter;
        AutomationProperties.SetName(FilterRow, _model.Filter);
        Placeholder.Visibility = _model.Filter.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>Follows a move of the selection.</summary>
    public void RenderSelection()
    {
        Items.SelectedIndex = _model.Selected;
        for (var i = 0; i < _model.Items.Count; i++)
        {
            if (Items.ContainerFromIndex(i) is ListViewItem { ContentTemplateRoot: Grid { Children: [TextBlock title, ..] } })
            {
                SetTitleStyle(title, _model.Items[i], i == _model.Selected);
            }
        }
    }

    // A local foreground would beat the selected states' on-selection text, so the danger style is set
    // only while the item is not selected, and a reused container never keeps it.
    private static void SetTitleStyle(TextBlock title, PanelAction item, bool selected)
    {
        if (item.IsDestructive && !selected)
        {
            title.Style = SettingsUi.StyleOf("ActionDangerTitle");
        }
        else
        {
            title.ClearValue(FrameworkElement.StyleProperty);
        }
    }

    /// <summary>Calls back once with the clock of the first frame after the panel's next layout, the
    /// launcher's own show stamp: Ctrl+K's cost is measured to a drawn panel, not to its window existing.</summary>
    public void StampFirstFrame(Action<long> stamped)
    {
        void OnRendered(object? sender, RenderedEventArgs args)
        {
            CompositionTarget.Rendered -= OnRendered;
            stamped(TimingProbe.Now());
        }
        void OnLayout(object? sender, object args)
        {
            LayoutUpdated -= OnLayout;
            CompositionTarget.Rendered += OnRendered;
        }
        LayoutUpdated += OnLayout;
    }

    /// <summary>Hides the panel.</summary>
    public void HidePanel() => _host.IsOpen = false;

    private void OnContainer(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        if (args.InRecycleQueue || args.Item is not int index || index >= _model.Items.Count
            || args.ItemContainer is not { } container || container.ContentTemplateRoot is not Grid grid || grid.Children.Count != 2)
        {
            return;
        }
        var item = _model.Items[index];
        if (grid.Children[0] is TextBlock title)
        {
            title.Text = item.DisplayTitle;
            title.Margin = new Thickness(ActionsPanelLayout.ItemTitleLeft, 0, 0, 0);
            SetTitleStyle(title, item, index == _model.Selected);
        }
        if (grid.Children[1] is StackPanel caps)
        {
            caps.Children.Clear();
            caps.Children.Add(SettingsUi.Keycaps(item.Keycaps));
            caps.Margin = new Thickness(0, 0, ActionsPanelLayout.ItemTitleLeft, 0);
        }
        // A click on an item leaves the keyboard focus in the query field, which routes the panel's keys.
        container.AllowFocusOnInteraction = false;
        AutomationProperties.SetAutomationId(container, "flash.actions.item");
        AutomationProperties.SetName(container, item.AccessibleName);
        args.Handled = true;
    }
}

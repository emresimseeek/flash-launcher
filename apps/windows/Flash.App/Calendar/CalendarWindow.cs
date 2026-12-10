using System.Globalization;
using Flash.App.Launcher;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Apps;
using Flash.Kit.Calendar;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using Windows.UI.Core;
using static Flash.App.Calendar.CalendarLook;

namespace Flash.App.Calendar;

/// <summary>
/// The Calendar window, built in code: a toolbar, the mini-month and calendar list, the Day or Week grid
/// with its time gutters, the event inspector and the core's event form as a sheet. It draws
/// <see cref="CalendarWindowState"/> and sends it every click and key.
/// </summary>
internal sealed partial class CalendarWindow : Window
{
    private readonly CalendarWindowState _state;
    private readonly IUiTimers _timers;
    private readonly PartGrid _root = new();
    private readonly Grid _titleBar = new();
    private readonly Grid _body = new();
    private readonly Border _status = new();
    private IDisposable? _tick;
    private bool _isFocusPlaced;

    /// <summary>Raised when the window closed.</summary>
    public event Action? Gone;

    public CalendarWindow(CalendarWindowState state, IUiTimers timers)
    {
        _state = state;
        _timers = timers;
        Title = "Calendar";
        _root.Background = BrushOf("FlashBgWindowBrush");
        AutomationProperties.SetAutomationId(_root, "flash.calendar");
        _root.RowDefinitions.Add(AutoRow());
        _root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(FlashTokens.Calendar.ToolbarHeight) });
        _root.RowDefinitions.Add(AutoRow());
        _root.RowDefinitions.Add(StarRow());
        var caption = Text("Calendar", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush");
        caption.Margin = new Thickness(FlashTokens.Space.L, 0, 0, 0);
        caption.VerticalAlignment = VerticalAlignment.Center;
        _titleBar.Children.Add(caption);
        _root.At(_titleBar, 0, 0);
        Content = _root;
        _ = WindowGlue.Apply(this, _titleBar, FlashTokens.Calendar.WindowWidth, FlashTokens.Calendar.WindowHeight, resizable: true);
        _root.Loaded += (_, _) => _titleBar.Height = AppWindow.TitleBar.Height / (_root.XamlRoot?.RasterizationScale ?? 1);
        BuildToolbar();
        BuildStatus();
        BuildBody();
        BuildSheet();
        // Handled keys come too: a multi-line field takes Enter, and Ctrl+Enter must still send the form.
        _root.AddHandler(UIElement.KeyDownEvent, new KeyEventHandler(OnKeyDown), true);
        _root.CharacterReceived += OnCharacterReceived;
        Activated += (_, e) =>
        {
            if (e.WindowActivationState == WindowActivationState.Deactivated)
            {
                return;
            }
            RefreshLocale();
            if (!_isFocusPlaced)
            {
                _isFocusPlaced = true;
                FocusGrid();
            }
        };
        _state.Changed += Render;
        Closed += OnClosed;
        Render();
        ScheduleTick();
    }

    /// <summary>The window root, whose theme follows the appearance setting.</summary>
    public FrameworkElement RootElement => _root;

    private void BuildBody()
    {
        _body.ColumnDefinitions.Add(Column(FlashTokens.Calendar.SidebarWidth));
        _body.ColumnDefinitions.Add(AutoColumn());
        _body.ColumnDefinitions.Add(StarColumn());
        _body.ColumnDefinitions.Add(AutoColumn());
        _body.ColumnDefinitions.Add(AutoColumn());
        _body.At(BuildSidebarHost(), 0, 0);
        _body.At(Divider(isVertical: true), 0, 1);
        _body.At(BuildGridHost(), 0, 2);
        _body.At(_inspectorDivider, 0, 3);
        _body.At(BuildInspectorHost(), 0, 4);
        _root.At(_body, 3, 0);
    }

    private void BuildStatus()
    {
        _status.Background = BrushOf("FlashBgCardBrush");
        _status.BorderBrush = BrushOf("FlashStrokeDividerBrush");
        _status.BorderThickness = new Thickness(0, 0, 0, FlashTokens.Launcher.DividerWidth);
        _status.Padding = new Thickness(FlashTokens.Space.L, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        AutomationProperties.SetLiveSetting(_status, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        _root.At(_status, 2, 0);
    }

    private void RenderStatus()
    {
        if (_state.StatusMessage is not { } line)
        {
            _status.Visibility = Visibility.Collapsed;
            return;
        }
        var row = new Grid { ColumnSpacing = FlashTokens.Space.S };
        row.ColumnDefinitions.Add(StarColumn());
        row.ColumnDefinitions.Add(AutoColumn());
        var text = Text(line, FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
        text.VerticalAlignment = VerticalAlignment.Center;
        row.At(text, 0, 0);
        row.At(IconButton(Symbol.Cancel, "Dismiss Message", _state.ClearStatus), 0, 1);
        _status.Child = row;
        _status.Visibility = Visibility.Visible;
    }

    // Every change redraws what it can touch; the grid only when what it shows changed, so a drag that
    // holds the pointer is never rebuilt under it.
    private void Render()
    {
        RenderToolbar();
        RenderStatus();
        RenderSidebar();
        RenderGrid();
        RenderDraft();
        RenderInspector();
        RenderSheet();
        SyncSearchFocus();
    }

    // The "now" line moves once a minute, on the minute, and only while the window is open. It moves in
    // place: a rebuild would take the keyboard from whatever the user is on.
    private void ScheduleTick()
    {
        _tick = _timers.Once(CalendarTime.UntilNextMinute(_state.Now), () =>
        {
            // Each section rebuilds only when its key changed: at midnight, where Today moved.
            RenderGrid();
            RenderSidebar();
            RenderInspector();
            MoveNow();
            UpdateTimingBadge();
            ScheduleTick();
        });
    }

    // The zone and the regional format can change while the window is open, and .NET keeps both cached.
    private void RefreshLocale()
    {
        TimeZoneInfo.ClearCachedData();
        CultureInfo.CurrentCulture.ClearCachedData();
        _state.SetLocale(TimeZoneInfo.Local, new CultureInfo(CultureInfo.CurrentCulture.Name, useUserOverride: true));
    }

    private void OnKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (_drag is not null)
        {
            // The pointer still holds the drag: a shortcut would move the grid under it, and Esc drops it.
            if (e.Key == VirtualKey.Escape)
            {
                CancelDrag();
                e.Handled = true;
            }
            else if (KeyOf(e.Key) is not null)
            {
                e.Handled = true;
            }
            return;
        }
        var hasCtrl = (InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control) & CoreVirtualKeyStates.Down) != 0;
        if (e.Key == VirtualKey.Enter && hasCtrl && _state.Form.IsOpen)
        {
            _state.SubmitForm();
            e.Handled = true;
            return;
        }
        if (!e.Handled && KeyOf(e.Key) is { } key)
        {
            e.Handled = _state.HandleKey(key, hasCtrl, IsTyping());
        }
    }

    private static CalendarKey? KeyOf(VirtualKey key) => key switch
    {
        VirtualKey.Left => CalendarKey.Left,
        VirtualKey.Right => CalendarKey.Right,
        VirtualKey.T => CalendarKey.T,
        VirtualKey.D => CalendarKey.D,
        VirtualKey.W => CalendarKey.W,
        VirtualKey.N => CalendarKey.N,
        VirtualKey.K => CalendarKey.K,
        VirtualKey.Escape => CalendarKey.Escape,
        _ => null,
    };

    // '/' is matched by the character it types, so it works on layouts that put it on another key (Shift+7
    // on Turkish Q). AltGr reports Ctrl as down, so the character alone decides.
    private void OnCharacterReceived(UIElement sender, CharacterReceivedRoutedEventArgs e)
    {
        if (e.Character == '/' && _drag is null && _state.HandleKey(CalendarKey.Slash, hasCtrl: false, IsTyping()))
        {
            e.Handled = true;
        }
    }

    // A text field other than the search has the keyboard: letters belong to it, not to the shortcuts.
    private bool IsTyping() =>
        _root.XamlRoot is { } xamlRoot
        && FocusManager.GetFocusedElement(xamlRoot) is TextBox or PasswordBox or AutoSuggestBox or ComboBox or CalendarDatePicker or TimePicker;

    private void FocusGrid() => _ = _scroll.Focus(FocusState.Programmatic);

    // The sidebar and the inspector are rebuilt from the state, so the control that had the keyboard is a
    // new object afterwards. Its tag finds the new one, which takes the keyboard back once it is loaded.
    private (string Tag, FocusState State)? FocusedTag() =>
        _root.XamlRoot is { } xamlRoot && FocusManager.GetFocusedElement(xamlRoot) is FrameworkElement { Tag: string tag } element
            ? (tag, element is Control control ? control.FocusState : FocusState.Keyboard)
            : null;

    // A drawn element inside a control, so it can take the keyboard and shows the system focus rectangle.
    private static ContentControl Focusable(FrameworkElement content, string name)
    {
        var control = new ContentControl
        {
            Content = content,
            IsTabStop = true,
            UseSystemFocusVisuals = true,
            HorizontalAlignment = content.HorizontalAlignment,
            VerticalAlignment = content.VerticalAlignment,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            VerticalContentAlignment = VerticalAlignment.Stretch,
        };
        AutomationProperties.SetName(control, name);
        return control;
    }

    private static void Refocus(FrameworkElement element, string tag, (string Tag, FocusState State)? focused)
    {
        element.Tag = tag;
        if (focused is not { } was || was.Tag != tag)
        {
            return;
        }
        void OnLoaded(object sender, RoutedEventArgs e)
        {
            element.Loaded -= OnLoaded;
            _ = element.Focus(was.State == FocusState.Unfocused ? FocusState.Programmatic : was.State);
        }
        element.Loaded += OnLoaded;
    }

    private void OnClosed(object sender, WindowEventArgs args)
    {
        _tick?.Dispose();
        _tick = null;
        _state.Changed -= Render;
        _root.CharacterReceived -= OnCharacterReceived;
        if (_state.Form.IsOpen)
        {
            _state.DismissForm();
        }
        Gone?.Invoke();
    }
}

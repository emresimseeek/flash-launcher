using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Calendar;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;
using static Flash.App.Calendar.CalendarLook;

namespace Flash.App.Calendar;

/// <summary>The Day or Week grid: day headers, the all-day row, and the scrolled hours with the time
/// gutters, half-hour guides, event blocks and the "now" line.</summary>
internal sealed partial class CalendarWindow
{
    private const double HourHeight = FlashTokens.Calendar.HourHeight;

    private readonly Grid _dayHeader = new() { Height = FlashTokens.Calendar.DayHeaderHeight };
    private readonly Grid _allDay = new() { MinHeight = FlashTokens.Calendar.AllDayHeight };
    private readonly Grid _hours = new() { Height = CalendarTime.HoursPerDay * HourHeight };
    private readonly ScrollViewer _scroll = new()
    {
        VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        IsTabStop = true,
    };

    private readonly Dictionary<DateOnly, Canvas> _columns = [];

    // The event blocks on the grid, so a press inside one never starts a new event under it.
    private readonly HashSet<UIElement> _blocks = [];
    private object? _gridKey;
    private bool _isScrolledToMorning;

    // Today's "now" marks, moved in place each minute.
    private (Rectangle Line, Ellipse Dot)? _nowMarks;
    private (Border Pill, TextBlock Time)? _nowPill;

    private Grid BuildGridHost()
    {
        var host = new Grid();
        host.RowDefinitions.Add(AutoRow());
        host.RowDefinitions.Add(AutoRow());
        host.RowDefinitions.Add(AutoRow());
        host.RowDefinitions.Add(StarRow());
        _dayHeader.Background = BrushOf("FlashBgWindowBrush");
        host.At(_dayHeader, 0, 0);
        host.At(_allDay, 1, 0);
        host.At(Divider(isVertical: false), 2, 0);
        _scroll.Content = _hours;
        AutomationProperties.SetAutomationId(_scroll, "flash.calendar.grid");
        AutomationProperties.SetName(_scroll, "Calendar Grid");
        _scroll.SizeChanged += (_, _) => ScrollToMorningOnce();
        host.At(_scroll, 3, 0);
        return host;
    }

    private void ScrollToMorningOnce()
    {
        if (!_isScrolledToMorning && _scroll.ScrollableHeight > 0)
        {
            var top = CalendarLayout.TopOf(CalendarLayout.FirstVisibleHour * CalendarTime.MinutesPerHour, HourHeight);
            _isScrolledToMorning = _scroll.ChangeView(null, Math.Min(top, _scroll.ScrollableHeight), null, true);
        }
    }

    // What the grid draws; equal keys mean nothing it shows changed. The minute is not in it: the "now"
    // marks move in place, and a new day changes Today.
    private object GridKey() => (
        _state.Anchor,
        _state.ViewMode,
        _state.FilterVersion,
        _state.SecondaryZoneId,
        _state.SelectedKey,
        _state.Today,
        _state.Zone.Id,
        _state.Culture.Name);

    private void RenderGrid()
    {
        var key = GridKey();
        if (_drag is not null || key.Equals(_gridKey))
        {
            return;
        }
        _gridKey = key;
        var focused = FocusedTag();
        var days = _state.VisibleDays;
        var secondary = _state.SecondaryZone;
        var gutters = secondary is null ? 1 : 2;
        foreach (var grid in new[] { _dayHeader, _allDay, _hours })
        {
            grid.Children.Clear();
            grid.ColumnDefinitions.Clear();
            for (var i = 0; i < gutters; i++)
            {
                grid.ColumnDefinitions.Add(Column(FlashTokens.Calendar.TimeColumnWidth));
            }
            for (var i = 0; i < days.Count; i++)
            {
                grid.ColumnDefinitions.Add(StarColumn());
            }
        }
        _columns.Clear();
        _blocks.Clear();
        _nowMarks = null;
        _nowPill = null;
        if (secondary is not null && _state.SecondaryPreset is { } preset)
        {
            // Labelled on the first shown day, as the local zone's code is; a week that crosses a DST change
            // shifts the second zone's hours only from that day on.
            _dayHeader.At(ZoneButton(preset.ShortCode), 0, 0);
            _hours.At(Gutter(hour => CalendarText.SecondaryHourLabel(hour, days[0], _state.Zone, secondary), hasNowPill: false), 0, 0);
        }
        _dayHeader.At(ZoneButton(_state.LocalZoneCode), 0, gutters - 1);
        _hours.At(Gutter(hour => CalendarLayout.MinuteOfDay(hour * CalendarTime.MinutesPerHour), hasNowPill: true), 0, gutters - 1);
        var allDayLabel = Text("all-day", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
        allDayLabel.HorizontalAlignment = HorizontalAlignment.Right;
        allDayLabel.VerticalAlignment = VerticalAlignment.Center;
        allDayLabel.Margin = new Thickness(0, 0, FlashTokens.Space.S, 0);
        _allDay.At(allDayLabel, 0, gutters - 1);
        for (var i = 0; i < days.Count; i++)
        {
            _dayHeader.At(DayHeader(days[i], focused), 0, gutters + i);
            _allDay.At(AllDayCell(days[i]), 0, gutters + i);
            _hours.At(DayColumn(days[i]), 0, gutters + i);
        }
        _allDay.Visibility = days.Any(day => _state.AllDayEvents(day).Count > 0) ? Visibility.Visible : Visibility.Collapsed;
    }

    private void MoveNow()
    {
        var today = _state.VisibleDays.FirstOrDefault(_state.IsToday);
        if (_state.NowMinutes(today) is not { } now)
        {
            return;
        }
        if (_nowMarks is { } marks)
        {
            PlaceNowLine(marks.Line, marks.Dot, now);
        }
        if (_nowPill is { } pill)
        {
            pill.Time.Text = CalendarTime.ClockText(_state.Now, _state.Zone);
            Canvas.SetTop(pill.Pill, CalendarLayout.CentredTop(now, HourHeight, FlashTokens.Calendar.NowBadgeHeight));
        }
    }

    private Button ZoneButton(string code)
    {
        var button = new Button
        {
            Content = Text(code, FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush"),
            Style = SettingsUi.StyleOf("SettingsLink"),
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Bottom,
            Flyout = ZoneMenu(),
        };
        AutomationProperties.SetName(button, "Time Zones");
        ToolTipService.SetToolTip(button, "Time Zones");
        return button;
    }

    private MenuFlyout ZoneMenu()
    {
        var menu = new MenuFlyout();
        var single = new ToggleMenuFlyoutItem { Text = "One Time Zone", IsChecked = _state.SecondaryPreset is null };
        single.Click += (_, _) => _state.SetSecondaryZone("");
        menu.Items.Add(single);
        menu.Items.Add(new MenuFlyoutSeparator());
        foreach (var preset in CalendarTimeZones.Presets)
        {
            var item = new ToggleMenuFlyoutItem { Text = $"{preset.Label} ({preset.ShortCode})", IsChecked = preset.Id == _state.SecondaryZoneId };
            var id = preset.Id;
            item.Click += (_, _) => _state.SetSecondaryZone(id);
            menu.Items.Add(item);
        }
        return menu;
    }

    private Canvas Gutter(Func<int, string> label, bool hasNowPill)
    {
        var gutter = new Canvas { IsHitTestVisible = false };
        // Hour 0 sits on the grid's top edge, where its label would be cut in half.
        for (var hour = 1; hour < CalendarTime.HoursPerDay; hour++)
        {
            var text = Text(label(hour), FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
            text.Width = FlashTokens.Calendar.TimeColumnWidth - FlashTokens.Space.S;
            text.TextAlignment = TextAlignment.Right;
            Canvas.SetTop(text, CalendarLayout.CentredTop(hour * CalendarTime.MinutesPerHour, HourHeight, FlashTokens.Font.Size.Keycap));
            gutter.Children.Add(text);
        }
        if (hasNowPill && _state.VisibleDays.FirstOrDefault(_state.IsToday) is var today && _state.NowMinutes(today) is { } now)
        {
            gutter.Children.Add(NowPill(now));
        }
        return gutter;
    }

    private Border NowPill(double minutes)
    {
        var time = new TextBlock
        {
            Text = CalendarTime.ClockText(_state.Now, _state.Zone),
            FontFamily = UiFont(),
            FontSize = FlashTokens.Font.Size.Keycap,
            Foreground = BrushOf("FlashTextPrimaryBrush"),
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        var pill = new Border
        {
            Background = BrushOf("FlashStatusDangerBrush"),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs, 0),
            Height = FlashTokens.Calendar.NowBadgeHeight,
            Width = FlashTokens.Calendar.TimeColumnWidth - FlashTokens.Space.Xs,
            Child = time,
        };
        Canvas.SetTop(pill, CalendarLayout.CentredTop(minutes, HourHeight, FlashTokens.Calendar.NowBadgeHeight));
        _nowPill = (pill, time);
        return pill;
    }

    private ContentControl DayHeader(DateOnly day, (string Tag, FocusState State)? focused)
    {
        var isToday = _state.IsToday(day);
        var cell = new StackPanel { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center };
        var caps = Text(CalendarMonth.WeekdayCaps(day, _state.Culture), FlashTokens.Font.Size.SectionHeader, isToday ? "FlashAccentTextBrush" : "FlashTextTertiaryBrush");
        caps.HorizontalAlignment = HorizontalAlignment.Center;
        cell.Children.Add(caps);
        var number = Strong(day.Day.ToString(_state.Culture), FlashTokens.Font.Size.Heading3, isToday ? "FlashAccentOnFillBrush" : "FlashTextPrimaryBrush");
        number.HorizontalAlignment = HorizontalAlignment.Center;
        number.VerticalAlignment = VerticalAlignment.Center;
        cell.Children.Add(new Border
        {
            Width = FlashTokens.Emoji.PreviewGlyphSize,
            Height = FlashTokens.Emoji.PreviewGlyphSize,
            CornerRadius = new CornerRadius(FlashTokens.RichUi.HudRadius),
            Background = isToday ? BrushOf("FlashAccentFillBrush") : null,
            Child = number,
        });
        var face = new Grid { Background = BrushOf("FlashBgWindowBrush") };
        face.Children.Add(cell);
        var header = Focusable(face, day.ToString("D", _state.Culture));
        header.Tapped += (_, _) => _state.SelectDay(day);
        header.KeyDown += (_, e) =>
        {
            if (e.Key is Windows.System.VirtualKey.Enter or Windows.System.VirtualKey.Space)
            {
                _state.SelectDay(day);
                e.Handled = true;
            }
        };
        Refocus(header, $"header:{CalendarTime.Ymd(day)}", focused);
        return header;
    }

    private StackPanel AllDayCell(DateOnly day)
    {
        var cell = new StackPanel
        {
            Spacing = FlashTokens.Launcher.DividerWidth,
            Padding = new Thickness(FlashTokens.Launcher.DividerWidth, FlashTokens.Space.Xs, FlashTokens.Space.Xs, FlashTokens.Space.Xs),
            BorderBrush = BrushOf("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth, 0, 0, 0),
        };
        foreach (var ev in _state.AllDayEvents(day))
        {
            var pill = new Border
            {
                Background = BrushOf(ev.ItemKey == _state.SelectedKey ? "FlashFillSelectedBrush" : "FlashBgCardBrush"),
                BorderBrush = EventBrush(ev.ColorHex),
                BorderThickness = new Thickness(FlashTokens.Page.QuoteBarWidth, 0, 0, 0),
                CornerRadius = new CornerRadius(FlashTokens.Calendar.EventRadius),
                Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.Xs, 0),
                MinHeight = FlashTokens.Calendar.MinEventHeight,
                Child = Text(ev.DisplayTitle(), FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"),
            };
            AutomationProperties.SetName(pill, ev.DisplayTitle());
            var key = ev.ItemKey;
            pill.Tapped += (_, _) => _state.Select(key);
            cell.Children.Add(pill);
        }
        return cell;
    }

    private Grid DayColumn(DateOnly day)
    {
        var isTinted = _state.IsToday(day) && _state.ViewMode == CalendarViewMode.Week;
        var column = new Grid
        {
            Background = BrushOf(isTinted ? "FlashBgCardBrush" : "FlashBgWindowBrush"),
            BorderBrush = BrushOf("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth, 0, 0, 0),
        };
        column.Children.Add(HourLines());
        var canvas = new Canvas();
        var placed = new List<(FrameworkElement Block, CalendarPositionedEvent Placed)>();
        foreach (var item in _state.TimedEvents(day))
        {
            var block = EventBlock(day, item);
            canvas.Children.Add(block);
            placed.Add((block, item));
        }
        canvas.SizeChanged += (_, _) => LayoutBlocks(canvas, placed);
        column.Children.Add(canvas);
        if (_state.NowMinutes(day) is { } now)
        {
            _nowMarks = AddNowLine(column, now);
        }
        column.PointerPressed += (_, e) => OnColumnPressed(day, column, e);
        column.PointerMoved += (_, e) => OnColumnMoved(column, e);
        column.PointerReleased += (_, e) => OnColumnReleased(column, e);
        column.PointerCaptureLost += (_, _) => CancelDrag();
        _columns[day] = canvas;
        return column;
    }

    private static StackPanel HourLines()
    {
        var lines = new StackPanel { IsHitTestVisible = false };
        for (var hour = 0; hour < CalendarTime.HoursPerDay; hour++)
        {
            lines.Children.Add(new Border
            {
                Height = HourHeight,
                BorderBrush = BrushOf("FlashStrokeDividerBrush"),
                BorderThickness = new Thickness(0, hour == 0 ? 0 : FlashTokens.Launcher.DividerWidth, 0, 0),
                Child = new Border
                {
                    Height = HourHeight / 2,
                    VerticalAlignment = VerticalAlignment.Top,
                    BorderBrush = BrushOf("FlashStrokeDividerBrush"),
                    BorderThickness = new Thickness(0, 0, 0, FlashTokens.Launcher.DividerWidth),
                    Opacity = FlashTokens.Calendar.HalfHourDividerOpacity,
                },
            });
        }
        return lines;
    }

    private static (Rectangle Line, Ellipse Dot) AddNowLine(Grid column, double minutes)
    {
        var line = new Rectangle
        {
            Height = FlashTokens.Calendar.NowLineHeight,
            Fill = BrushOf("FlashStatusDangerBrush"),
            VerticalAlignment = VerticalAlignment.Top,
            IsHitTestVisible = false,
        };
        var dot = new Ellipse
        {
            Width = FlashTokens.Calendar.DotSize,
            Height = FlashTokens.Calendar.DotSize,
            Fill = BrushOf("FlashStatusDangerBrush"),
            HorizontalAlignment = HorizontalAlignment.Left,
            VerticalAlignment = VerticalAlignment.Top,
            IsHitTestVisible = false,
        };
        PlaceNowLine(line, dot, minutes);
        column.Children.Add(line);
        column.Children.Add(dot);
        return (line, dot);
    }

    private static void PlaceNowLine(Rectangle line, Ellipse dot, double minutes)
    {
        var top = CalendarLayout.TopOf(minutes, HourHeight);
        var half = FlashTokens.Calendar.DotSize / 2;
        var lineTop = top - (FlashTokens.Calendar.NowLineHeight / 2);
        line.Margin = new Thickness(0, lineTop, 0, 0);
        dot.Margin = new Thickness(-half, top - half, 0, 0);
    }

    private static void LayoutBlocks(Canvas canvas, List<(FrameworkElement Block, CalendarPositionedEvent Placed)> placed)
    {
        // A gap on the right leaves room to start a new event beside a full column.
        var width = Math.Max(0, canvas.ActualWidth - FlashTokens.Space.Xs);
        foreach (var (block, item) in placed)
        {
            var columnWidth = width / item.ColumnCount;
            block.Width = Math.Max(0, columnWidth - FlashTokens.Launcher.DividerWidth);
            block.Height = Math.Max(CalendarLayout.TopOf(item.DurationMinutes, HourHeight) - FlashTokens.Launcher.DividerWidth, FlashTokens.Calendar.MinEventHeight);
            Canvas.SetLeft(block, columnWidth * item.ColumnIndex);
            Canvas.SetTop(block, CalendarLayout.TopOf(item.StartMinutes, HourHeight));
        }
    }

    private Border EventBlock(DateOnly day, CalendarPositionedEvent placed)
    {
        var ev = placed.Event;
        var restBrush = BrushOf(ev.ItemKey == _state.SelectedKey ? "FlashFillSelectedBrush" : "FlashBgCardBrush");
        var face = new Grid();
        face.Children.Add(BlockText(ev, CalendarLayout.Shape(placed.DurationMinutes)));
        var block = new Border
        {
            Background = restBrush,
            BorderBrush = EventBrush(ev.ColorHex),
            BorderThickness = new Thickness(FlashTokens.Page.QuoteBarWidth, 0, 0, 0),
            CornerRadius = new CornerRadius(FlashTokens.Calendar.EventRadius),
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.Xs, 0),
            Child = face,
        };
        Rectangle? mark = null;
        Border? grip = null;
        if (ev.CanEdit())
        {
            (grip, mark) = ResizeGrip(day, placed, restBrush);
            face.Children.Add(grip);
        }
        _blocks.Add(block);
        AutomationProperties.SetName(block, $"{ev.DisplayTitle()}, {CalendarText.TimeRange(ev, _state.Zone)}");
        block.PointerEntered += (_, _) => Hover(block, grip, mark, BrushOf("FlashFillHoverBrush"), isShown: true);
        block.PointerExited += (_, _) => Hover(block, grip, mark, restBrush, isShown: false);
        block.Tapped += (_, e) =>
        {
            _state.Select(ev.ItemKey);
            e.Handled = true;
        };
        return block;
    }

    private static void Hover(Border block, Border? grip, Rectangle? mark, Microsoft.UI.Xaml.Media.Brush? brush, bool isShown)
    {
        block.Background = brush;
        if (grip is not null && mark is not null)
        {
            grip.Background = brush;
            mark.Visibility = isShown ? Visibility.Visible : Visibility.Collapsed;
        }
    }

    private StackPanel BlockText(CalendarEventRecord ev, CalendarBlockShape shape)
    {
        var text = new StackPanel();
        var title = Strong(ev.DisplayTitle(), FlashTokens.Font.Size.Footer, ev.IsDeclined() ? "FlashTextTertiaryBrush" : "FlashTextPrimaryBrush");
        if (ev.IsDeclined())
        {
            title.TextDecorations = Windows.UI.Text.TextDecorations.Strikethrough;
        }
        if (shape == CalendarBlockShape.Compact)
        {
            var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
            line.Children.Add(title);
            line.Children.Add(Text(CalendarTime.ClockText(ev.StartSeconds, _state.Zone), FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush"));
            text.Children.Add(line);
            return text;
        }
        text.Children.Add(title);
        text.Children.Add(Text(CalendarText.TimeRange(ev, _state.Zone), FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush"));
        if (shape == CalendarBlockShape.Tall && ev.Location.Length > 0)
        {
            text.Children.Add(Text(ev.Location, FlashTokens.Font.Size.Footer, "FlashTextTertiaryBrush"));
        }
        return text;
    }
}

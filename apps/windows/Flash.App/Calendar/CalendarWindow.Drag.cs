using Flash.Core;
using Flash.Design;
using Flash.Kit.Calendar;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Win32;
using Windows.Win32.UI.WindowsAndMessaging;
using static Flash.App.Calendar.CalendarLook;

namespace Flash.App.Calendar;

/// <summary>Dragging on the grid: down an empty column draws a new event in quarter hours, and an event's
/// bottom grip moves its end. Both show a ghost while the pointer is held and act on release.</summary>
internal sealed partial class CalendarWindow
{
    private DragSession? _drag;
    private Border? _ghost;

    // The element that holds the pointer is kept with the drag, so Esc can let it go.
    private sealed class DragSession(DateOnly day, double startY, int anchorMinutes, ResizeTarget? resized, (UIElement Element, Pointer Pointer) capture)
    {
        public DateOnly Day { get; } = day;

        public double StartY { get; } = startY;

        public int AnchorMinutes { get; } = anchorMinutes;

        public ResizeTarget? Resized { get; } = resized;

        public (UIElement Element, Pointer Pointer) Capture { get; } = capture;

        public bool IsMoved { get; set; }
    }

    // The end the event had, so a release where the drag started writes nothing.
    private sealed record ResizeTarget(CalendarEventRecord Event, int StartMinutes, int EndMinutes);

    // How far a press must travel before it counts as a drag, so a click never creates or resizes an
    // event: the system's own drag distance, read for the window's scale and given back in view pixels.
    private double DragThreshold()
    {
        var scale = _root.XamlRoot?.RasterizationScale ?? 1;
        var dpi = (uint)Math.Round(scale * PInvoke.USER_DEFAULT_SCREEN_DPI);
        var pixels = Math.Abs(PInvoke.GetSystemMetricsForDpi(SYSTEM_METRICS_INDEX.SM_CYDRAG, dpi));
        return pixels == 0 ? FlashTokens.Space.Xs : pixels / scale;
    }

    private void OnColumnPressed(DateOnly day, Grid column, PointerRoutedEventArgs e)
    {
        var point = e.GetCurrentPoint(column);
        if (_drag is not null || _state.Form.IsOpen || !point.Properties.IsLeftButtonPressed
            || IsInsideBlock(e.OriginalSource as DependencyObject, column) || !column.CapturePointer(e.Pointer))
        {
            return;
        }
        _drag = new DragSession(day, point.Position.Y, CalendarLayout.SnappedMinutes(point.Position.Y, HourHeight), null, (column, e.Pointer));
        e.Handled = true;
    }

    private bool IsInsideBlock(DependencyObject? at, UIElement column)
    {
        for (; at is not null && !ReferenceEquals(at, column); at = VisualTreeHelper.GetParent(at))
        {
            if (at is UIElement element && _blocks.Contains(element))
            {
                return true;
            }
        }
        return false;
    }

    private void OnColumnMoved(Grid column, PointerRoutedEventArgs e)
    {
        if (_drag is not { Resized: null } drag)
        {
            return;
        }
        var y = e.GetCurrentPoint(column).Position.Y;
        if (!drag.IsMoved && Math.Abs(y - drag.StartY) < DragThreshold())
        {
            return;
        }
        drag.IsMoved = true;
        _state.SetDraft(NewSlot(drag, y));
        e.Handled = true;
    }

    private static CalendarDragDraft NewSlot(DragSession drag, double y)
    {
        var (start, end) = CalendarLayout.DragInterval(drag.AnchorMinutes, CalendarLayout.SnappedMinutes(y, HourHeight));
        return new CalendarDragDraft(drag.Day, start, end, null);
    }

    private void OnColumnReleased(Grid column, PointerRoutedEventArgs e)
    {
        if (_drag is not { Resized: null } drag)
        {
            return;
        }
        // The slot is read where the pointer let go, not where the last move left the ghost.
        var draft = drag.IsMoved ? NewSlot(drag, e.GetCurrentPoint(column).Position.Y) : null;
        EndDrag(drag);
        e.Handled = true;
        if (draft is not null)
        {
            var (start, end) = CalendarTime.Interval(draft.Day, draft.StartMinutes, draft.EndMinutes, _state.Zone);
            _state.OpenCreate(start, end);
        }
        else if (_state.SelectedKey is not null)
        {
            _state.ClearSelection();
        }
        RenderGrid();
    }

    // The drag is cleared before the capture goes, so the capture-lost event that follows finds no drag.
    private void EndDrag(DragSession drag)
    {
        _drag = null;
        drag.Capture.Element.ReleasePointerCapture(drag.Capture.Pointer);
        _state.SetDraft(null);
    }

    private void CancelDrag()
    {
        if (_drag is not { } drag)
        {
            return;
        }
        EndDrag(drag);
        // A drag held the grid back from redrawing; whatever changed meanwhile shows now.
        RenderGrid();
    }

    private (Border Grip, Rectangle Mark) ResizeGrip(DateOnly day, CalendarPositionedEvent placed, Brush? restBrush)
    {
        var ev = placed.Event;
        var mark = new Rectangle
        {
            Width = FlashTokens.Calendar.ResizeGripWidth,
            Height = FlashTokens.Calendar.ResizeGripHeight,
            Fill = EventBrush(ev.ColorHex),
            Opacity = FlashTokens.Calendar.ResizeGripOpacity,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Visibility = Visibility.Collapsed,
        };
        var grip = new Border
        {
            Height = FlashTokens.Space.S,
            VerticalAlignment = VerticalAlignment.Bottom,
            Background = restBrush,
            Child = mark,
        };
        var start = (int)Math.Round(placed.StartMinutes);
        var end = (int)Math.Round(CalendarTime.MinutesInto(day, DateTimeOffset.FromUnixTimeSeconds(ev.EndSeconds), _state.Zone));
        grip.PointerPressed += (_, e) =>
        {
            if (_drag is null && !_state.Form.IsOpen && _columns.TryGetValue(day, out var canvas)
                && e.GetCurrentPoint(canvas).Properties.IsLeftButtonPressed && grip.CapturePointer(e.Pointer))
            {
                var target = new ResizeTarget(ev, start, Math.Max(end, start + CalendarLayout.SnapMinutes));
                _drag = new DragSession(day, e.GetCurrentPoint(canvas).Position.Y, start, target, (grip, e.Pointer));
            }
            e.Handled = true;
        };
        grip.PointerMoved += (_, e) => OnGripMoved(e);
        grip.PointerReleased += (_, e) => OnGripReleased(e);
        grip.PointerCaptureLost += (_, _) => CancelDrag();
        return (grip, mark);
    }

    // The end is measured in the day column, so a wheel scroll during the drag keeps it under the pointer.
    private int? ResizedEnd(DragSession drag, ResizeTarget resized, PointerRoutedEventArgs e) =>
        _columns.TryGetValue(drag.Day, out var canvas)
            ? CalendarLayout.ResizedEndMinutes(e.GetCurrentPoint(canvas).Position.Y, HourHeight, resized.StartMinutes)
            : null;

    private void OnGripMoved(PointerRoutedEventArgs e)
    {
        if (_drag is not { Resized: { } resized } drag || !_columns.TryGetValue(drag.Day, out var canvas))
        {
            return;
        }
        if (!drag.IsMoved && Math.Abs(e.GetCurrentPoint(canvas).Position.Y - drag.StartY) < DragThreshold())
        {
            return;
        }
        drag.IsMoved = true;
        if (ResizedEnd(drag, resized, e) is { } end)
        {
            _state.SetDraft(new CalendarDragDraft(drag.Day, resized.StartMinutes, end, resized.Event));
        }
        e.Handled = true;
    }

    private void OnGripReleased(PointerRoutedEventArgs e)
    {
        if (_drag is not { Resized: { } resized } drag)
        {
            return;
        }
        var end = drag.IsMoved ? ResizedEnd(drag, resized, e) : null;
        EndDrag(drag);
        e.Handled = true;
        if (end is { } minutes && minutes != resized.EndMinutes)
        {
            var newEnd = CalendarTime.Interval(drag.Day, resized.StartMinutes, minutes, _state.Zone).End;
            _state.Resize(resized.Event, newEnd);
        }
        RenderGrid();
    }

    // The ghost of the block a drag draws, over the column it is in; it takes no input, so the pointer
    // stays with the column or grip that holds it.
    private void RenderDraft()
    {
        if (_ghost?.Parent is Canvas old)
        {
            _ = old.Children.Remove(_ghost);
        }
        _ghost = null;
        if (_state.Draft is not { } draft || !_columns.TryGetValue(draft.Day, out var canvas))
        {
            return;
        }
        var label = new StackPanel();
        label.Children.Add(Strong(draft.Event?.DisplayTitle() ?? "New Event", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
        label.Children.Add(Text(
            $"{CalendarLayout.MinuteOfDay(draft.StartMinutes)} – {CalendarLayout.MinuteOfDay(draft.EndMinutes)}",
            FlashTokens.Font.Size.Footer,
            "FlashTextSecondaryBrush"));
        _ghost = new Border
        {
            Background = BrushOf("FlashFillSelectedBrush"),
            BorderBrush = BrushOf("FlashStrokeFocusBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.Calendar.EventRadius),
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.Xs, 0),
            Width = Math.Max(0, canvas.ActualWidth - FlashTokens.Space.Xs),
            Height = Math.Max(CalendarLayout.TopOf(draft.EndMinutes - draft.StartMinutes, HourHeight), FlashTokens.Calendar.MinEventHeight),
            IsHitTestVisible = false,
            Child = label,
        };
        Canvas.SetTop(_ghost, CalendarLayout.TopOf(draft.StartMinutes, HourHeight));
        canvas.Children.Add(_ghost);
    }
}

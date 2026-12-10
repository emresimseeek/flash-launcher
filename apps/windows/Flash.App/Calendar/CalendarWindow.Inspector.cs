using System.Globalization;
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

/// <summary>The event inspector: the calendar chip, the title and schedule with the second zone, Join and
/// the meeting note, the RSVP answer, the notes, and the edit and delete entries the event allows.</summary>
internal sealed partial class CalendarWindow
{
    private readonly Border _inspectorDivider = Divider(isVertical: true);
    private readonly ScrollViewer _inspector = new()
    {
        Width = FlashTokens.Calendar.PopoverWidth,
        VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
    };

    private bool _isDialogOpen;
    private object? _inspectorKey;

    // The countdown under the schedule ("in 5m", "now"), kept so the minute tick updates it in place.
    private Border? _timingBadge;

    private ScrollViewer BuildInspectorHost()
    {
        _inspector.Background = BrushOf("FlashBgElevatedBrush");
        AutomationProperties.SetAutomationId(_inspector, "flash.calendar.inspector");
        return _inspector;
    }

    // What the inspector draws; it is rebuilt only when one of these changed. The status line is in it so a
    // refused answer redraws the choice the event still has.
    private object InspectorKey() => (
        _state.SelectedEvent,
        _state.StatusMessage,
        _state.SecondaryZoneId,
        _state.Today,
        _state.Zone.Id,
        _state.Culture.Name);

    private void RenderInspector()
    {
        var key = InspectorKey();
        if (key.Equals(_inspectorKey))
        {
            return;
        }
        _inspectorKey = key;
        var ev = _state.SelectedEvent;
        var visibility = ev is null ? Visibility.Collapsed : Visibility.Visible;
        _inspector.Visibility = visibility;
        _inspectorDivider.Visibility = visibility;
        _timingBadge = null;
        if (ev is null)
        {
            _inspector.Content = null;
            return;
        }
        var focused = FocusedTag();
        var body = new StackPanel { Padding = new Thickness(FlashTokens.Space.L), Spacing = FlashTokens.Space.M };
        body.Children.Add(InspectorHeader(ev));
        var title = Strong(ev.DisplayTitle(), FlashTokens.Font.Size.Heading2, "FlashTextPrimaryBrush");
        title.TextWrapping = TextWrapping.Wrap;
        title.TextTrimming = TextTrimming.None;
        title.IsTextSelectionEnabled = true;
        AutomationProperties.SetHeadingLevel(title, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        body.Children.Add(title);
        body.Children.Add(ScheduleCard(ev));
        if (MeetingButtons(ev) is { } meeting)
        {
            body.Children.Add(meeting);
        }
        if (ev.CanRespond())
        {
            body.Children.Add(Text("GOING?", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
            body.Children.Add(Rsvp(ev, focused));
        }
        if (ev.Notes.Length > 0)
        {
            var notes = Text(ev.Notes, FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
            notes.TextWrapping = TextWrapping.Wrap;
            notes.TextTrimming = TextTrimming.None;
            notes.IsTextSelectionEnabled = true;
            body.Children.Add(Card(notes));
        }
        body.Children.Add(LinkButtons(ev));
        if (WriteButtons(ev) is { } writes)
        {
            body.Children.Add(writes);
        }
        _inspector.Content = body;
        UpdateTimingBadge();
    }

    private void UpdateTimingBadge()
    {
        if (_timingBadge is not { Child: TextBlock text } badge || _state.SelectedEvent is not { } ev)
        {
            return;
        }
        var nowSeconds = _state.Now.ToUnixTimeSeconds();
        var isShown = !ev.IsAllDay() && ev.EndSeconds > nowSeconds && CalendarTime.DayOf(ev.StartSeconds, _state.Zone) == _state.Today;
        text.Text = isShown ? CalendarText.TimingBadge(ev, nowSeconds) : "";
        badge.Visibility = isShown ? Visibility.Visible : Visibility.Collapsed;
    }

    private Grid InspectorHeader(CalendarEventRecord ev)
    {
        var head = new Grid { ColumnSpacing = FlashTokens.Space.S };
        head.ColumnDefinitions.Add(StarColumn());
        head.ColumnDefinitions.Add(AutoColumn());
        var chip = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        chip.Children.Add(new Ellipse
        {
            Width = FlashTokens.Calendar.DotSize,
            Height = FlashTokens.Calendar.DotSize,
            Fill = EventBrush(ev.ColorHex),
            VerticalAlignment = VerticalAlignment.Center,
        });
        chip.Children.Add(Badge(ev.CalendarName.Length == 0 ? "Calendar" : ev.CalendarName, "FlashBadgeNeutralBgBrush", "FlashBadgeNeutralFgBrush"));
        head.At(chip, 0, 0);
        head.At(IconButton(Symbol.Cancel, "Close Details", _state.ClearSelection), 0, 1);
        return head;
    }

    private static Border Card(UIElement content) => new()
    {
        Style = SettingsUi.StyleOf("SettingsCard"),
        BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
        CornerRadius = new CornerRadius(FlashTokens.RichUi.ToastRadius),
        Padding = new Thickness(FlashTokens.Space.M),
        Child = content,
    };

    private Border ScheduleCard(CalendarEventRecord ev)
    {
        var lines = new StackPanel { Spacing = FlashTokens.Space.Xs };
        var when = Text(CalendarText.ScheduleLine(ev, _state.Zone, _state.Culture), FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush");
        when.TextWrapping = TextWrapping.Wrap;
        lines.Children.Add(when);
        if (!ev.IsAllDay() && _state.SecondaryZone is { } zone && _state.SecondaryPreset is { } preset)
        {
            lines.Children.Add(Text(CalendarText.ZoneLine(ev, zone, preset.ShortCode), FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush"));
        }
        if (ev.Location.Length > 0)
        {
            var place = Text(ev.Location, FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
            place.TextWrapping = TextWrapping.Wrap;
            place.IsTextSelectionEnabled = true;
            lines.Children.Add(place);
        }
        _timingBadge = Badge("", "FlashBadgeAccentBgBrush", "FlashBadgeAccentFgBrush");
        _timingBadge.HorizontalAlignment = HorizontalAlignment.Left;
        lines.Children.Add(_timingBadge);
        return Card(lines);
    }

    private StackPanel? MeetingButtons(CalendarEventRecord ev)
    {
        var buttons = new StackPanel { Spacing = FlashTokens.Space.S };
        if (ev.HasJoinUrl())
        {
            var join = SettingsUi.Button(
                CalendarEventTraits.JoinTitle(CalendarEventTraits.Classify(ev.JoinUrl)),
                () => _state.Join(ev),
                primary: true,
                automationId: "flash.calendar.join");
            join.HorizontalAlignment = HorizontalAlignment.Stretch;
            buttons.Children.Add(join);
        }
        if (!ev.IsAllDay())
        {
            var note = SettingsUi.Button("Open Meeting Note", () => _state.OpenMeetingNote(ev), automationId: "flash.calendar.meeting-note");
            note.HorizontalAlignment = HorizontalAlignment.Stretch;
            buttons.Children.Add(note);
        }
        return buttons.Children.Count > 0 ? buttons : null;
    }

    private StackPanel Rsvp(CalendarEventRecord ev, (string Tag, FocusState State)? focused)
    {
        var current = ev.Response();
        var options = new[]
        {
            (Answer(CalendarResponse.Accepted), "Accept"),
            (Answer(CalendarResponse.Tentative), "Maybe"),
            (Answer(CalendarResponse.Declined), "Decline"),
        };
        var choices = SettingsUi.Choices(
            "flash.calendar.rsvp",
            options,
            current == CalendarResponse.NeedsAction ? "" : Answer(current),
            picked => _state.Respond(ev, (CalendarResponse)uint.Parse(picked, CultureInfo.InvariantCulture)),
            "flash.calendar.rsvp");
        var radios = choices.Children.OfType<RadioButton>().ToList();
        for (var i = 0; i < radios.Count && i < options.Length; i++)
        {
            Refocus(radios[i], $"rsvp:{options[i].Item1}", focused);
        }
        return choices;
    }

    private static string Answer(CalendarResponse response) => ((uint)response).ToString(CultureInfo.InvariantCulture);

    private StackPanel LinkButtons(CalendarEventRecord ev)
    {
        var row = SettingsUi.Buttons(SettingsUi.Button("Copy Details", () => _state.CopyDetails(ev)));
        if (ev.JoinUrl.Length > 0)
        {
            row.Children.Add(SettingsUi.Button("Copy Link", () => _state.CopyLink(ev)));
        }
        if (CalendarEventTraits.SafeHttps(ev.WebUrl) is not null)
        {
            row.Children.Add(IconButton(Symbol.World, "Open in Browser", () => _state.OpenInBrowser(ev)));
        }
        return row;
    }

    private StackPanel? WriteButtons(CalendarEventRecord ev)
    {
        var row = SettingsUi.Buttons();
        if (ev.CanEdit())
        {
            row.Children.Add(SeriesButton("Edit Event", ev, isWholeSeries => _state.OpenEdit(ev, isWholeSeries)));
        }
        if (ev.CanDelete())
        {
            var title = ev.DeleteRequiresConfirmation() ? "Cancel Meeting" : "Delete Event";
            row.Children.Add(SeriesButton(title, ev, isWholeSeries => ConfirmDelete(ev, isWholeSeries)));
        }
        return row.Children.Count > 0 ? row : null;
    }

    // A series instance asks which events the change is for, as the Mac's This/All menu does.
    private static Button SeriesButton(string title, CalendarEventRecord ev, Action<bool> run)
    {
        if (!ev.IsRecurring())
        {
            return SettingsUi.Button(title, () => run(false));
        }
        var button = SettingsUi.Button($"{title}…", () => { });
        var menu = new MenuFlyout();
        var one = new MenuFlyoutItem { Text = "This Event" };
        one.Click += (_, _) => run(false);
        var all = new MenuFlyoutItem { Text = "All Events" };
        all.Click += (_, _) => run(true);
        menu.Items.Add(one);
        menu.Items.Add(all);
        button.Flyout = menu;
        return button;
    }

    // Cancelling a meeting mails every guest, so the window asks first; the core then skips its own question.
    private void ConfirmDelete(CalendarEventRecord ev, bool isWholeSeries)
    {
        if (!ev.DeleteRequiresConfirmation())
        {
            _state.Delete(ev, isWholeSeries, isConfirmed: false);
            return;
        }
        _ = AskCancelMeeting(ev, isWholeSeries);
    }

    private async Task AskCancelMeeting(CalendarEventRecord ev, bool isWholeSeries)
    {
        if (_isDialogOpen || _root.XamlRoot is null)
        {
            return;
        }
        _isDialogOpen = true;
        try
        {
            var dialog = new ContentDialog
            {
                XamlRoot = _root.XamlRoot,
                RequestedTheme = _root.ActualTheme,
                Title = isWholeSeries ? "Cancel every meeting in this series?" : "Cancel this meeting?",
                Content = "Every guest gets a cancellation email.",
                PrimaryButtonText = "Cancel Meeting",
                CloseButtonText = "Keep Meeting",
                DefaultButton = ContentDialogButton.Close,
            };
            if (await dialog.ShowAsync() == ContentDialogResult.Primary)
            {
                _state.Delete(ev, isWholeSeries, isConfirmed: true);
            }
        }
        finally
        {
            _isDialogOpen = false;
        }
    }
}

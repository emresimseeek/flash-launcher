using System.Globalization;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Calendar;

/// <summary>Day or Week grid.</summary>
public enum CalendarViewMode
{
    /// <summary>One day column.</summary>
    Day,
    /// <summary>The seven days of the anchor's week.</summary>
    Week,
}

/// <summary>The keys the window passes to the state; the app maps its virtual keys onto these.</summary>
public enum CalendarKey
{
    /// <summary>Left arrow: previous day or week.</summary>
    Left,
    /// <summary>Right arrow: next day or week.</summary>
    Right,
    /// <summary>T: today.</summary>
    T,
    /// <summary>D: Day view.</summary>
    D,
    /// <summary>W: Week view.</summary>
    W,
    /// <summary>N: new event.</summary>
    N,
    /// <summary>K: with Ctrl, focus the search.</summary>
    K,
    /// <summary>/: focus the search.</summary>
    Slash,
    /// <summary>Esc: clear the search, leave it, close the form or drop the selection.</summary>
    Escape,
}

/// <summary>The clock, zone and culture the window reads; tests pin them.</summary>
/// <param name="Now">The current instant.</param>
/// <param name="Zone">The local time zone.</param>
/// <param name="Culture">Week start, week numbers and date words.</param>
public sealed record CalendarClock(Func<DateTimeOffset> Now, TimeZoneInfo Zone, CultureInfo Culture);

/// <summary>What the window asks the app to do outside itself.</summary>
/// <param name="OpenUrl">Opens an https link; false when the shell refused it.</param>
/// <param name="CopyText">Copies text for the user, then calls back with the failure line or null.</param>
/// <param name="OpenSettings">Opens the settings window.</param>
/// <param name="OpenMeetingNote">Opens or creates the meeting note of an event.</param>
/// <param name="WriteStarted">Tells the router a write started in the window; true when its answer may be a
/// form page, which replaces any calendar page the launcher shows.</param>
public sealed record CalendarWindowHooks(
    Func<Uri, bool> OpenUrl,
    Action<string, Action<string?>> CopyText,
    Action OpenSettings,
    Action<CalendarEventRecord> OpenMeetingNote,
    Action<bool> WriteStarted);

/// <summary>A block being drawn by a drag: a new slot, or an event's end being moved.</summary>
/// <param name="Day">The day column.</param>
/// <param name="StartMinutes">The block's start on the grid.</param>
/// <param name="EndMinutes">The block's end on the grid.</param>
/// <param name="Event">The event being resized, or null for a new slot.</param>
public sealed record CalendarDragDraft(DateOnly Day, int StartMinutes, int EndMinutes, CalendarEventRecord? Event);

/// <summary>
/// The Calendar window's state (UI thread): what the grid shows, the selection, the search, the second
/// zone, the drag ghost and the status line, and the keys. It holds no timer: it reads the core when the
/// window opens, when the core says the calendar changed, and when the user asks.
/// </summary>
public sealed partial class CalendarWindowState
{
    private readonly ICoreClient _core;
    private CalendarClock _clock;
    private readonly IKeyValueStore _store;
    private readonly CalendarWindowHooks _hooks;
    private readonly HashSet<ulong> _hidden = [];
    private bool _isLoadError;
    private IReadOnlyList<CalendarEventRecord>? _filtered;
    private readonly Dictionary<DateOnly, IReadOnlyList<CalendarPositionedEvent>> _timedByDay = [];
    private HashSet<DateOnly>? _daysWithEvents;

    // A long or broken event would otherwise mark days without end; the mini-month only shows six weeks.
    private const int MaxMarkedDays = 4096;

    /// <summary>A state on <paramref name="core"/>, anchored on today.</summary>
    public CalendarWindowState(ICoreClient core, CalendarClock clock, IKeyValueStore store, CalendarWindowHooks hooks)
    {
        _core = core;
        _clock = clock;
        _store = store;
        _hooks = hooks;
        Form = new CalendarForm(core);
        Anchor = Today;
        DisplayedMonth = CalendarMonth.MonthStart(Anchor);
        SecondaryZoneId = store.Get(CalendarTimeZones.SecondaryZoneKey) ?? "";
    }

    /// <summary>Raised after any change the window draws.</summary>
    public event Action? Changed;

    /// <summary>The open event form.</summary>
    public CalendarForm Form { get; }

    /// <summary>Day or Week.</summary>
    public CalendarViewMode ViewMode { get; private set; } = CalendarViewMode.Week;

    /// <summary>The day the grid is built around.</summary>
    public DateOnly Anchor { get; private set; }

    /// <summary>The first of the month the mini-month shows.</summary>
    public DateOnly DisplayedMonth { get; private set; }

    /// <summary>The search text that filters the events.</summary>
    public string SearchText { get; private set; } = "";

    /// <summary>Whether the search field has the keyboard.</summary>
    public bool IsSearchFocused { get; private set; }

    /// <summary>The second zone's IANA id, or empty for one zone.</summary>
    public string SecondaryZoneId { get; private set; }

    /// <summary>The connected accounts.</summary>
    public IReadOnlyList<CalendarAccountRecord> Accounts { get; private set; } = Array.Empty<CalendarAccountRecord>();

    /// <summary>The calendars of every account.</summary>
    public IReadOnlyList<CalendarRecord> Calendars { get; private set; } = Array.Empty<CalendarRecord>();

    /// <summary>The cached events.</summary>
    public IReadOnlyList<CalendarEventRecord> Events { get; private set; } = Array.Empty<CalendarEventRecord>();

    /// <summary>The selected event's key, or null.</summary>
    public string? SelectedKey { get; private set; }

    /// <summary>The block a drag is drawing, or null.</summary>
    public CalendarDragDraft? Draft { get; private set; }

    /// <summary>The status line, or null.</summary>
    public string? StatusMessage { get; private set; }

    /// <summary>The local zone.</summary>
    public TimeZoneInfo Zone => _clock.Zone;

    /// <summary>The culture dates are written in.</summary>
    public CultureInfo Culture => _clock.Culture;

    /// <summary>The current instant.</summary>
    public DateTimeOffset Now => _clock.Now();

    /// <summary>Today in the local zone.</summary>
    public DateOnly Today => CalendarTime.DayOf(_clock.Now(), _clock.Zone);

    private DayOfWeek FirstDay => _clock.Culture.DateTimeFormat.FirstDayOfWeek;

    /// <summary>The day columns shown.</summary>
    public IReadOnlyList<DateOnly> VisibleDays => CalendarMonth.VisibleDays(Anchor, ViewMode == CalendarViewMode.Week, FirstDay);

    /// <summary>The toolbar's month and year.</summary>
    public string HeaderTitle => CalendarMonth.MonthTitle(VisibleDays[0], _clock.Culture);

    /// <summary>The week number badge in Week view (<c>W50</c>), or null in Day view.</summary>
    public string? WeekBadge => ViewMode == CalendarViewMode.Week
        ? string.Create(CultureInfo.InvariantCulture, $"W{CalendarMonth.WeekOfYear(Anchor, _clock.Culture)}")
        : null;

    /// <summary>The second zone's preset, or null for one zone.</summary>
    public CalendarZonePreset? SecondaryPreset => CalendarTimeZones.Preset(SecondaryZoneId);

    /// <summary>The second zone, or null for one zone.</summary>
    public TimeZoneInfo? SecondaryZone => SecondaryPreset is { } preset ? CalendarTimeZones.Resolve(preset) : null;

    /// <summary>The local zone's gutter label, read on the first visible day as the hour labels are.</summary>
    public string LocalZoneCode => CalendarTime.OffsetCode(_clock.Zone, CalendarTime.StartOfDay(VisibleDays[0], _clock.Zone));

    /// <summary>The selected event, while the cache still holds it.</summary>
    public CalendarEventRecord? SelectedEvent => SelectedKey is { } key ? Events.FirstOrDefault(e => e.ItemKey == key) : null;

    /// <summary>Whether a calendar's events are shown (the sidebar's check box).</summary>
    public bool IsCalendarShown(ulong calendarId) => !_hidden.Contains(calendarId);

    /// <summary>Counts every change to what the filtered events are or where they are drawn, so the window
    /// rebuilds the grid and the mini-month only when it moves.</summary>
    public int FilterVersion { get; private set; }

    /// <summary>The events left after the sidebar's check boxes and the search.</summary>
    public IReadOnlyList<CalendarEventRecord> FilteredEvents => _filtered ??= Filter();

    private List<CalendarEventRecord> Filter()
    {
        var query = SearchText.Trim();
        return Events.Where(ev => !_hidden.Contains(ev.CalendarId)
            && (query.Length == 0
                || ev.Title.Contains(query, StringComparison.CurrentCultureIgnoreCase)
                || ev.Location.Contains(query, StringComparison.CurrentCultureIgnoreCase)
                || ev.Notes.Contains(query, StringComparison.CurrentCultureIgnoreCase)
                || ev.CalendarName.Contains(query, StringComparison.CurrentCultureIgnoreCase))).ToList();
    }

    private void FilterChanged()
    {
        _filtered = null;
        _timedByDay.Clear();
        _daysWithEvents = null;
        FilterVersion++;
    }

    /// <summary>The timed blocks of a day column.</summary>
    public IReadOnlyList<CalendarPositionedEvent> TimedEvents(DateOnly day)
    {
        if (!_timedByDay.TryGetValue(day, out var placed))
        {
            placed = CalendarLayout.TimedEvents(FilteredEvents, day, _clock.Zone);
            _timedByDay[day] = placed;
        }
        return placed;
    }

    /// <summary>The all-day pills of a day column.</summary>
    public IReadOnlyList<CalendarEventRecord> AllDayEvents(DateOnly day) => CalendarLayout.AllDayEvents(FilteredEvents, CalendarTime.Ymd(day));

    /// <summary>Whether a day has any event, for the mini-month's dot. The days are found once per filter
    /// change, not once per cell.</summary>
    public bool HasEvents(DateOnly day) => (_daysWithEvents ??= DaysWithEvents()).Contains(day);

    private HashSet<DateOnly> DaysWithEvents()
    {
        var days = new HashSet<DateOnly>();
        foreach (var ev in FilteredEvents)
        {
            if (ev.IsAllDay())
            {
                AddAllDayDays(ev, days);
                continue;
            }
            var first = CalendarTime.DayOf(ev.StartSeconds, _clock.Zone);
            // An event ending exactly at midnight does not reach the next day.
            var last = CalendarTime.DayOf(Math.Max(ev.StartSeconds, ev.EndSeconds - 1), _clock.Zone);
            for (var day = first; day <= last && days.Count < MaxMarkedDays; day = day.AddDays(1))
            {
                days.Add(day);
            }
        }
        return days;
    }

    private static void AddAllDayDays(CalendarEventRecord ev, HashSet<DateOnly> days)
    {
        if (!DateOnly.TryParseExact(ev.StartDate, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var start))
        {
            return;
        }
        var end = DateOnly.TryParseExact(ev.EndDate, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var parsed) && parsed > start
            ? parsed
            : start.AddDays(1);
        for (var day = start; day < end && days.Count < MaxMarkedDays; day = day.AddDays(1))
        {
            days.Add(day);
        }
    }

    /// <summary>Whether <paramref name="day"/> is today.</summary>
    public bool IsToday(DateOnly day) => day == Today;

    /// <summary>Minutes from the start of today to now when <paramref name="day"/> is today, else null.</summary>
    public double? NowMinutes(DateOnly day) => IsToday(day) ? CalendarTime.MinutesInto(day, _clock.Now(), _clock.Zone) : null;

    /// <summary>Whether a mini-month row is the week the grid shows.</summary>
    public bool IsActiveWeek(DateOnly rowStart) =>
        ViewMode == CalendarViewMode.Week && CalendarMonth.WeekStart(Anchor, FirstDay) == rowStart;

    /// <summary>The mini-month's 42 days.</summary>
    public IReadOnlyList<CalendarMonthCell> MonthCells => CalendarMonth.Cells(DisplayedMonth, FirstDay);

    /// <summary>The mini-month's title.</summary>
    public string MonthTitle => CalendarMonth.MonthTitle(DisplayedMonth, _clock.Culture);

    /// <summary>Reads accounts, calendars and events from the core's RAM. A write's fresh status line stays;
    /// only an earlier load error is cleared.</summary>
    public void Reload()
    {
        try
        {
            Accounts = _core.CalendarAccounts();
            Calendars = _core.CalendarList();
            Events = _core.CalendarEvents();
            FilterChanged();
            DropPendingForMissingEvent();
            if (_isLoadError)
            {
                StatusMessage = null;
                _isLoadError = false;
            }
        }
        catch (FlashException e)
        {
            AppLog.Info($"calendar not read kind={e.Kind}");
            StatusMessage = "Calendar data is unavailable.";
            _isLoadError = true;
        }
        Notify();
    }

    /// <summary>Queues a sync on the core's worker; the result arrives as a calendar change.</summary>
    public void RequestRefresh()
    {
        try
        {
            _core.CalendarRefresh();
            StatusMessage = null;
        }
        catch (FlashException e)
        {
            AppLog.Info($"calendar refresh refused kind={e.Kind}");
            StatusMessage = "Could not refresh calendars.";
        }
        Notify();
    }

    /// <summary>Moves to an event's day and selects it, for the tray and launcher rows.</summary>
    public void FocusEvent(string itemKey)
    {
        if (itemKey.Length == 0 || Events.FirstOrDefault(e => e.ItemKey == itemKey) is not { } ev)
        {
            return;
        }
        var day = ev.IsAllDay() && DateOnly.TryParseExact(ev.StartDate, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var allDay)
            ? allDay
            : CalendarTime.DayOf(ev.StartSeconds, _clock.Zone);
        SelectDay(day);
        SelectedKey = ev.ItemKey;
        Notify();
    }

    /// <summary>Selects an event for the inspector.</summary>
    public void Select(string itemKey)
    {
        SelectedKey = itemKey;
        Notify();
    }

    /// <summary>Drops the selection.</summary>
    public void ClearSelection()
    {
        SelectedKey = null;
        Notify();
    }

    /// <summary>Goes one day or one week back.</summary>
    public void Previous() => MoveAnchor(ViewMode == CalendarViewMode.Day ? -1 : -CalendarMonth.DaysPerWeek);

    /// <summary>Goes one day or one week on.</summary>
    public void Next() => MoveAnchor(ViewMode == CalendarViewMode.Day ? 1 : CalendarMonth.DaysPerWeek);

    /// <summary>Goes to today.</summary>
    public void GoToToday() => SelectDay(Today);

    private void MoveAnchor(int days) => SelectDay(Anchor.AddDays(days));

    /// <summary>Anchors the grid on a day and turns the mini-month to it.</summary>
    public void SelectDay(DateOnly day)
    {
        Anchor = day;
        DisplayedMonth = CalendarMonth.MonthStart(day);
        Notify();
    }

    /// <summary>Turns the mini-month without moving the grid.</summary>
    public void ShiftMonth(int months)
    {
        DisplayedMonth = DisplayedMonth.AddMonths(months);
        Notify();
    }

    /// <summary>Switches Day and Week.</summary>
    public void SetViewMode(CalendarViewMode mode)
    {
        ViewMode = mode;
        Notify();
    }

    /// <summary>Shows or hides one calendar's events here (the account's own visibility is a setting).</summary>
    public void ToggleCalendar(ulong calendarId)
    {
        if (!_hidden.Remove(calendarId))
        {
            _hidden.Add(calendarId);
        }
        FilterChanged();
        Notify();
    }

    /// <summary>Changes the search text.</summary>
    public void SetSearchText(string text)
    {
        if (SearchText == text)
        {
            return;
        }
        SearchText = text;
        FilterChanged();
        Notify();
    }

    /// <summary>Records whether the search field has the keyboard.</summary>
    public void SetSearchFocused(bool isFocused)
    {
        if (IsSearchFocused == isFocused)
        {
            return;
        }
        IsSearchFocused = isFocused;
        Notify();
    }

    /// <summary>Picks the second zone (empty for one zone) and remembers it.</summary>
    public void SetSecondaryZone(string id)
    {
        SecondaryZoneId = CalendarTimeZones.Preset(id) is null ? "" : id;
        _store.Set(CalendarTimeZones.SecondaryZoneKey, SecondaryZoneId);
        Notify();
    }

    /// <summary>Shows or clears the drag ghost.</summary>
    public void SetDraft(CalendarDragDraft? draft)
    {
        if (Draft == draft)
        {
            return;
        }
        Draft = draft;
        Notify();
    }

    /// <summary>Reads the zone and culture again (the user may have changed them while the window was
    /// open); the grid redraws only when one of them changed.</summary>
    public void SetLocale(TimeZoneInfo zone, CultureInfo culture)
    {
        var was = _clock.Culture.DateTimeFormat;
        if (zone.Id == _clock.Zone.Id && zone.HasSameRules(_clock.Zone) && culture.Name == _clock.Culture.Name
            && culture.DateTimeFormat.FirstDayOfWeek == was.FirstDayOfWeek
            && culture.DateTimeFormat.CalendarWeekRule == was.CalendarWeekRule
            && culture.DateTimeFormat.ShortTimePattern == was.ShortTimePattern)
        {
            return;
        }
        _clock = _clock with { Zone = zone, Culture = culture };
        FilterChanged();
        Notify();
    }

    /// <summary>Clears the status line.</summary>
    public void ClearStatus()
    {
        StatusMessage = null;
        _isLoadError = false;
        Notify();
    }

    /// <summary>Handles a key the window did not give a control. Plain letters are shortcuts only while no
    /// text field has the keyboard and no form is open, so typing a title never changes the view.</summary>
    /// <param name="key">The key.</param>
    /// <param name="hasCtrl">Whether Ctrl is down.</param>
    /// <param name="isTyping">Whether a text field other than the search has the keyboard.</param>
    /// <returns>Whether the key was used.</returns>
    public bool HandleKey(CalendarKey key, bool hasCtrl, bool isTyping)
    {
        if (hasCtrl)
        {
            return HandleCtrlKey(key);
        }
        if (Form.IsOpen)
        {
            if (key != CalendarKey.Escape)
            {
                return false;
            }
            DismissForm();
            return true;
        }
        if (IsSearchFocused)
        {
            return key == CalendarKey.Escape && EscapeSearch();
        }
        return !isTyping && HandlePlainKey(key);
    }

    private bool HandleCtrlKey(CalendarKey key)
    {
        switch (key)
        {
            case CalendarKey.K when !Form.IsOpen:
                SetSearchFocused(true);
                return true;
            case CalendarKey.N when !Form.IsOpen:
                OpenCreate();
                return true;
            default:
                return false;
        }
    }

    private bool EscapeSearch()
    {
        if (SearchText.Length > 0)
        {
            SetSearchText("");
        }
        else
        {
            SetSearchFocused(false);
        }
        return true;
    }

    private bool HandlePlainKey(CalendarKey key)
    {
        switch (key)
        {
            case CalendarKey.Left:
                Previous();
                return true;
            case CalendarKey.Right:
                Next();
                return true;
            case CalendarKey.T:
                GoToToday();
                return true;
            case CalendarKey.D:
                SetViewMode(CalendarViewMode.Day);
                return true;
            case CalendarKey.W:
                SetViewMode(CalendarViewMode.Week);
                return true;
            case CalendarKey.N:
                OpenCreate();
                return true;
            case CalendarKey.Slash:
                SetSearchFocused(true);
                return true;
            case CalendarKey.Escape when SearchText.Length > 0:
                SetSearchText("");
                return true;
            case CalendarKey.Escape when SelectedKey is not null:
                ClearSelection();
                return true;
            default:
                return false;
        }
    }

    private void Notify() => Changed?.Invoke();
}

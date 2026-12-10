using System.Globalization;
using Flash.Core;
using Flash.Kit.Calendar;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>The Calendar window's state on a fake core: keys, navigation, filters, the second zone, the
/// core-owned event form and every write.</summary>
public sealed class CalendarWindowStateTests
{
    private static readonly DateOnly _today = new(2026, 12, 10);
    private static readonly DateTimeOffset _nine = new(2026, 12, 10, 9, 0, 0, TimeSpan.Zero);

    private readonly FakeCore _core = new();
    private readonly MemoryStore _store = new();
    private readonly List<string> _hooked = [];
    private string? _copyFailure;

    private CalendarWindowState NewState()
    {
        var clock = new CalendarClock(() => _nine, TimeZoneInfo.Utc, CultureInfo.GetCultureInfo("en-US"));
        var hooks = new CalendarWindowHooks(
            url =>
            {
                _hooked.Add($"open {url}");
                return true;
            },
            (text, done) =>
            {
                _hooked.Add($"copy {text}");
                done(_copyFailure);
            },
            () => _hooked.Add("settings"),
            ev => _hooked.Add($"note {ev.ItemKey}"),
            isForm => _hooked.Add(isForm ? "write form" : "write"));
        return new CalendarWindowState(_core, clock, _store, hooks);
    }

    private static CalendarEventRecord Ev(string key, DateTimeOffset start, int minutes, CalendarEventFlags flags = CalendarEventFlags.None) =>
        CalendarCraftTests.Ev(key, start, minutes, flags);

    private static IReadOnlyList<FormRecord> CreateForm() =>
    [
        new(1, 0, 0, 0, 0, "", "New Event", "", ""),
        new(2, 0, 0, 0, 0, "", "Create Event", "", ""),
        new(3, (uint)CalendarFieldKind.Text, 0, 1, 0, "title", "Title", "", "Event title"),
        new(3, (uint)CalendarFieldKind.Date, 2, 2, 0, "start", "Starts", "2026-12-10T10:00:00Z", ""),
        new(3, (uint)CalendarFieldKind.Date, 2, 3, 0, "end", "Ends", "2026-12-10T10:30:00Z", ""),
        new(3, (uint)CalendarFieldKind.Toggle, 8, 4, 0, "all_day", "All day", "", ""),
        new(3, (uint)CalendarFieldKind.Choice, 0, 5, 0, "calendar", "Calendar", "c1", ""),
        new(4, 0, 0, 5, 0, "c1", "Work", "", ""),
        new(4, 0, 0, 5, 0, "c2", "Home", "", ""),
        new(3, (uint)CalendarFieldKind.Description, 0, 6, 0, "info", "About", "Saved to Work", ""),
        new(3, (uint)CalendarFieldKind.Recipients, 0, 7, 0, "attendees", "Guests", "", ""),
        new(3, 99, 0, 8, 0, "future", "Unknown kind", "", ""),
    ];

    [Fact]
    public void FormReadsFieldsOptionsAndDefaults()
    {
        _core.FormPages[1] = CreateForm();
        var form = new CalendarForm(_core);
        Assert.True(form.Open(1));
        Assert.Equal(("New Event", "Create Event"), (form.Title, form.SubmitTitle));
        Assert.Equal(["title", "start", "end", "all_day", "calendar", "info", "attendees"], form.Fields.Select(f => f.Id));
        Assert.True(form.Fields[1].HasTime);
        Assert.Equal([("c1", "Work"), ("c2", "Home")], form.Fields[4].Options);
        Assert.Equal("1", form.Value("all_day"));
        Assert.Equal("c1", form.Value("calendar"));

        form.Set("title", "Planning");
        form.Set("nobody", "x");
        form.ApplyTimes(_nine, _nine.AddMinutes(45), TimeZoneInfo.Utc);
        var sent = form.Encoded();
        Assert.False(sent.ContainsKey("info"));
        Assert.False(sent.ContainsKey("nobody"));
        Assert.Equal("Planning", sent["title"]);
        Assert.Equal("2026-12-10T09:00:00Z", sent["start"]);
        Assert.Equal("2026-12-10T09:45:00Z", sent["end"]);
        Assert.Equal("0", sent["all_day"]);

        form.Submit();
        Assert.Equal((CalendarForm.Owner, 1U), (_core.Submitted[^1].Plugin, _core.Submitted[^1].PageNo));
        form.Close();
        Assert.False(form.IsOpen);
        Assert.Equal((CalendarForm.Owner, 1U), _core.ClosedPages[^1]);
    }

    [Fact]
    public void FormStateCarriesErrorsSuggestionsAndSubmitting()
    {
        _core.FormPages[1] = CreateForm();
        var form = new CalendarForm(_core);
        Assert.True(form.Open(1));
        form.ApplyState(
        [
            new(1, 1, "Title is required", ""),
            new(1, uint.MaxValue, "Could not save", ""),
            new(2, 7, "Ana Lima", "ana@example.com"),
            new(3, uint.MaxValue, "", ""),
        ]);
        Assert.Equal("Title is required", form.Error(1));
        Assert.Null(form.Error(2));
        Assert.Equal("Could not save", form.FormError);
        Assert.Equal([("Ana Lima", "ana@example.com")], form.Suggestions(7));
        Assert.True(form.IsSubmitting);

        form.ApplyState([]);
        Assert.Null(form.FormError);
        Assert.False(form.IsSubmitting);
        Assert.Empty(form.Suggestions(7));

        _core.FailNext = true;
        form.Submit();
        Assert.Equal("refused", form.FormError);
    }

    [Fact]
    public void FormRefusesPagesItCannotShow()
    {
        _core.PageStack.Add(PageKind.List);
        var form = new CalendarForm(_core);
        Assert.False(form.Open(1));
        _core.FailingPages.Add(2);
        Assert.False(form.Open(2));
        Assert.False(form.IsOpen);
    }

    [Fact]
    public void LettersAreShortcutsOnlyWhileNothingIsTyped()
    {
        var state = NewState();
        Assert.Equal(CalendarViewMode.Week, state.ViewMode);
        Assert.False(state.HandleKey(CalendarKey.D, hasCtrl: false, isTyping: true));
        Assert.Equal(CalendarViewMode.Week, state.ViewMode);

        Assert.True(state.HandleKey(CalendarKey.D, hasCtrl: false, isTyping: false));
        Assert.True(state.HandleKey(CalendarKey.Right, hasCtrl: false, isTyping: false));
        Assert.Equal(_today.AddDays(1), state.Anchor);
        Assert.True(state.HandleKey(CalendarKey.W, hasCtrl: false, isTyping: false));
        Assert.True(state.HandleKey(CalendarKey.Left, hasCtrl: false, isTyping: false));
        Assert.Equal(_today.AddDays(-6), state.Anchor);
        Assert.True(state.HandleKey(CalendarKey.T, hasCtrl: false, isTyping: false));
        Assert.Equal(_today, state.Anchor);
        Assert.False(state.HandleKey(CalendarKey.K, hasCtrl: false, isTyping: false));
    }

    [Fact]
    public void EscapeClearsTheSearchThenLeavesItThenDropsTheSelection()
    {
        var state = NewState();
        Assert.True(state.HandleKey(CalendarKey.Slash, hasCtrl: false, isTyping: false));
        Assert.True(state.IsSearchFocused);
        // Letters typed into the search never switch the view.
        Assert.False(state.HandleKey(CalendarKey.D, hasCtrl: false, isTyping: false));
        state.SetSearchText("sync");
        Assert.True(state.HandleKey(CalendarKey.Escape, hasCtrl: false, isTyping: false));
        Assert.Equal(("", true), (state.SearchText, state.IsSearchFocused));
        Assert.True(state.HandleKey(CalendarKey.Escape, hasCtrl: false, isTyping: false));
        Assert.False(state.IsSearchFocused);

        state.Select("a");
        Assert.True(state.HandleKey(CalendarKey.Escape, hasCtrl: false, isTyping: false));
        Assert.Null(state.SelectedKey);
        Assert.False(state.HandleKey(CalendarKey.Escape, hasCtrl: false, isTyping: false));

        Assert.True(state.HandleKey(CalendarKey.K, hasCtrl: true, isTyping: true));
        Assert.True(state.IsSearchFocused);
    }

    [Fact]
    public void NewEventKeysOpenTheCoresFormAndEscapeClosesIt()
    {
        var state = NewState();
        Assert.True(state.HandleKey(CalendarKey.N, hasCtrl: false, isTyping: false));
        Assert.True(state.HandleKey(CalendarKey.N, hasCtrl: true, isTyping: false));
        Assert.Equal([("", "create"), ("", "create")], _core.CalendarActions);

        _core.FormPages[3] = CreateForm();
        state.ShowForm(3);
        Assert.True(state.Form.IsOpen);
        Assert.False(state.HandleKey(CalendarKey.D, hasCtrl: false, isTyping: false));
        Assert.False(state.HandleKey(CalendarKey.N, hasCtrl: true, isTyping: false));
        Assert.Equal(2, _core.CalendarActions.Count);
        Assert.True(state.HandleKey(CalendarKey.Escape, hasCtrl: false, isTyping: true));
        Assert.False(state.Form.IsOpen);
        Assert.Equal((CalendarForm.Owner, 3U), _core.ClosedPages[^1]);
    }

    [Fact]
    public void HeaderMiniMonthAndNowFollowTheAnchor()
    {
        var state = NewState();
        Assert.Equal("December 2026", state.HeaderTitle);
        Assert.Equal("W50", state.WeekBadge);
        Assert.Equal(new DateOnly(2026, 12, 6), state.VisibleDays[0]);
        Assert.True(state.IsActiveWeek(new DateOnly(2026, 12, 6)));
        Assert.False(state.IsActiveWeek(new DateOnly(2026, 12, 13)));
        Assert.Equal(540d, state.NowMinutes(_today));
        Assert.Null(state.NowMinutes(_today.AddDays(1)));
        Assert.Equal("UTC", state.LocalZoneCode);

        state.ShiftMonth(1);
        Assert.Equal(new DateOnly(2027, 1, 1), state.DisplayedMonth);
        Assert.Equal(_today, state.Anchor);
        Assert.Equal("January 2027", state.MonthTitle);
        state.SelectDay(new DateOnly(2026, 11, 3));
        Assert.Equal(new DateOnly(2026, 11, 1), state.DisplayedMonth);

        state.SetViewMode(CalendarViewMode.Day);
        Assert.Null(state.WeekBadge);
        Assert.False(state.IsActiveWeek(new DateOnly(2026, 11, 1)));
        Assert.Equal([new DateOnly(2026, 11, 3)], state.VisibleDays);
    }

    [Fact]
    public void CheckBoxesAndSearchFilterTheGrid()
    {
        _core.CalendarEventList.Add(Ev("standup", _nine, 30));
        _core.CalendarEventList.Add(Ev("lunch", _nine.AddHours(3), 60) with { Title = "Lunch", Location = "Cafe Roma", CalendarId = 20 });
        _core.CalendarEventList.Add(CalendarCraftTests.AllDay("trip", "2026-12-10", "2026-12-11"));
        var state = NewState();
        state.Reload();
        Assert.Equal(["standup", "lunch"], state.TimedEvents(_today).Select(p => p.Event.ItemKey));
        Assert.True(state.HasEvents(_today));
        Assert.False(state.HasEvents(_today.AddDays(2)));

        state.SetSearchText("roma");
        Assert.Equal(["lunch"], state.FilteredEvents.Select(e => e.ItemKey));
        state.SetSearchText("");
        state.ToggleCalendar(20);
        Assert.False(state.IsCalendarShown(20));
        Assert.Equal(["standup"], state.TimedEvents(_today).Select(p => p.Event.ItemKey));
        Assert.Equal(["trip"], state.AllDayEvents(_today).Select(e => e.ItemKey));
        state.ToggleCalendar(20);
        Assert.True(state.IsCalendarShown(20));
    }

    [Fact]
    public void FocusEventMovesToItsDayAndSelectsIt()
    {
        _core.CalendarEventList.Add(Ev("next-week", _nine.AddDays(9), 30));
        _core.CalendarEventList.Add(CalendarCraftTests.AllDay("holiday", "2027-01-01", "2027-01-02"));
        var state = NewState();
        state.Reload();
        state.FocusEvent("next-week");
        Assert.Equal((_today.AddDays(9), "next-week"), (state.Anchor, state.SelectedKey));
        Assert.Equal("next-week", state.SelectedEvent?.ItemKey);
        state.FocusEvent("holiday");
        Assert.Equal(new DateOnly(2027, 1, 1), state.Anchor);
        state.FocusEvent("gone");
        Assert.Equal("holiday", state.SelectedKey);
    }

    [Fact]
    public void SecondZoneIsRememberedAndUnknownIdsMeanOneZone()
    {
        var state = NewState();
        Assert.Null(state.SecondaryZone);
        state.SetSecondaryZone("Europe/Istanbul");
        Assert.Equal("IST", state.SecondaryPreset?.ShortCode);
        Assert.Equal(TimeSpan.FromHours(3), state.SecondaryZone?.GetUtcOffset(_nine));
        Assert.Equal("Europe/Istanbul", NewState().SecondaryZoneId);
        state.SetSecondaryZone("Mars/Olympus");
        Assert.Equal("", NewState().SecondaryZoneId);
        Assert.Equal(8, CalendarTimeZones.Presets.Count);
        Assert.All(CalendarTimeZones.Presets, p => Assert.NotNull(CalendarTimeZones.Resolve(p)));
    }

    [Fact]
    public void LoadAndRefreshFailuresShowAStatusLine()
    {
        var state = NewState();
        _core.FailNext = true;
        state.Reload();
        Assert.Equal("Calendar data is unavailable.", state.StatusMessage);
        state.Reload();
        Assert.Null(state.StatusMessage);

        state.ShowMessage("Event saved");
        state.Reload();
        Assert.Equal("Event saved", state.StatusMessage);

        state.RequestRefresh();
        Assert.Contains("calendar refresh", _core.Calls);
        Assert.Null(state.StatusMessage);
        _core.FailNext = true;
        state.RequestRefresh();
        Assert.Equal("Could not refresh calendars.", state.StatusMessage);
        state.ClearStatus();
        Assert.Null(state.StatusMessage);
    }

    [Fact]
    public void WritesGoThroughTheCoresEventAction()
    {
        var series = Ev("weekly", _nine, 30, CalendarEventFlags.Recurring);
        var state = NewState();
        state.Select("weekly");
        state.OpenEdit(series, isWholeSeries: true);
        Assert.Null(state.SelectedKey);
        state.OpenEdit(series, isWholeSeries: false);
        state.Delete(series, isWholeSeries: false, isConfirmed: true);
        state.Delete(series, isWholeSeries: true, isConfirmed: false);
        state.Respond(series, CalendarResponse.Tentative);
        state.Respond(series, CalendarResponse.NeedsAction);
        Assert.Equal(
            [("weekly", "edit-all"), ("weekly", "edit"), ("weekly", "delete-confirmed"), ("weekly", "delete-all"), ("weekly", "tentative")],
            _core.CalendarActions);
        Assert.Equal(["write form", "write form", "write", "write form", "write"], _hooked);

        _core.FailNext = true;
        state.Respond(series, CalendarResponse.Accepted);
        Assert.Equal("Could not update invitation response.", state.StatusMessage);
        _core.FailNext = true;
        state.Delete(series, isWholeSeries: false, isConfirmed: false);
        Assert.Equal("Could not delete this event.", state.StatusMessage);
    }

    [Fact]
    public void DraggedSlotFillsTheNewForm()
    {
        var state = NewState();
        state.OpenCreate(_nine.AddHours(2), _nine.AddHours(3));
        Assert.Equal(("", "create"), _core.CalendarActions[^1]);
        _core.FormPages[3] = CreateForm();
        state.ShowForm(3);
        Assert.Equal("2026-12-10T11:00:00Z", state.Form.Value("start"));
        Assert.Equal("2026-12-10T12:00:00Z", state.Form.Value("end"));
        Assert.Equal("0", state.Form.Value("all_day"));
        Assert.Empty(_core.Submitted);

        // A refused create leaves no slot behind for the next form.
        state.DismissForm();
        _core.FailNext = true;
        state.OpenCreate(_nine.AddHours(5), _nine.AddHours(6));
        Assert.Equal("Connect a writable calendar first.", state.StatusMessage);
        state.ShowForm(3);
        Assert.Equal("2026-12-10T10:00:00Z", state.Form.Value("start"));

        state.ShowForm(0);
        Assert.False(state.Form.IsOpen);
    }

    [Fact]
    public void ResizeSavesASingleEventAtOnceButAsksForASeries()
    {
        var state = NewState();
        _core.FormPages[4] = CreateForm();
        state.Resize(Ev("one", _nine, 30), _nine.AddMinutes(90));
        Assert.Equal(("one", "edit"), _core.CalendarActions[^1]);
        state.ShowForm(4);
        Assert.Equal("2026-12-10T10:30:00Z", _core.Submitted.Single().Values["end"]);

        state.DismissForm();
        state.Resize(Ev("weekly", _nine, 30, CalendarEventFlags.Recurring), _nine.AddMinutes(60));
        state.ShowForm(4);
        Assert.Single(_core.Submitted);
        Assert.Equal("2026-12-10T10:00:00Z", state.Form.Value("end"));

        var before = _core.CalendarActions.Count;
        state.Resize(Ev("busy", _nine, 30, CalendarEventFlags.ReadOnly), _nine.AddMinutes(60));
        state.Resize(Ev("early", _nine, 30), _nine.AddMinutes(-15));
        Assert.Equal(before, _core.CalendarActions.Count);
    }

    [Fact]
    public void FormStateIsReadOnlyForTheOpenPage()
    {
        var state = NewState();
        _core.FormPages[3] = CreateForm();
        state.ShowForm(3);
        _core.FormState.Add(new PageStateRecord(1, 1, "Title is required", ""));
        state.FormStateChanged(9);
        Assert.Null(state.Form.Error(1));
        state.FormStateChanged(3);
        Assert.Equal("Title is required", state.Form.Error(1));

        state.SetFormValue("title", "Review");
        state.SubmitForm();
        Assert.Equal("Review", _core.Submitted[^1].Values["title"]);
        state.ClearDisplayedForm();
        Assert.False(state.Form.IsOpen);
        Assert.DoesNotContain((CalendarForm.Owner, 3U), _core.ClosedPages);
    }

    [Fact]
    public void LinksOpenOnlyOverHttpsAndCopiesGoToTheClipboard()
    {
        var state = NewState();
        var ev = Ev("a", _nine, 30) with { JoinUrl = "https://meet.google.com/x", WebUrl = "http://calendar.example.com/e" };
        Assert.True(state.Join(ev));
        Assert.False(state.OpenInBrowser(ev));
        state.CopyLink(ev);
        state.CopyLink(ev with { JoinUrl = "" });
        state.OpenMeetingNote(ev);
        state.OpenSettings();
        Assert.Equal(["open https://meet.google.com/x", "copy https://meet.google.com/x", "note a", "settings"], _hooked);
        state.CopyDetails(ev);
        Assert.StartsWith("copy Standup\nThu, Dec 10 · 09:00 – 09:30 · 30m", _hooked[^1], StringComparison.Ordinal);

        // A link the window may not open, or a copy the clipboard refused, says so instead of doing nothing.
        Assert.Equal("Could not open the event in the browser.", state.StatusMessage);
        _copyFailure = "Clipboard busy";
        state.CopyLink(ev);
        Assert.Equal("Clipboard busy", state.StatusMessage);
    }

    [Fact]
    public void MeetingNoteIsSavedOncePerMeetingAndDay()
    {
        var note = CalendarText.MeetingNote(Ev("a", _nine, 30), TimeZoneInfo.Utc, CultureInfo.GetCultureInfo("en-US"));
        Assert.True(CalendarMeetingNotes.Ensure(_core, note));
        Assert.False(CalendarMeetingNotes.Ensure(_core, note));
        Assert.Equal(["Standup (2026-12-10)"], _core.Notes.Select(n => n.Title));
        _core.FailNext = true;
        Assert.Throws<FlashException>(() => CalendarMeetingNotes.Ensure(_core, note with { Title = "Other (2026-12-10)" }));
    }

    [Fact]
    public void ResizedTimesNeverReachAnotherEventsForm()
    {
        var state = NewState();
        _core.FormPages[4] = CreateForm();
        state.Resize(Ev("one", _nine, 30), _nine.AddMinutes(90));
        // The launcher took the page over before the window showed it.
        state.ClearDisplayedForm();
        state.OpenEdit(Ev("other", _nine.AddHours(2), 30), isWholeSeries: false);
        state.ShowForm(4);
        Assert.Empty(_core.Submitted);
        Assert.Equal("2026-12-10T10:00:00Z", state.Form.Value("start"));
        state.DismissForm();

        // A message instead of a form, a respond, or a form the window could not open drop them too.
        state.Resize(Ev("one", _nine, 30), _nine.AddMinutes(90));
        state.ShowMessage("Event updated");
        state.ShowForm(4);
        Assert.Empty(_core.Submitted);
        state.DismissForm();
        // The launcher showed the answer; a page that later comes here is another write's.
        state.Resize(Ev("one", _nine, 30), _nine.AddMinutes(90));
        state.AnswerShownElsewhere();
        state.ShowForm(4);
        Assert.Empty(_core.Submitted);
        state.DismissForm();
        state.Resize(Ev("one", _nine, 30), _nine.AddMinutes(90));
        state.Respond(Ev("invite", _nine, 30, CalendarEventFlags.Invitation), CalendarResponse.Accepted);
        state.ShowForm(4);
        Assert.Empty(_core.Submitted);
        state.DismissForm();
        state.Resize(Ev("one", _nine, 30), _nine.AddMinutes(90));
        _core.FailingPages.Add(7);
        _core.FormPages[7] = CreateForm();
        state.ShowForm(7);
        _core.FailingPages.Clear();
        state.ShowForm(7);
        Assert.Empty(_core.Submitted);
        state.DismissForm();

        // A calendar change that removed the resized event drops its times.
        _core.CalendarEventList.Add(Ev("kept", _nine, 30));
        state.Reload();
        state.Resize(Ev("gone", _nine, 30), _nine.AddMinutes(90));
        state.Reload();
        state.ShowForm(4);
        Assert.Empty(_core.Submitted);
        state.DismissForm();
        state.Resize(Ev("kept", _nine, 30), _nine.AddMinutes(90));
        state.Reload();
        state.ShowForm(4);
        Assert.Equal("2026-12-10T10:30:00Z", _core.Submitted.Single().Values["end"]);
    }

    [Fact]
    public void NoWriteReplacesAnOpenForm()
    {
        var state = NewState();
        _core.FormPages[3] = CreateForm();
        state.OpenEdit(Ev("a", _nine, 30), isWholeSeries: false);
        state.ShowForm(3);
        state.SetFormValue("title", "Half typed");
        var before = _core.CalendarActions.Count;

        state.OpenCreate();
        state.OpenCreate(_nine, _nine.AddHours(1));
        state.OpenEdit(Ev("b", _nine, 30), isWholeSeries: true);
        state.Delete(Ev("b", _nine, 30), isWholeSeries: false, isConfirmed: true);
        state.Respond(Ev("c", _nine, 30, CalendarEventFlags.Invitation), CalendarResponse.Declined);
        state.Resize(Ev("b", _nine, 30), _nine.AddHours(1));

        Assert.Equal(before, _core.CalendarActions.Count);
        Assert.Equal("Half typed", state.Form.Value("title"));
        Assert.Equal("Save or close the open form first.", state.StatusMessage);
        state.DismissForm();
        state.OpenCreate();
        Assert.Equal(before + 1, _core.CalendarActions.Count);
    }

    [Fact]
    public void FilterIsReadOncePerChangeAndLocaleChangesRedraw()
    {
        _core.CalendarEventList.Add(Ev("standup", _nine, 30));
        _core.CalendarEventList.Add(Ev("overnight", _nine.AddHours(14), 20 * 60));
        var state = NewState();
        state.Reload();
        var version = state.FilterVersion;
        Assert.Same(state.FilteredEvents, state.FilteredEvents);
        Assert.Same(state.TimedEvents(_today), state.TimedEvents(_today));
        state.Select("standup");
        state.SetSearchText("");
        Assert.Equal(version, state.FilterVersion);
        state.SetSearchText("stand");
        Assert.Equal(version + 1, state.FilterVersion);
        state.SetSearchText("");
        Assert.True(state.HasEvents(_today.AddDays(1)));
        Assert.False(state.HasEvents(_today.AddDays(2)));

        var changed = 0;
        state.Changed += () => changed++;
        state.SetLocale(TimeZoneInfo.Utc, CultureInfo.GetCultureInfo("en-US"));
        Assert.Equal(0, changed);
        state.SetLocale(TimeZoneInfo.FindSystemTimeZoneById("Tokyo Standard Time"), CultureInfo.GetCultureInfo("de-DE"));
        Assert.Equal(1, changed);
        Assert.Equal(18 * 60d, state.NowMinutes(_today));
        Assert.Equal("UTC+9", state.LocalZoneCode);
        Assert.Equal(DayOfWeek.Monday, state.VisibleDays[0].DayOfWeek);
        Assert.Equal(1080d, state.TimedEvents(_today).Single(p => p.Event.ItemKey == "standup").StartMinutes);
    }
}

using System.Globalization;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Calendar;
using Flash.Kit.Shell;

namespace Flash.Kit.Tests;

/// <summary>The calendar window's pure parts: event rights, time and zone math, the grid's geometry, the
/// mini-month, the words, the tray's Up Next and the router.</summary>
public sealed class CalendarCraftTests
{
    private static readonly DateOnly _day = new(2026, 12, 10);
    private static readonly DateTimeOffset _midnight = new(2026, 12, 10, 0, 0, 0, TimeSpan.Zero);
    private static readonly CultureInfo _english = CultureInfo.GetCultureInfo("en-US");

    internal static CalendarEventRecord Ev(string key, DateTimeOffset start, int minutes, CalendarEventFlags flags = CalendarEventFlags.None) =>
        new(1, 10, start.ToUnixTimeSeconds(), start.AddMinutes(minutes).ToUnixTimeSeconds(), flags, 0, key, "Standup", "Work", "#3366FF", "", "", "", "", "", "");

    internal static CalendarEventRecord AllDay(string key, string startDate, string endDate) =>
        Ev(key, _midnight, 0, CalendarEventFlags.AllDay) with { StartDate = startDate, EndDate = endDate };

    private static TimeZoneInfo Zone(string id) => TimeZoneInfo.FindSystemTimeZoneById(id);

    [Fact]
    public void RightsFollowTheFlagsAsTheMacReadsThem()
    {
        var own = Ev("a", _midnight, 30);
        Assert.True(own.CanEdit());
        Assert.True(own.CanDelete());
        Assert.False(own.CanRespond());
        Assert.False(own.DeleteRequiresConfirmation());

        var readOnly = own with { Flags = CalendarEventFlags.ReadOnly | CalendarEventFlags.Invitation };
        Assert.False(readOnly.CanEdit());
        Assert.False(readOnly.CanDelete());
        Assert.False(readOnly.CanRespond());

        var invite = own with { Flags = CalendarEventFlags.Invitation };
        Assert.False(invite.CanEdit());
        Assert.False(invite.CanDelete());
        Assert.True(invite.CanRespond());
        Assert.True((invite with { Flags = CalendarEventFlags.Invitation | CalendarEventFlags.GuestCanModify }).CanEdit());

        var meeting = own with { Flags = CalendarEventFlags.Organizer | CalendarEventFlags.HasAttendees };
        Assert.True(meeting.DeleteRequiresConfirmation());
        Assert.False((own with { Flags = CalendarEventFlags.Organizer }).DeleteRequiresConfirmation());
    }

    [Fact]
    public void ResponsesAndOpsMapToTheCoresWords()
    {
        var ev = Ev("a", _midnight, 30);
        Assert.Equal(CalendarResponse.Declined, (ev with { Response = 2 }).Response());
        Assert.Equal(CalendarResponse.Accepted, (ev with { Response = 99 }).Response());
        Assert.Equal("accept", CalendarEventTraits.RespondOp(CalendarResponse.Accepted));
        Assert.Equal("tentative", CalendarEventTraits.RespondOp(CalendarResponse.Tentative));
        Assert.Equal("decline", CalendarEventTraits.RespondOp(CalendarResponse.Declined));
        Assert.Equal("", CalendarEventTraits.RespondOp(CalendarResponse.NeedsAction));
        Assert.Equal("delete", CalendarEventTraits.DeleteOp(isWholeSeries: false, isConfirmed: false));
        Assert.Equal("delete-all", CalendarEventTraits.DeleteOp(isWholeSeries: true, isConfirmed: false));
        Assert.Equal("delete-confirmed", CalendarEventTraits.DeleteOp(isWholeSeries: false, isConfirmed: true));
        Assert.Equal("delete-all-confirmed", CalendarEventTraits.DeleteOp(isWholeSeries: true, isConfirmed: true));
        Assert.Equal("(No title)", (ev with { Title = "" }).DisplayTitle());
    }

    [Fact]
    public void JoinLinksAreHttpsOnlyAndNamedByService()
    {
        Assert.Equal(CalendarMeetingService.GoogleMeet, CalendarEventTraits.Classify("https://meet.google.com/abc-defg-hij"));
        Assert.Equal(CalendarMeetingService.Zoom, CalendarEventTraits.Classify("https://us02web.zoom.us/j/1"));
        Assert.Equal(CalendarMeetingService.Teams, CalendarEventTraits.Classify("https://teams.microsoft.com/l/meetup-join/x"));
        Assert.Equal(CalendarMeetingService.Webex, CalendarEventTraits.Classify("https://acme.webex.com/meet/x"));
        Assert.Equal(CalendarMeetingService.Generic, CalendarEventTraits.Classify("https://notzoom.us/j/1"));
        Assert.Equal(CalendarMeetingService.Generic, CalendarEventTraits.Classify("http://zoom.us/j/1"));
        Assert.Equal("Join Google Meet", CalendarEventTraits.JoinTitle(CalendarMeetingService.GoogleMeet));
        Assert.Equal("Join Meeting", CalendarEventTraits.JoinTitle(CalendarMeetingService.Generic));
        Assert.Null(CalendarEventTraits.SafeHttps("javascript:alert(1)"));
        Assert.Null(CalendarEventTraits.SafeHttps("file:///C:/Windows/notepad.exe"));
        Assert.Null(CalendarEventTraits.SafeHttps("meet.google.com/abc"));
        Assert.False(Ev("a", _midnight, 30).HasJoinUrl());
        Assert.True((Ev("a", _midnight, 30) with { JoinUrl = "https://meet.google.com/x" }).HasJoinUrl());
    }

    [Fact]
    public void DaysStartAtTheirFirstValidMinuteAcrossDst()
    {
        var pacific = Zone("Pacific Standard Time");
        var springForward = new DateOnly(2026, 3, 8);
        Assert.Equal(TimeSpan.FromHours(-8), CalendarTime.StartOfDay(springForward, pacific).Offset);
        Assert.Equal(TimeSpan.FromHours(-7), CalendarTime.StartOfDay(springForward.AddDays(1), pacific).Offset);
        // The grid is drawn by the wall clock, so even the short day ends at its 24th hour row.
        Assert.Equal(CalendarTime.MinutesPerDay, CalendarTime.MinutesInto(springForward, CalendarTime.StartOfDay(springForward.AddDays(1), pacific), pacific));

        var gap = MidnightJumpZone();
        var skipped = CalendarTime.StartOfDay(new DateOnly(2026, 4, 5), gap);
        Assert.Equal(new DateTime(2026, 4, 5, 1, 0, 0), skipped.DateTime);
        Assert.Equal(TimeSpan.FromHours(1), skipped.Offset);
        Assert.Equal(new DateOnly(2026, 4, 5), CalendarTime.DayOf(skipped, gap));
    }

    [Fact]
    public void BlocksSitAtTheirWallClockTimeOnDstDays()
    {
        var pacific = Zone("Pacific Standard Time");
        var fallBack = new DateOnly(2026, 11, 1);
        var springForward = new DateOnly(2026, 3, 8);
        var late = Ev("late", CalendarTime.FromWallClock(fallBack, new TimeOnly(23, 30), pacific), 30);
        var early = Ev("early", CalendarTime.FromWallClock(springForward, new TimeOnly(3, 30), pacific), 30);

        var onFallBack = CalendarLayout.TimedEvents([late], fallBack, pacific).Single();
        Assert.Equal((23 * 60) + 30, onFallBack.StartMinutes);
        Assert.Equal(30, onFallBack.DurationMinutes);
        Assert.Equal((3 * 60) + 30, CalendarLayout.TimedEvents([early], springForward, pacific).Single().StartMinutes);
        Assert.Equal(CalendarTime.MinutesPerDay, CalendarTime.MinutesInto(fallBack, CalendarTime.StartOfDay(fallBack.AddDays(1), pacific), pacific));
        Assert.Equal(0, CalendarTime.MinutesInto(fallBack, CalendarTime.StartOfDay(fallBack, pacific).AddMinutes(-1), pacific));
    }

    [Fact]
    public void DraggedMinutesBecomeTheWallClockInstantOnBothDstDays()
    {
        var pacific = Zone("Pacific Standard Time");
        var fallBack = new DateOnly(2026, 11, 1);
        var springForward = new DateOnly(2026, 3, 8);
        Assert.Equal(new DateTimeOffset(2026, 11, 1, 23, 30, 0, TimeSpan.FromHours(-8)), CalendarTime.AtMinute(fallBack, (23 * 60) + 30, pacific));
        Assert.Equal(new DateTimeOffset(2026, 3, 8, 9, 0, 0, TimeSpan.FromHours(-7)), CalendarTime.AtMinute(springForward, 9 * 60, pacific));
        Assert.Equal(CalendarTime.StartOfDay(fallBack.AddDays(1), pacific), CalendarTime.AtMinute(fallBack, CalendarTime.MinutesPerDay, pacific));

        // A skipped time is read with the offset before the jump, so it moves on by the jump's length.
        var gap = CalendarTime.AtMinute(springForward, 150, pacific);
        Assert.Equal(new DateTimeOffset(2026, 3, 8, 3, 30, 0, TimeSpan.FromHours(-7)), gap);
        Assert.Equal(TimeSpan.FromHours(-7), gap.Offset);
        // A repeated time is its earlier, daylight occurrence.
        var repeated = CalendarTime.AtMinute(fallBack, 90, pacific);
        Assert.Equal(new DateTimeOffset(2026, 11, 1, 1, 30, 0, TimeSpan.FromHours(-7)), repeated);
        Assert.Equal(TimeSpan.FromHours(-7), repeated.Offset);

        // A drag that starts in the skipped hour and ends where it lands still has a length.
        var (start, end) = CalendarTime.Interval(springForward, 120, 180, pacific);
        Assert.True(end > start);
        Assert.Equal(TimeSpan.FromMinutes(CalendarLayout.SnapMinutes), end - start);
        // Across the repeated hour a one-hour drag on the grid is two real hours.
        var (from, to) = CalendarTime.Interval(fallBack, 60, 120, pacific);
        Assert.Equal(TimeSpan.FromHours(2), to - from);
    }

    [Fact]
    public void ZonesWhoseDstFallsInDifferentWeeksEachKeepTheirWallClock()
    {
        var pacific = Zone("Pacific Standard Time");
        var berlin = Zone("W. Europe Standard Time");
        // 2026-03-08 jumps in the US but not in Europe; 2026-03-29 the other way round.
        var usDay = new DateOnly(2026, 3, 8);
        var euDay = new DateOnly(2026, 3, 29);
        Assert.Equal(new TimeOnly(3, 30), TimeOnly.FromDateTime(CalendarTime.AtMinute(usDay, 150, pacific).DateTime));
        Assert.Equal(new TimeOnly(2, 30), TimeOnly.FromDateTime(CalendarTime.AtMinute(usDay, 150, berlin).DateTime));
        Assert.Equal(new TimeOnly(3, 30), TimeOnly.FromDateTime(CalendarTime.AtMinute(euDay, 150, berlin).DateTime));
        Assert.Equal(new TimeOnly(2, 30), TimeOnly.FromDateTime(CalendarTime.AtMinute(euDay, 150, pacific).DateTime));
        Assert.Equal(TimeSpan.FromHours(2), CalendarTime.AtMinute(euDay, 150, berlin).Offset);

        // The same instant sits at each zone's own wall minute, on either side's DST day.
        var instant = new DateTimeOffset(2026, 3, 29, 9, 0, 0, TimeSpan.Zero);
        Assert.Equal(11 * 60, CalendarTime.MinutesInto(euDay, instant, berlin));
        Assert.Equal(2 * 60, CalendarTime.MinutesInto(euDay, instant, pacific));
    }

    [Fact]
    public void WeekNumbersFollowTheCulturesRuleAsTheMacCounts()
    {
        // en-US counts a week holding January 1 as week 1, so the last days of December are already in it.
        Assert.Equal(1, CalendarMonth.WeekOfYear(new DateOnly(2026, 12, 27), _english));
        Assert.Equal(52, CalendarMonth.WeekOfYear(new DateOnly(2026, 12, 26), _english));
        Assert.Equal(1, CalendarMonth.WeekOfYear(new DateOnly(2027, 1, 2), _english));
        // de-DE weeks are ISO weeks.
        var german = CultureInfo.GetCultureInfo("de-DE");
        Assert.Equal(1, CalendarMonth.WeekOfYear(new DateOnly(2024, 12, 30), german));
        Assert.Equal(53, CalendarMonth.WeekOfYear(new DateOnly(2026, 12, 31), german));
        Assert.Equal(53, CalendarMonth.WeekOfYear(new DateOnly(2027, 1, 3), german));
        // A full-week rule counts the first days of January in the last week of December.
        Assert.Equal(52, CalendarMonth.WeekOfYear(new DateOnly(2027, 1, 2), CalendarWeekRule.FirstFullWeek, DayOfWeek.Sunday));
        Assert.Equal(1, CalendarMonth.WeekOfYear(new DateOnly(2027, 1, 3), CalendarWeekRule.FirstFullWeek, DayOfWeek.Sunday));
        Assert.Equal(52, CalendarMonth.WeekOfYear(new DateOnly(2026, 12, 28), CalendarWeekRule.FirstFourDayWeek, DayOfWeek.Sunday));
    }

    // A zone whose spring jump happens at midnight, so 00:00 never exists on that day.
    private static TimeZoneInfo MidnightJumpZone()
    {
        var start = TimeZoneInfo.TransitionTime.CreateFixedDateRule(new DateTime(1, 1, 1, 0, 0, 0), 4, 5);
        var end = TimeZoneInfo.TransitionTime.CreateFixedDateRule(new DateTime(1, 1, 1, 3, 0, 0), 10, 25);
        var rule = TimeZoneInfo.AdjustmentRule.CreateAdjustmentRule(new DateTime(2000, 1, 1), new DateTime(2099, 12, 31), TimeSpan.FromHours(1), start, end);
        return TimeZoneInfo.CreateCustomTimeZone("Midnight Jump", TimeSpan.Zero, "Midnight Jump", "Midnight Jump", "Midnight Jump Summer", [rule]);
    }

    [Fact]
    public void Rfc3339AndOffsetCodesFollowTheZone()
    {
        var at = new DateTimeOffset(2026, 12, 10, 9, 0, 0, TimeSpan.Zero);
        var istanbul = Zone("Turkey Standard Time");
        var india = Zone("India Standard Time");
        Assert.Equal("2026-12-10T09:00:00Z", CalendarTime.Rfc3339(at, TimeZoneInfo.Utc));
        Assert.Equal("2026-12-10T12:00:00+03:00", CalendarTime.Rfc3339(at, istanbul));
        Assert.Equal("2026-12-10T14:30:00+05:30", CalendarTime.Rfc3339(at, india));
        Assert.Equal("2026-12-10T01:00:00-08:00", CalendarTime.Rfc3339(at, Zone("Pacific Standard Time")));
        Assert.Equal(at, CalendarTime.ParseRfc3339("2026-12-10T12:00:00+03:00"));
        Assert.Equal(at, CalendarTime.ParseRfc3339(" 2026-12-10T09:00:00Z "));
        Assert.Null(CalendarTime.ParseRfc3339("tomorrow"));
        Assert.Equal("UTC", CalendarTime.OffsetCode(TimeZoneInfo.Utc, at));
        Assert.Equal("UTC+3", CalendarTime.OffsetCode(istanbul, at));
        Assert.Equal("UTC+5:30", CalendarTime.OffsetCode(india, at));
        Assert.Equal("UTC-8", CalendarTime.OffsetCode(Zone("Pacific Standard Time"), at));
        Assert.Equal("12:00", CalendarTime.ClockText(at, istanbul));
        Assert.Equal("2026-12-10", CalendarTime.Ymd(_day));
        Assert.Equal(TimeSpan.FromSeconds(15), CalendarTime.UntilNextMinute(at.AddSeconds(45)));
        Assert.Equal(TimeSpan.FromMinutes(1), CalendarTime.UntilNextMinute(at));
    }

    [Fact]
    public void OverlappingEventsShareTheWidthInColumns()
    {
        var events = new[]
        {
            Ev("late", _midnight.AddHours(11), 30),
            Ev("b", _midnight.AddHours(9.5), 60),
            Ev("a", _midnight.AddHours(9), 60),
            AllDay("all", "2026-12-10", "2026-12-11"),
            Ev("tiny", _midnight.AddHours(13), 5),
            Ev("overnight", _midnight.AddHours(-1), 120),
            Ev("tomorrow", _midnight.AddDays(1).AddHours(9), 30),
        };
        var placed = CalendarLayout.TimedEvents(events, _day, TimeZoneInfo.Utc).ToDictionary(p => p.Event.ItemKey);

        Assert.Equal(["overnight", "a", "b", "late", "tiny"], placed.Keys);
        Assert.Equal((0, 2), (placed["a"].ColumnIndex, placed["a"].ColumnCount));
        Assert.Equal((1, 2), (placed["b"].ColumnIndex, placed["b"].ColumnCount));
        Assert.Equal((0, 1), (placed["late"].ColumnIndex, placed["late"].ColumnCount));
        Assert.Equal(540, placed["a"].StartMinutes);
        Assert.Equal(CalendarLayout.MinDisplayDurationMinutes, placed["tiny"].DurationMinutes);
        Assert.Equal((0d, 60d), (placed["overnight"].StartMinutes, placed["overnight"].DurationMinutes));
    }

    [Fact]
    public void AllDayEventsCoverTheirDaysWithAnExclusiveEnd()
    {
        var events = new[]
        {
            AllDay("trip", "2026-12-10", "2026-12-12"),
            AllDay("single", "2026-12-11", "2026-12-11"),
            Ev("timed", _midnight, 30),
        };
        Assert.Equal(["trip"], CalendarLayout.AllDayEvents(events, "2026-12-10").Select(e => e.ItemKey));
        Assert.Equal(["trip", "single"], CalendarLayout.AllDayEvents(events, "2026-12-11").Select(e => e.ItemKey));
        Assert.Empty(CalendarLayout.AllDayEvents(events, "2026-12-12"));
    }

    [Fact]
    public void DragsSnapToQuarterHoursInsideTheDay()
    {
        const double hour = 56;
        Assert.Equal(570, CalendarLayout.SnappedMinutes(hour * 9.4, hour));
        Assert.Equal(0, CalendarLayout.SnappedMinutes(-30, hour));
        Assert.Equal(CalendarTime.MinutesPerDay, CalendarLayout.SnappedMinutes(hour * 30, hour));
        Assert.Equal(0, CalendarLayout.SnappedMinutes(100, 0));

        Assert.Equal((540, 600), CalendarLayout.DragInterval(600, 540));
        Assert.Equal((600, 615), CalendarLayout.DragInterval(600, 600));
        Assert.Equal((1425, 1440), CalendarLayout.DragInterval(1440, 1440));

        // The end follows the pointer's place in the column, wherever the grid has scrolled.
        Assert.Equal(660, CalendarLayout.ResizedEndMinutes(hour * 11, hour, 540));
        Assert.Equal(570, CalendarLayout.ResizedEndMinutes(hour * 9.4, hour, 540));
        Assert.Equal(555, CalendarLayout.ResizedEndMinutes(-500, hour, 540));
        Assert.Equal(1440, CalendarLayout.ResizedEndMinutes(hour * 40, hour, 540));
        Assert.Equal(555, CalendarLayout.ResizedEndMinutes(hour, 0, 540));

        Assert.Equal("09:05", CalendarLayout.MinuteOfDay(545));
        Assert.Equal("00:00", CalendarLayout.MinuteOfDay(1440));
        Assert.Equal(48, CalendarLayout.CentredTop(60, hour, 16));
        Assert.Equal(hour * 8, CalendarLayout.TopOf(480, hour));
    }

    [Fact]
    public void MonthGridHasSixWeeksFromTheCulturesFirstDay()
    {
        var cells = CalendarMonth.Cells(_day, DayOfWeek.Sunday);
        Assert.Equal(CalendarMonth.GridDays, cells.Count);
        Assert.Equal(new DateOnly(2026, 11, 29), cells[0].Date);
        Assert.False(cells[0].IsInDisplayedMonth);
        Assert.Equal((1, true), (cells[2].DayNumber, cells[2].IsInDisplayedMonth));
        Assert.Equal(new DateOnly(2027, 1, 9), cells[^1].Date);

        var monday = (CultureInfo)_english.Clone();
        monday.DateTimeFormat.FirstDayOfWeek = DayOfWeek.Monday;
        Assert.Equal(new DateOnly(2026, 12, 7), CalendarMonth.WeekStart(_day, DayOfWeek.Monday));
        var shortest = _english.DateTimeFormat.ShortestDayNames;
        Assert.Equal(shortest[(int)DayOfWeek.Monday], CalendarMonth.WeekdayInitials(monday)[0]);
        Assert.Equal(shortest[(int)DayOfWeek.Sunday], CalendarMonth.WeekdayInitials(monday)[^1]);
        Assert.Equal(shortest[(int)DayOfWeek.Sunday], CalendarMonth.WeekdayInitials(_english)[0]);

        var week = CalendarMonth.VisibleDays(_day, isWeek: true, DayOfWeek.Sunday);
        Assert.Equal(new DateOnly(2026, 12, 6), week[0]);
        Assert.Equal(new DateOnly(2026, 12, 12), week[^1]);
        Assert.Equal([_day], CalendarMonth.VisibleDays(_day, isWeek: false, DayOfWeek.Sunday));

        Assert.Equal(50, CalendarMonth.WeekOfYear(_day, _english));
        Assert.Equal("December 2026", CalendarMonth.MonthTitle(_day, _english));
        Assert.Equal("THU", CalendarMonth.WeekdayCaps(_day, _english));
    }

    [Fact]
    public void WordsForDurationsCountdownsAndTheSchedule()
    {
        Assert.Equal("1m", CalendarText.Duration(0));
        Assert.Equal("45m", CalendarText.Duration(45));
        Assert.Equal("1h", CalendarText.Duration(60));
        Assert.Equal("1h 30m", CalendarText.Duration(90));

        var ev = Ev("a", _midnight.AddHours(9), 30);
        var nine = _midnight.AddHours(9).ToUnixTimeSeconds();
        Assert.Equal("In 5m", CalendarText.TimingBadge(ev, nine - 300));
        Assert.Equal("In 5m", CalendarText.TimingBadge(ev, nine - 241));
        Assert.Equal("Now · 12m left", CalendarText.TimingBadge(ev, nine + (18 * 60)));

        Assert.Equal("Thu, Dec 10 · 09:00 – 09:30 · 30m", CalendarText.ScheduleLine(ev, TimeZoneInfo.Utc, _english));
        Assert.Equal("All day · 2026-12-10", CalendarText.ScheduleLine(AllDay("d", "2026-12-10", "2026-12-11"), TimeZoneInfo.Utc, _english));
        Assert.Equal("12:00 – 12:30 (UTC+3)", CalendarText.ZoneLine(ev, Zone("Turkey Standard Time"), "UTC+3"));
        Assert.Equal("12:00", CalendarText.SecondaryHourLabel(9, _day, TimeZoneInfo.Utc, Zone("Turkey Standard Time")));

        var detailed = ev with { Location = "Room 4", JoinUrl = "https://meet.google.com/x", Notes = "Bring numbers" };
        Assert.Equal(
            "Standup\nThu, Dec 10 · 09:00 – 09:30 · 30m\nCalendar: Work\nLocation: Room 4\nMeeting link: https://meet.google.com/x\n\nBring numbers",
            CalendarText.Details(detailed, TimeZoneInfo.Utc, _english));
    }

    [Fact]
    public void MeetingNoteTitleCarriesTheDateAndTheBodyTheDetails()
    {
        var ev = Ev("a", _midnight.AddHours(9), 30) with { JoinUrl = "https://meet.google.com/x", Notes = "Bring numbers" };
        var note = CalendarText.MeetingNote(ev, TimeZoneInfo.Utc, _english);
        Assert.Equal("Standup (2026-12-10)", note.Title);
        Assert.StartsWith("# Standup\n\n- **When:** Thu, Dec 10", note.Body, StringComparison.Ordinal);
        Assert.Contains("- **Link:** [Join Google Meet](https://meet.google.com/x)\n", note.Body, StringComparison.Ordinal);
        Assert.Contains("\n## Details\nBring numbers\n", note.Body, StringComparison.Ordinal);
        Assert.EndsWith("## Agenda\n- \n\n## Action Items\n- [ ] ", note.Body, StringComparison.Ordinal);
        Assert.Equal("Meeting Notes (2026-12-11)", CalendarText.MeetingNote(AllDay("d", "2026-12-11", "2026-12-12") with { Title = "" }, TimeZoneInfo.Utc, _english).Title);
    }

    [Fact]
    public void UpNextPicksTheRunningOrSoonestMeeting()
    {
        var now = _midnight.AddHours(9);
        var soon = Ev("soon", now.AddMinutes(5), 30) with { JoinUrl = "https://us02web.zoom.us/j/1" };
        var events = new List<CalendarEventRecord>
        {
            Ev("declined", now.AddMinutes(-5), 30, CalendarEventFlags.Declined),
            AllDay("holiday", "2026-12-10", "2026-12-11"),
            soon,
            Ev("afternoon", now.AddHours(5), 60),
            Ev("tomorrow", now.AddDays(1), 30),
            Ev("over", now.AddHours(-2), 30),
        };
        var nowSeconds = now.ToUnixTimeSeconds();
        Assert.Equal("soon", CalendarUpNext.Select(events, nowSeconds, 600)?.ItemKey);
        Assert.Null(CalendarUpNext.Select(events, nowSeconds, 60));

        var section = CalendarUpNext.Section(events, now, TimeZoneInfo.Utc, 10);
        Assert.NotNull(section);
        Assert.Equal(new CalendarTrayLine("Standup · In 5m", "soon"), section.Next);
        Assert.Equal("Join Zoom", section.JoinTitle);
        Assert.Equal(soon.JoinUrl, section.JoinUrl);
        Assert.Equal([new CalendarTrayLine("14:00 – 15:00  Standup", "afternoon")], section.Later);

        // A meeting that has started stays up next until it ends.
        events.Add(Ev("running", now.AddMinutes(-10), 30));
        var running = CalendarUpNext.Section(events, now, TimeZoneInfo.Utc, 10);
        Assert.Equal(new CalendarTrayLine("Standup · Now", "running"), running?.Next);
        Assert.Null(running?.JoinTitle);
        Assert.Equal("", running?.JoinUrl);

        Assert.Null(CalendarUpNext.Section(events, now, TimeZoneInfo.Utc, 0));
        Assert.Null(CalendarUpNext.Section([], now, TimeZoneInfo.Utc, 10));
    }

    [Fact]
    public void UpNextTitleIsClippedAndTheWindowReadsItsSetting()
    {
        var ev = Ev("a", _midnight.AddMinutes(30), 30) with { Title = new string('x', 30) };
        Assert.Equal(new string('x', CalendarUpNext.MaxTitleLength - 1) + "… · In 30m", CalendarUpNext.Title(ev, _midnight.ToUnixTimeSeconds()));
        Assert.Equal("Meeting · Now", CalendarUpNext.Title(ev with { Title = "" }, ev.StartSeconds));
        Assert.Equal(CalendarUpNext.DefaultUpcomingMinutes, CalendarUpNext.UpcomingMinutes(""));
        Assert.Equal(CalendarUpNext.DefaultUpcomingMinutes, CalendarUpNext.UpcomingMinutes("soon"));
        Assert.Equal(15, CalendarUpNext.UpcomingMinutes(" 15 "));
    }

    [Fact]
    public void TrayMenuLeadsWithUpNext()
    {
        var upNext = new CalendarTrayUpNext(
            new CalendarTrayLine("Standup · In 5m", "soon"),
            "Join Zoom",
            "https://zoom.us/j/1",
            [new CalendarTrayLine("14:00 – 15:00  Review", "afternoon")]);
        var items = TrayMenuModel.Items("Alt+Space", null, null, upNext: upNext);
        Assert.Equal(
            ["Up Next", "Standup · In 5m", "Join Zoom", "Later Today", "14:00 – 15:00  Review", "Open Calendar", "My Schedule", "Refresh Calendars", "-", "Open Flash (Alt+Space)"],
            items.Take(10).Select(i => i.Title ?? "-"));
        Assert.False(items[0].Enabled);
        Assert.Equal((TrayCommand.OpenCalendar, "soon"), (items[1].Command, items[1].Argument));
        Assert.Equal((TrayCommand.JoinMeeting, "https://zoom.us/j/1"), (items[2].Command, items[2].Argument));
        Assert.False(items[3].Enabled);
        Assert.Equal((TrayCommand.OpenCalendar, "afternoon"), (items[4].Command, items[4].Argument));
        Assert.Equal((TrayCommand.OpenCalendar, ""), (items[5].Command, items[5].Argument));
        Assert.Equal(TrayCommand.OpenSchedule, items[6].Command);
        Assert.Equal(TrayCommand.RefreshCalendars, items[7].Command);

        var bare = TrayMenuModel.Items("Alt+Space", null, null, upNext: upNext with { JoinTitle = null, Later = [] });
        Assert.Equal(["Up Next", "Standup · In 5m", "Open Calendar"], bare.Take(3).Select(i => i.Title));
        Assert.Equal("Open Flash (Alt+Space)", TrayMenuModel.Items("Alt+Space", null, null)[0].Title);
    }

    [Fact]
    public void RouterKeepsAPageOnTheSurfaceThatOpenedIt()
    {
        var router = new CalendarRouter();
        Assert.Equal((CalendarHost.Window, CalendarHost.Launcher), router.ShowPage(1, isWindowOpen: true, isLauncherShown: false));
        // The launcher opening mid-form does not take the page or its state.
        Assert.Equal(CalendarHost.Window, router.PageState(isWindowOpen: true, isLauncherShown: true));
        Assert.Equal(CalendarHost.Window, router.Message(isWindowOpen: true, isLauncherShown: true));
        Assert.Equal((CalendarHost.Window, (CalendarHost?)null), router.ShowPage(0, isWindowOpen: true, isLauncherShown: true));
        Assert.Null(router.PageHost);

        // A write started in the window gets its message there once, while the window is open.
        Assert.Equal(CalendarHost.Window, router.Message(isWindowOpen: true, isLauncherShown: true));
        Assert.Equal(CalendarHost.Launcher, router.Message(isWindowOpen: true, isLauncherShown: true));
        router.WriteStarted(CalendarHost.Window);
        Assert.Equal(CalendarHost.Launcher, router.Message(isWindowOpen: false, isLauncherShown: true));

        Assert.Equal((CalendarHost.Launcher, CalendarHost.Window), router.ShowPage(2, isWindowOpen: true, isLauncherShown: true));
        router.Forget(CalendarHost.Launcher);
        Assert.Null(router.PageHost);
        Assert.Null(router.WriteHost);
        Assert.Equal(CalendarHost.Launcher, router.Message(isWindowOpen: false, isLauncherShown: false));
    }

    [Fact]
    public void PostedActionsReadTheCalendarsPagesAndMessages()
    {
        const string owner = CalendarForm.Owner;
        Assert.Equal(3U, ActionExecutor.PostedPageOf(new FlashAction(FlashActionKind.ShowPage, "native.calendar\n3"), owner));
        Assert.Equal(0U, ActionExecutor.PostedPageOf(new FlashAction(FlashActionKind.ShowPage, "native.calendar\n0"), owner));
        Assert.Null(ActionExecutor.PostedPageOf(new FlashAction(FlashActionKind.ShowPage, "other.plugin\n3"), owner));
        Assert.Null(ActionExecutor.PostedPageOf(new FlashAction(FlashActionKind.ShowPage, "native.calendar\nx"), owner));
        Assert.Null(ActionExecutor.PostedPageOf(new FlashAction(FlashActionKind.ShowMessage, "native.calendar\n3"), owner));
        Assert.Equal("Event saved", ActionExecutor.PostedMessageOf(new FlashAction(FlashActionKind.ShowMessage, "Event saved")));
        Assert.Null(ActionExecutor.PostedMessageOf(new FlashAction(FlashActionKind.ShowPage, "native.calendar\n3")));
    }

    [Fact]
    public void BlocksShowMoreAsTheyGrow()
    {
        Assert.Equal(CalendarBlockShape.Compact, CalendarLayout.Shape(30));
        Assert.Equal(CalendarBlockShape.Compact, CalendarLayout.Shape(CalendarLayout.CompactEventMaxMinutes));
        Assert.Equal(CalendarBlockShape.Standard, CalendarLayout.Shape(45));
        Assert.Equal(CalendarBlockShape.Tall, CalendarLayout.Shape(CalendarLayout.TallEventMinMinutes));
    }

    [Fact]
    public void FormDatesConvertBetweenWireTextAndWallClock()
    {
        var istanbul = Zone("Turkey Standard Time");
        Assert.Equal((_day, new TimeOnly(12, 0)), CalendarForm.ReadDate("2026-12-10T09:00:00Z", istanbul));
        Assert.Equal((_day, TimeOnly.MinValue), CalendarForm.ReadDate("2026-12-10", istanbul));
        Assert.Null(CalendarForm.ReadDate("soon", istanbul));
        Assert.Equal("2026-12-10T12:00:00+03:00", CalendarForm.WriteDate(_day, new TimeOnly(12, 0), istanbul));
        Assert.Equal("2026-12-10", CalendarForm.WriteDate(_day, null, istanbul));
        // A wall time the clocks skip moves on by the jump's length, read with the offset before it.
        Assert.Equal("2026-04-05T01:30:00+01:00", CalendarForm.WriteDate(new DateOnly(2026, 4, 5), new TimeOnly(0, 30), MidnightJumpZone()));
    }

    [Fact]
    public void PickedSuggestionReplacesTheTypedLine()
    {
        Assert.Equal("ana@example.com\n", CalendarForm.WithSuggestion("an", "ana@example.com"));
        Assert.Equal("bo@example.com\nana@example.com\n", CalendarForm.WithSuggestion("bo@example.com\nan", "ana@example.com"));
        Assert.Equal("an", CalendarForm.TypedLine("bo@example.com\n an "));
        Assert.Equal("", CalendarForm.TypedLine("bo@example.com\n"));
    }
}

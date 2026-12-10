using System.Globalization;

namespace Flash.Kit.Calendar;

/// <summary>One day in the sidebar's month grid.</summary>
/// <param name="Date">The civil date.</param>
/// <param name="DayNumber">The day of the month.</param>
/// <param name="IsInDisplayedMonth">Whether the day belongs to the month shown, not a neighbour's.</param>
public sealed record CalendarMonthCell(DateOnly Date, int DayNumber, bool IsInDisplayedMonth);

/// <summary>
/// Week and month arithmetic for the grid and the mini-month: where a week starts for the user's culture,
/// the six-week month grid, and the week number badge.
/// </summary>
public static class CalendarMonth
{
    /// <summary>Six weeks hold every month whatever weekday it starts on, so the grid never changes height.</summary>
    public const int GridDays = 42;

    /// <summary>Days in a week row.</summary>
    public const int DaysPerWeek = 7;

    /// <summary>The first day of the week that holds <paramref name="day"/>.</summary>
    public static DateOnly WeekStart(DateOnly day, DayOfWeek firstDay)
    {
        var shift = ((int)day.DayOfWeek - (int)firstDay + DaysPerWeek) % DaysPerWeek;
        return day.AddDays(-shift);
    }

    /// <summary>The first of the month that holds <paramref name="day"/>.</summary>
    public static DateOnly MonthStart(DateOnly day) => new(day.Year, day.Month, 1);

    /// <summary>The 42 days of the month grid, starting on the week that holds the first.</summary>
    public static IReadOnlyList<CalendarMonthCell> Cells(DateOnly month, DayOfWeek firstDay)
    {
        var first = MonthStart(month);
        var start = WeekStart(first, firstDay);
        var cells = new List<CalendarMonthCell>(GridDays);
        for (var i = 0; i < GridDays; i++)
        {
            var date = start.AddDays(i);
            cells.Add(new CalendarMonthCell(date, date.Day, date.Month == first.Month));
        }
        return cells;
    }

    /// <summary>The visible days: the anchor alone in Day view, its whole week in Week view.</summary>
    public static IReadOnlyList<DateOnly> VisibleDays(DateOnly anchor, bool isWeek, DayOfWeek firstDay)
    {
        if (!isWeek)
        {
            return new[] { anchor };
        }
        var start = WeekStart(anchor, firstDay);
        var days = new DateOnly[DaysPerWeek];
        for (var i = 0; i < DaysPerWeek; i++)
        {
            days[i] = start.AddDays(i);
        }
        return days;
    }

    /// <summary>The shortest weekday names, starting on the culture's first day of the week.</summary>
    public static IReadOnlyList<string> WeekdayInitials(CultureInfo culture)
    {
        var names = culture.DateTimeFormat.ShortestDayNames;
        var first = (int)culture.DateTimeFormat.FirstDayOfWeek;
        var initials = new string[DaysPerWeek];
        for (var i = 0; i < DaysPerWeek; i++)
        {
            initials[i] = names[(first + i) % DaysPerWeek];
        }
        return initials;
    }

    /// <summary>The week number the culture gives <paramref name="day"/>, by its own week rule.</summary>
    public static int WeekOfYear(DateOnly day, CultureInfo culture) =>
        WeekOfYear(day, culture.DateTimeFormat.CalendarWeekRule, culture.DateTimeFormat.FirstDayOfWeek);

    /// <summary>The week number of <paramref name="day"/>. Monday weeks with four days in the year are ISO
    /// weeks; any other rule counts as the Mac's calendar does, where the last days of December fall in
    /// week 1 once that week has enough days in the new year (.NET's own count would call them week 53).</summary>
    public static int WeekOfYear(DateOnly day, CalendarWeekRule rule, DayOfWeek firstDay)
    {
        if (rule == CalendarWeekRule.FirstFourDayWeek && firstDay == DayOfWeek.Monday)
        {
            return ISOWeek.GetWeekOfYear(day);
        }
        var minDays = rule switch
        {
            CalendarWeekRule.FirstFourDayWeek => 4,
            CalendarWeekRule.FirstFullWeek => DaysPerWeek,
            CalendarWeekRule.FirstDay => 1,
            _ => 1,
        };
        if (day >= FirstWeekStart(day.Year + 1, firstDay, minDays))
        {
            return 1;
        }
        var start = FirstWeekStart(day.Year, firstDay, minDays);
        if (day < start)
        {
            start = FirstWeekStart(day.Year - 1, firstDay, minDays);
        }
        return ((day.DayNumber - start.DayNumber) / DaysPerWeek) + 1;
    }

    // Week 1 is the first week holding at least minDays days of the year.
    private static DateOnly FirstWeekStart(int year, DayOfWeek firstDay, int minDays)
    {
        var first = new DateOnly(year, 1, 1);
        var start = WeekStart(first, firstDay);
        var daysInYear = DaysPerWeek - (first.DayNumber - start.DayNumber);
        return daysInYear >= minDays ? start : start.AddDays(DaysPerWeek);
    }

    /// <summary>The month and year as the culture writes them, for the toolbar and the mini-month title.</summary>
    public static string MonthTitle(DateOnly day, CultureInfo culture) =>
        day.ToDateTime(TimeOnly.MinValue).ToString(culture.DateTimeFormat.YearMonthPattern, culture);

    /// <summary>The weekday as the culture abbreviates it, in capitals, for a day column's header.</summary>
    public static string WeekdayCaps(DateOnly day, CultureInfo culture) =>
        culture.DateTimeFormat.GetAbbreviatedDayName(day.DayOfWeek).ToUpper(culture);
}

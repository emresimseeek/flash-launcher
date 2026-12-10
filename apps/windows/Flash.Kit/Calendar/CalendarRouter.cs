namespace Flash.Kit.Calendar;

/// <summary>The two surfaces that can show a <c>native.calendar</c> form or write message.</summary>
public enum CalendarHost
{
    /// <summary>The Calendar window.</summary>
    Window,
    /// <summary>The launcher panel.</summary>
    Launcher,
}

/// <summary>
/// Decides which surface gets the core's <c>native.calendar</c> pages, page state and write messages, so a
/// form opened from the window never lands in the launcher when the launcher opens mid-submit, and the
/// reverse. The surface that owns an open page keeps it; a message goes to the surface that started the
/// write; otherwise the window wins only while it is open and the launcher is not.
/// </summary>
public sealed class CalendarRouter
{
    /// <summary>The surface showing the open form page, or null when none is open.</summary>
    public CalendarHost? PageHost { get; private set; }

    /// <summary>The surface that started the latest write, whose message it gets.</summary>
    public CalendarHost? WriteHost { get; private set; }

    /// <summary>Records a write started in <paramref name="host"/> (a delete or an answer has no page).</summary>
    public void WriteStarted(CalendarHost host) => WriteHost = host;

    /// <summary>Forgets <paramref name="host"/> when it closes.</summary>
    public void Forget(CalendarHost host)
    {
        if (PageHost == host)
        {
            PageHost = null;
        }
        if (WriteHost == host)
        {
            WriteHost = null;
        }
    }

    /// <summary>Where page <paramref name="pageNo"/> goes; page 0 (the stack closed) goes to the surface that
    /// showed the form. The other surface, when a page opens, drops any form it still draws.</summary>
    public (CalendarHost Target, CalendarHost? Other) ShowPage(uint pageNo, bool isWindowOpen, bool isLauncherShown)
    {
        var fallback = isWindowOpen && !isLauncherShown ? CalendarHost.Window : CalendarHost.Launcher;
        if (pageNo == 0)
        {
            var host = PageHost ?? fallback;
            PageHost = null;
            return (host, null);
        }
        PageHost = fallback;
        WriteHost = fallback;
        return (fallback, fallback == CalendarHost.Window ? CalendarHost.Launcher : CalendarHost.Window);
    }

    /// <summary>Where page state goes: the open page's surface.</summary>
    public CalendarHost PageState(bool isWindowOpen, bool isLauncherShown) =>
        PageHost ?? (isWindowOpen && !isLauncherShown ? CalendarHost.Window : CalendarHost.Launcher);

    /// <summary>Where a write message goes: the open page's surface, else the surface that started the write
    /// while it is still there, else the window only while it is open and the launcher is not.</summary>
    public CalendarHost Message(bool isWindowOpen, bool isLauncherShown)
    {
        if (PageHost is { } owner)
        {
            return owner;
        }
        if (WriteHost is { } last)
        {
            WriteHost = null;
            if ((last == CalendarHost.Window && isWindowOpen) || (last == CalendarHost.Launcher && isLauncherShown))
            {
                return last;
            }
        }
        return isWindowOpen && !isLauncherShown ? CalendarHost.Window : CalendarHost.Launcher;
    }
}

namespace Flash.Kit.Shell;

/// <summary>Which tray glyph fits the taskbar.</summary>
public enum TrayGlyph
{
    /// <summary>The dark glyph for a light taskbar.</summary>
    ForLightTaskbar,
    /// <summary>The light glyph for a dark taskbar.</summary>
    ForDarkTaskbar,
}

/// <summary>The notification-area calls; the real icon implements them over Shell_NotifyIcon and the tests fake them.</summary>
public interface ITrayShell
{
    /// <summary>Loads <paramref name="glyph"/> at the small-icon size, freeing the previous one.</summary>
    void LoadGlyph(TrayGlyph glyph);

    /// <summary>NIM_ADD; returns 0, or 1 when the shell refused it (it gives no error number).</summary>
    int Add();

    /// <summary>NIM_SETVERSION with version 4; returns 0, or 1 when the shell refused it (it gives no error number).</summary>
    int SetVersion();

    /// <summary>NIM_MODIFY with the current glyph; returns 0, or 1 when the shell refused it (it gives no error number).</summary>
    int UpdateGlyph();

    /// <summary>NIM_DELETE; returns 0, or 1 when the shell refused it (it gives no error number).</summary>
    int Delete();
}

/// <summary>Adds the tray icon, keeps it across Explorer restarts and swaps the glyph with the taskbar theme.</summary>
public sealed class TrayController(ITrayShell shell)
{
    /// <summary>The glyph in use.</summary>
    public TrayGlyph Glyph { get; private set; }

    /// <summary>The result of the last add: 0 when the icon is there, -1 before the first add.</summary>
    public int LastAdd { get; private set; } = -1;

    /// <summary>Adds the icon with the glyph for the taskbar theme; the version is set after every add,
    /// as the shell requires.</summary>
    public int Start(bool taskbarIsLight)
    {
        Glyph = GlyphFor(taskbarIsLight);
        shell.LoadGlyph(Glyph);
        return AddWithVersion();
    }

    /// <summary>Explorer restarted, or the primary display's DPI changed: the glyph is reloaded at the
    /// new size and the icon added again, after deleting one that may still exist.</summary>
    public int OnTaskbarCreated(bool taskbarIsLight)
    {
        Glyph = GlyphFor(taskbarIsLight);
        shell.LoadGlyph(Glyph);
        _ = shell.Delete();
        return AddWithVersion();
    }

    /// <summary>The taskbar theme may have changed; the glyph is swapped only when it differs.</summary>
    public void OnThemeChanged(bool taskbarIsLight)
    {
        var glyph = GlyphFor(taskbarIsLight);
        if (glyph == Glyph)
        {
            return;
        }
        Glyph = glyph;
        shell.LoadGlyph(glyph);
        if (LastAdd == 0)
        {
            _ = shell.UpdateGlyph();
        }
    }

    /// <summary>Removes the icon (quit).</summary>
    public void Stop()
    {
        if (LastAdd == 0)
        {
            _ = shell.Delete();
            LastAdd = -1;
        }
    }

    /// <summary>The glyph that stands out on the taskbar: dark on light, light on dark.</summary>
    public static TrayGlyph GlyphFor(bool taskbarIsLight) =>
        taskbarIsLight ? TrayGlyph.ForLightTaskbar : TrayGlyph.ForDarkTaskbar;

    private int AddWithVersion()
    {
        LastAdd = shell.Add();
        if (LastAdd == 0)
        {
            _ = shell.SetVersion();
        }
        return LastAdd;
    }
}

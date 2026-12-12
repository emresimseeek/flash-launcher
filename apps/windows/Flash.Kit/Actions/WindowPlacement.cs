namespace Flash.Kit.Actions;

/// <summary>A screen rectangle in pixels.</summary>
public readonly record struct WorkRect(int Left, int Top, int Width, int Height);

/// <summary>The target placement for a window management command.</summary>
public readonly record struct WindowPlacementResult(
    WorkRect Bounds,
    bool Maximize = false,
    bool Restore = false,
    bool Minimize = false);

/// <summary>
/// Pure geometry calculations for built-in window management commands, shared between Win32 execution
/// and headless unit tests.
/// </summary>
public static class WindowPlacement
{
    /// <summary>Computes the target placement for <paramref name="command"/> within <paramref name="workArea"/>,
    /// or null when the command name is not recognized.</summary>
    public static WindowPlacementResult? Compute(string command, WorkRect workArea, WorkRect current) => Compute(command, workArea, current, 0);

    /// <summary>As <see cref="Compute(string, WorkRect, WorkRect)"/>, keeping <paramref name="screenGap"/> pixels clear of the
    /// work area's edges (<c>windows.screen_gap</c>); maximize, minimize and restore are left to Windows.</summary>
    public static WindowPlacementResult? Compute(string command, WorkRect workArea, WorkRect current, int screenGap)
    {
        if (workArea.Width <= 0 || workArea.Height <= 0)
        {
            return null;
        }
        if (command is not ("maximize" or "minimize" or "restore"))
        {
            workArea = Inset(workArea, screenGap);
        }
        var halfW = workArea.Width / 2;
        var halfH = workArea.Height / 2;
        var thirdW = workArea.Width / 3;
        var twoThirdsW = (workArea.Width * 2) / 3;

        return command switch
        {
            "left_half" => new(new(workArea.Left, workArea.Top, halfW, workArea.Height), Restore: true),
            "right_half" => new(new(workArea.Left + halfW, workArea.Top, workArea.Width - halfW, workArea.Height), Restore: true),
            "top_half" => new(new(workArea.Left, workArea.Top, workArea.Width, halfH), Restore: true),
            "bottom_half" => new(new(workArea.Left, workArea.Top + halfH, workArea.Width, workArea.Height - halfH), Restore: true),
            "top_left" => new(new(workArea.Left, workArea.Top, halfW, halfH), Restore: true),
            "top_right" => new(new(workArea.Left + halfW, workArea.Top, workArea.Width - halfW, halfH), Restore: true),
            "bottom_left" => new(new(workArea.Left, workArea.Top + halfH, halfW, workArea.Height - halfH), Restore: true),
            "bottom_right" => new(new(workArea.Left + halfW, workArea.Top + halfH, workArea.Width - halfW, workArea.Height - halfH), Restore: true),
            "first_third" => new(new(workArea.Left, workArea.Top, thirdW, workArea.Height), Restore: true),
            "center_third" => new(new(workArea.Left + thirdW, workArea.Top, thirdW, workArea.Height), Restore: true),
            "last_third" => new(new(workArea.Left + (thirdW * 2), workArea.Top, workArea.Width - (thirdW * 2), workArea.Height), Restore: true),
            "first_two_thirds" => new(new(workArea.Left, workArea.Top, twoThirdsW, workArea.Height), Restore: true),
            "last_two_thirds" => new(new(workArea.Left + (workArea.Width - twoThirdsW), workArea.Top, twoThirdsW, workArea.Height), Restore: true),
            "center" => Center(workArea, current),
            "almost_maximize" => AlmostMaximize(workArea),
            "maximize" => new(workArea, Maximize: true),
            "restore" => new(current, Restore: true),
            "minimize" => new(current, Minimize: true),
            "make_larger" => Resize(workArea, current, 1.1),
            "make_smaller" => Resize(workArea, current, 0.9),
            _ => null,
        };
    }

    /// <summary><paramref name="area"/> shrunk by <paramref name="gap"/> on every side; a gap that would leave less than
    /// half the area is not applied.</summary>
    public static WorkRect Inset(WorkRect area, int gap)
    {
        if (gap <= 0 || gap * 4 >= area.Width || gap * 4 >= area.Height)
        {
            return area;
        }
        return new(area.Left + gap, area.Top + gap, area.Width - (gap * 2), area.Height - (gap * 2));
    }

    private static WindowPlacementResult Center(WorkRect workArea, WorkRect current)
    {
        var w = Math.Clamp(current.Width > 0 ? current.Width : (workArea.Width * 2) / 3, 200, workArea.Width);
        var h = Math.Clamp(current.Height > 0 ? current.Height : (workArea.Height * 2) / 3, 200, workArea.Height);
        var left = workArea.Left + ((workArea.Width - w) / 2);
        var top = workArea.Top + ((workArea.Height - h) / 2);
        return new(new(left, top, w, h), Restore: true);
    }

    private static WindowPlacementResult AlmostMaximize(WorkRect workArea)
    {
        var marginX = workArea.Width / 20;
        var marginY = workArea.Height / 20;
        return new(
            new(workArea.Left + marginX, workArea.Top + marginY, workArea.Width - (marginX * 2), workArea.Height - (marginY * 2)),
            Restore: true);
    }

    private static WindowPlacementResult Resize(WorkRect workArea, WorkRect current, double factor)
    {
        var baseW = current.Width > 0 ? current.Width : (workArea.Width * 2) / 3;
        var baseH = current.Height > 0 ? current.Height : (workArea.Height * 2) / 3;
        var w = Math.Clamp((int)Math.Round(baseW * factor), 240, workArea.Width);
        var h = Math.Clamp((int)Math.Round(baseH * factor), 180, workArea.Height);
        var centerX = current.Left + (baseW / 2);
        var centerY = current.Top + (baseH / 2);
        var left = Math.Clamp(centerX - (w / 2), workArea.Left, workArea.Left + workArea.Width - w);
        var top = Math.Clamp(centerY - (h / 2), workArea.Top, workArea.Top + workArea.Height - h);
        return new(new(left, top, w, h), Restore: true);
    }
}

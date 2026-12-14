using System.Globalization;
using Flash.Design;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.Input.KeyboardAndMouse;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.UiTests;

/// <summary>The look step: the panel's parts measured against the tokens, on screen.</summary>
public sealed partial class RealAppScenarios
{
    // Physical pixels a measured edge may differ from token x scale: rounding at the scale only.
    private const int BoundsTolerancePx = 1;

    // Per channel, for an opaque token fill: measured once on this PC at 100 %, dark theme, DWM
    // composition moves it by 1 (the selected fill #322F2D for #33302D over a dark desktop, exact over
    // a light one); it never widens.
    private const int ColorTolerance = 1;

    // Per channel, for the pixel just outside the panel against one farther out: the system's window
    // shadow darkens it by 1 over a light background and by 2 over a dark one (#F0F0F0 against
    // #EFEFEF, #161616 against #181818), measured once on this PC; a drawn border differs by far more.
    private const int ShadowTolerance = 2;

    // Per channel, for a glyph's fullest pixel against its text colour: anti-aliased text never fully
    // covers a pixel at 14 epx, so even a stem stays a little off the colour. Measured on this PC at
    // 100 %, dark theme, over five runs: the title 2 to 4 off (#FBFBFB to #FDFDFD for #FFFFFF), the
    // kind label 2 to 3 (#BAB5B1 to #BBB6B1 for #BDB8B3); it never widens.
    private const int GlyphTolerance = 4;

    private const string NoResultsQuery = "zzzz";

    internal sealed class Look(double scale, RECT panel)
    {
        public List<string> Failures { get; } = [];

        public List<string> Notes { get; } = [];

        public double Scale { get; } = scale;

        public RECT Panel { get; } = panel;

        public int Px(double epx) => (int)Math.Round(epx * Scale, MidpointRounding.AwayFromZero);

        public void Equal(string what, int expected, int actual)
        {
            if (Math.Abs(expected - actual) > BoundsTolerancePx)
            {
                Failures.Add($"{what} {actual} px, token {expected} px");
            }
        }

        public void AtLeast(string what, int minimum, int actual)
        {
            if (actual + BoundsTolerancePx < minimum)
            {
                Failures.Add($"{what} {actual} px < token {minimum} px");
            }
        }

        public void Color(string what, uint expected, uint actual) => Within(what, expected, actual, ColorTolerance);

        public void Glyph(string what, uint expected, uint actual) => Within(what, expected, actual, GlyphTolerance);

        public void Edge(string what, uint expected, uint actual) => Within(what, expected, actual, ShadowTolerance);

        private void Within(string what, uint expected, uint actual, int tolerance)
        {
            static int Channel(uint c, int shift) => (int)((c >> shift) & 0xFF);
            var off = Math.Max(Math.Abs(Channel(expected, 16) - Channel(actual, 16)),
                Math.Max(Math.Abs(Channel(expected, 8) - Channel(actual, 8)), Math.Abs(Channel(expected, 0) - Channel(actual, 0))));
            if (off > tolerance)
            {
                Failures.Add($"{what} #{actual:X6}, token #{expected:X6} (off by {off})");
            }
        }
    }

    // Bounds of every part against the tokens times the monitor's scale, one pixel per colour role,
    // the border, focus after a press on the footer button, no popup after select-all; screenshots
    // of each state for the owner.
    private static unsafe string LookMatchesTokens(AppUnderTest app)
    {
        var uia = new UiaReader();
        var shape = app.Lines().FirstOrDefault(l => l.StartsWith("window ", StringComparison.Ordinal));
        Assert.True(shape is not null, "no window line in the timing file");
        var dark = AppUnderTest.Field(shape!, "theme") == "dark";
        Assert.True(AppUnderTest.Field(shape!, "hc") == "0", "high contrast is on; its look is the attended step's");
        System.Drawing.Point home;
        _ = PInvoke.GetCursorPos(&home);
        var shots = Environment.GetEnvironmentVariable("FLASH_UI_SHOTS");
        var theme = dark ? "dark" : "light";
        // A plain window of the test's own behind the panel, so the pixels around the panel are known
        // to be one colour and the border check reads them, not whatever the desktop shows. The panel
        // opens on the monitor under the pointer, so the pointer goes to the primary monitor first
        // (its top-left corner is 0,0): on the second monitor of this PC the backdrop window was not
        // behind the panel in one run, and a step must not depend on where the pointer was left.
        var spot = new RECT { left = 0, top = 0, right = 1, bottom = 1 };
        var info = new MONITORINFO { cbSize = (uint)sizeof(MONITORINFO) };
        Assert.True(PInvoke.GetMonitorInfo(PInvoke.MonitorFromRect(&spot, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTOPRIMARY), &info), "the primary monitor was not read");
        KeySender.PointerTo(info.rcWork.left + 10, info.rcWork.top + 10);
        System.Drawing.Point cursorNow;
        _ = PInvoke.GetCursorPos(&cursorNow);
        var paintBefore = Pids("mspaint");
        var clicked = false;
        try
        {
            using var backdrop = TestWindow.Covering(info.rcWork.left, info.rcWork.top, info.rcWork.right - info.rcWork.left, info.rcWork.bottom - info.rcWork.top);
            Assert.True(backdrop.BringToFront(), "the test's backdrop window did not come to the front");

            // The empty search row.
            ShowFocused(app, uia);
            var window = app.PanelWindow;
            var scale = PInvoke.GetDpiForWindow(window) / 96.0;
            Thread.Sleep(300);
            var search = uia.Bounds(window, "flash.panel");
            Assert.True(search is not null, "flash.panel has no bounds");
            Shot(shots, $"{theme}-empty", search!.Value);

            KeySender.Type(PaintQuery);
            Assert.True(WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 1 } r && r[0].Name == "Paint" && r[0].Selected ? "yes" : null) is not null, "no selected Paint row for the look step");
            // The pointer is parked outside the panel so no row shows its hover state by accident.
            var panelNow = uia.Bounds(window, "flash.panel")!.Value;
            KeySender.PointerTo(panelNow.left - 40, panelNow.top - 40);
            Thread.Sleep(300);
            var look = new Look(scale, uia.Bounds(window, "flash.panel")!.Value);
            look.Notes.Add($"cursor=({cursorNow.X},{cursorNow.Y}) backdrop=({info.rcWork.left},{info.rcWork.top})-({info.rcWork.right},{info.rcWork.bottom})");
            if (uia.WindowBounds(window) is { } outer)
            {
                look.Notes.Add($"window=({outer.left},{outer.top})-({outer.right},{outer.bottom}) panel=({look.Panel.left},{look.Panel.top})-({look.Panel.right},{look.Panel.bottom})");
            }
            MeasureBounds(look, uia, window);
            var rows = uia.RowBounds(window, "flash.results");
            // The panel with a margin of what is behind it: corners, edge and shadow, for the owner's eye.
            Shot(shots, $"{theme}-edges", new RECT { left = look.Panel.left - look.Px(L.ContentInset), top = look.Panel.top - look.Px(L.ContentInset), right = look.Panel.right + look.Px(L.ContentInset), bottom = look.Panel.bottom + look.Px(L.ContentInset) });
            var selectedShot = Screens.Capture(look.Panel);
            Shot(shots, $"{theme}-pai-selected", look.Panel, selectedShot);
            MeasureColors(look, uia, window, rows, selectedShot, dark);

            // Hover: the pointer over row 1, which is not selected.
            KeySender.PointerTo((rows[1].left + rows[1].right) / 2, (rows[1].top + rows[1].bottom) / 2);
            Thread.Sleep(300);
            var hovered = Screens.Capture(look.Panel);
            Shot(shots, $"{theme}-hovered", look.Panel, hovered);
            var hoverAt = (rows[1].left + look.Px((L.ContentInset - L.RowInset) / 2), (rows[1].top + rows[1].bottom) / 2);
            look.Color("hovered row fill", Token(FlashTokens.Color.Fill.Hover, dark), hovered.Rgb(hoverAt.Item1, hoverAt.Item2));
            KeySender.PointerTo(look.Panel.left - 40, look.Panel.top - 40);
            Thread.Sleep(150);

            // No results.
            _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_A);
            KeySender.Type(NoResultsQuery);
            Assert.True(WaitFor(() => uia.NameOf(window, "flash.status") == "No results" ? "yes" : null) is not null, "\"zzzz\" did not show \"No results\"");
            Thread.Sleep(300);
            Shot(shots, $"{theme}-no-results", uia.Bounds(window, "flash.panel")!.Value);

            // Last, because the press may open Paint: the focus stays in the field during a press on the
            // footer button, and select-all opens no popup.
            _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_A);
            KeySender.Type(PaintQuery);
            Assert.True(WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 0 } r && r[0].Name == "Paint" ? "yes" : null) is not null, "no Paint row for the focus check");
            clicked = MeasureFocus(look, uia, app, window);
            if (!app.PanelCloaked() && app.PanelInFront())
            {
                HideWithEscape(app);
            }

            Assert.True(look.Failures.Count == 0, "the look differs from the tokens: " + string.Join("; ", look.Failures) + " | " + string.Join(' ', look.Notes));
            return string.Create(CultureInfo.InvariantCulture, $"theme={theme} scale={scale:F2} {string.Join(' ', look.Notes)}");
        }
        finally
        {
            _ = PInvoke.SetCursorPos(home.X, home.Y);
            // The click opens Paint a moment later, through the shell: the Paint that comes to the front
            // and did not run before is the one this step started, and only that one is closed.
            var watch = System.Diagnostics.Stopwatch.StartNew();
            var opened = 0;
            while (clicked && opened == 0 && watch.Elapsed < TimeSpan.FromSeconds(5))
            {
                var pid = (int)ForegroundPid();
                if (ForegroundProcessName() == "mspaint" && !paintBefore.Contains(pid))
                {
                    opened = pid;
                }
                Thread.Sleep(50);
            }
            if (opened != 0)
            {
                Console.WriteLine("look_matches_tokens: " + CloseStarted([opened], "mspaint"));
            }
            else if (clicked)
            {
                Console.WriteLine("look_matches_tokens: no new Paint came to the front; nothing was closed");
            }
        }
    }

    internal static void MeasureBounds(Look look, UiaReader uia, HWND window)
    {
        var p = look.Panel;
        var width = look.Px(L.Width);
        RECT? Of(string id)
        {
            var r = uia.Bounds(window, id);
            if (r is null)
            {
                look.Failures.Add($"{id} not found");
            }
            return r;
        }
        int Left(RECT r) => r.left - p.left;
        int RightGap(RECT r) => p.right - r.right;
        static int H(RECT r) => r.bottom - r.top;
        static int W(RECT r) => r.right - r.left;

        look.Equal("panel width", width, W(p));
        if (Of("flash.search") is { } search)
        {
            look.Equal("search row height", look.Px(L.SearchHeight), H(search));
        }
        if (Of("flash.search.mark") is { } mark)
        {
            look.Equal("search mark width", look.Px(L.SearchIconSize), W(mark));
            look.Equal("search mark height", look.Px(L.SearchIconSize), H(mark));
            look.Equal("search mark left", look.Px(L.ContentInset), Left(mark));
        }
        if (Of("flash.query") is { } query)
        {
            look.Equal("field left", look.Px(L.TitleInset), Left(query));
            look.Equal("field height", look.Px(L.SearchFieldHeight), H(query));
        }
        var top = Of("flash.divider.top");
        var bottom = Of("flash.divider.bottom");
        if (top is { } t)
        {
            look.Equal("top divider height", look.Px(L.DividerWidth), H(t));
        }
        if (bottom is { } b)
        {
            look.Equal("bottom divider height", look.Px(L.DividerWidth), H(b));
        }
        if (Of("flash.header") is { } header)
        {
            if (top is { } t2)
            {
                look.Equal("header top", t2.bottom + look.Px(L.ListTopPadding), header.top);
            }
            look.Equal("header left", look.Px(L.ContentInset), Left(header));
            look.Equal("header height", look.Px(L.SectionHeaderHeight), H(header));
        }
        var rows = uia.RowBounds(window, "flash.results");
        if (rows.Count == 0)
        {
            look.Failures.Add("no rows");
        }
        foreach (var (row, i) in rows.Select((r, i) => (r, i)))
        {
            look.Equal($"row {i} height", look.Px(L.RowHeight), H(row));
            look.Equal($"row {i} left", look.Px(L.RowInset), Left(row));
            look.Equal($"row {i} right gap", look.Px(L.RowInset), RightGap(row));
        }
        var icons = uia.RowParts(window, "flash.results", "flash.row.icon");
        var titles = uia.RowParts(window, "flash.results", "flash.row.title");
        var kinds = uia.RowParts(window, "flash.results", "flash.row.kind");
        for (var i = 0; i < rows.Count; i++)
        {
            if (i >= icons.Count || icons[i] is not { } icon || i >= titles.Count || titles[i] is not { } title || i >= kinds.Count || kinds[i] is not { } kind)
            {
                look.Failures.Add($"row {i}: a part (icon, title or kind label) was not found");
                continue;
            }
            // A row whose app has no icon (a command) keeps its slot empty, which has no bounds to read.
            if (W(icon) > 0)
            {
                look.Equal($"row {i} icon width", look.Px(L.RowIconSize), W(icon));
                look.Equal($"row {i} icon height", look.Px(L.RowIconSize), H(icon));
                look.Equal($"row {i} icon left", look.Px(L.ContentInset), Left(icon));
            }
            else if (i == 0)
            {
                look.Failures.Add("row 0 (Paint) has no icon");
            }
            look.Equal($"row {i} title left", look.Px(L.TitleInset), Left(title));
            // The Ctrl+digit column is kept on every row, so the kind label ends a number gap before it.
            look.Equal($"row {i} kind label right gap", look.Px(L.ContentInset + FlashTokens.Space.S + L.RowKeycapWidth), RightGap(kind));
        }
        if (rows.Count > 0 && bottom is { } b2)
        {
            look.Equal("last row to bottom divider", look.Px(FlashTokens.Space.S), b2.top - rows[^1].bottom);
        }
        if (Of("flash.footer") is { } footer)
        {
            look.Equal("footer height", look.Px(L.FooterHeight), H(footer));
        }
        if (Of("flash.footer.mark") is { } footerMark)
        {
            look.Equal("footer mark width", look.Px(L.FooterMarkSize), W(footerMark));
            look.Equal("footer mark height", look.Px(L.FooterMarkSize), H(footerMark));
            look.Equal("footer mark left", look.Px(L.ContentInset), Left(footerMark));
        }
        if (Of("flash.footer.primary") is { } primary)
        {
            look.Equal("footer button height", look.Px(L.FooterButtonHeight), H(primary));
            if (Of("flash.footer.separator") is { } separator)
            {
                look.Equal("footer separator width", look.Px(L.DividerWidth), W(separator));
                look.Equal("footer separator height", look.Px(Flash.Design.FlashTokens.Space.L), H(separator));
                // The row's Ctrl+Enter words, when its list names them, sit between the button and the separator.
                if (uia.Bounds(window, "flash.footer.alternate") is { } alternate)
                {
                    look.Equal("footer button to alternate", look.Px(Flash.Kit.Launcher.LauncherLayout.FooterAlternateGap), alternate.left - primary.right);
                    look.Equal("footer alternate to separator", look.Px(Flash.Kit.Launcher.LauncherLayout.FooterSeparatorGap), separator.left - alternate.right);
                }
                else
                {
                    look.Equal("footer button to separator", look.Px(Flash.Kit.Launcher.LauncherLayout.FooterSeparatorGap), separator.left - primary.right);
                }
            }
            else
            {
                look.Failures.Add("flash.footer.separator not found");
            }
        }
        if (Of("flash.footer.actions") is { } actions)
        {
            look.Equal("actions button height", look.Px(L.FooterButtonHeight), H(actions));
            look.Equal("actions button right gap", look.Px(L.ContentInset), RightGap(actions));
        }
        else
        {
            look.Failures.Add("flash.footer.actions not found");
        }
        if (Of("flash.footer.keycap") is { } keycap)
        {
            look.Equal("keycap height", look.Px(L.KeycapHeight), H(keycap));
            look.AtLeast("keycap width", look.Px(L.KeycapMinWidth), W(keycap));
        }
    }

    internal static void MeasureColors(Look look, UiaReader uia, HWND window, IReadOnlyList<RECT> rows, Screens shot, bool dark)
    {
        if (rows.Count < 2)
        {
            look.Failures.Add("fewer than two rows for the colour samples");
            return;
        }
        // Between the row frame's edge and its icon: fill only, no glyph, clear of the rounded corner.
        var fillX = rows[0].left + look.Px((L.ContentInset - L.RowInset) / 2);
        look.Color("selected row fill", Token(FlashTokens.Color.Fill.Selected, dark), shot.Rgb(fillX, (rows[0].top + rows[0].bottom) / 2));
        if (uia.Bounds(window, "flash.footer.keycap") is { } keycap)
        {
            // Inside the border, in the padding left of the glyph.
            look.Color("keycap fill", Token(FlashTokens.Color.Fill.Keycap, dark), shot.Rgb(keycap.left + look.Px(L.DividerWidth) + look.Px(FlashTokens.Space.Xs / 2), (keycap.top + keycap.bottom) / 2));
        }
        if (uia.Bounds(window, "flash.divider.top") is { } divider)
        {
            look.Color("divider", Token(FlashTokens.Color.Stroke.Divider, dark), shot.Rgb((divider.left + divider.right) / 2, divider.top));
        }
        var titles = uia.RowParts(window, "flash.results", "flash.row.title");
        var kinds = uia.RowParts(window, "flash.results", "flash.row.kind");
        if (titles.Count > 0 && titles[0] is { } titleArea)
        {
            // The glyph pixel farthest from the fill is the text colour where a stem covers it fully.
            var title = dark ? shot.Lightest(titleArea) : shot.Darkest(titleArea);
            look.Glyph("selected title glyph", Token(FlashTokens.Color.Text.OnSelection, dark), title);
        }
        if (kinds.Count > 1 && kinds[1] is { } kindArea)
        {
            var kind = dark ? shot.Lightest(kindArea) : shot.Darkest(kindArea);
            look.Glyph("kind label glyph", Token(FlashTokens.Color.Text.Secondary, dark), kind);
        }

        // No border: the pixel just outside the panel's left edge is the one a little farther out, and
        // the panel's own outermost pixel is the material beside it. Windows draws its border on the
        // window's own edge pixels (a 1 px column of 47 against the material's 24 when the border
        // colour is left unset), so the outside reading alone never saw it.
        var p = look.Panel;
        var wide = Screens.Capture(new RECT { left = p.left - 12, top = p.top, right = p.left + 3, bottom = p.bottom });
        var midY = (p.top + p.bottom) / 2;
        var edge = wide.Rgb(p.left - 1, midY);
        var away = wide.Rgb(p.left - 10, midY);
        var rim = wide.Rgb(p.left, midY);
        var inner = wide.Rgb(p.left + 2, midY);
        look.Notes.Add($"edge=#{edge:X6} away=#{away:X6} rim=#{rim:X6} inner=#{inner:X6}");
        look.Edge("pixel outside the panel edge (no border)", away, edge);
        look.Edge("the panel's own edge pixel (no border drawn on it)", inner, rim);

        // The material behind the header text, read where no glyph is: reported, not gated (no tint
        // token is fixed yet, so the contrast on the material has no measured floor to meet).
        if (uia.Bounds(window, "flash.header") is { } header)
        {
            var behind = shot.Rgb(p.left + look.Px(L.ContentInset / 2), (header.top + header.bottom) / 2);
            var ratio = Contrast(Token(FlashTokens.Color.Text.Secondary, dark), behind);
            look.Notes.Add(string.Create(CultureInfo.InvariantCulture, $"material=#{behind:X6} secondary_contrast={ratio:F2}"));
        }
    }

    // A press on the footer button keeps the focus in the field, and its release on the button is the
    // click, which opens the selected Paint like Enter (the caller closes that Paint by its process).
    // Select-all opens no popup in Flash's process. Returns whether the click happened.
    private static bool MeasureFocus(Look look, UiaReader uia, AppUnderTest app, HWND window)
    {
        _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_A);
        Thread.Sleep(300);
        var popups = PopupsOf(app);
        if (popups > 0)
        {
            look.Failures.Add($"{popups} popup window(s) in Flash's process after select-all");
        }
        if (uia.Bounds(window, "flash.footer.primary") is not { } primary)
        {
            look.Failures.Add("flash.footer.primary not found for the focus check");
            return false;
        }
        KeySender.PointerTo((primary.left + primary.right) / 2, (primary.top + primary.bottom) / 2);
        Thread.Sleep(100);
        KeySender.LeftButton(down: true);
        Thread.Sleep(150);
        var focused = uia.FocusedAutomationId();
        KeySender.LeftButton(down: false);
        KeySender.PointerTo(look.Panel.left - 40, look.Panel.top - 40);
        if (focused != "flash.query")
        {
            look.Failures.Add($"during a press on the footer button the focus is on [{focused}], not flash.query");
        }
        // The press is a click on the primary action, which opens the selected row like Enter.
        Assert.True(WaitFor(() => app.PanelCloaked() ? "yes" : null) is not null, "the footer button's click did not act like Enter (the panel is still shown)");
        return true;
    }

    // Visible top-level windows of Flash's process other than the panel and the owner window.
    private static unsafe int PopupsOf(AppUnderTest app)
    {
        var count = 0;
        var after = HWND.Null;
        var owner = app.OwnerWindow();
        while (true)
        {
            after = PInvoke.FindWindowEx(HWND.Null, after, (PCWSTR)null, (PCWSTR)null);
            if (after.IsNull)
            {
                return count;
            }
            uint pid;
            _ = PInvoke.GetWindowThreadProcessId(after, &pid);
            if (pid == app.Pid && after != app.PanelWindow && after != owner && PInvoke.IsWindowVisible(after) && !Cloaked(after))
            {
                count++;
            }
        }
    }

    private static unsafe bool Cloaked(HWND window)
    {
        uint cloaked;
        return PInvoke.DwmGetWindowAttribute(window, Windows.Win32.Graphics.Dwm.DWMWINDOWATTRIBUTE.DWMWA_CLOAKED, &cloaked, sizeof(uint)).Succeeded && cloaked != 0;
    }

    // The theme the panel was built in, from its window line.
    private static string ThemeOf(AppUnderTest app) =>
        app.Lines().FirstOrDefault(l => l.StartsWith("window ", StringComparison.Ordinal)) is { } line && AppUnderTest.Field(line, "theme") is { } theme ? theme : "unknown";

    private static uint Token(ThemedColor role, bool dark) => dark ? role.Dark : role.Light;

    // The contrast ratio of two sRGB colours as the accessibility guidelines define it.
    private static double Contrast(uint a, uint b)
    {
        static double Lin(uint c, int shift)
        {
            var v = ((c >> shift) & 0xFF) / 255.0;
            return v <= 0.04045 ? v / 12.92 : Math.Pow((v + 0.055) / 1.055, 2.4);
        }
        static double Lum(uint c) => (0.2126 * Lin(c, 16)) + (0.7152 * Lin(c, 8)) + (0.0722 * Lin(c, 0));
        var (hi, lo) = (Math.Max(Lum(a), Lum(b)), Math.Min(Lum(a), Lum(b)));
        return (hi + 0.05) / (lo + 0.05);
    }

    // Saved only when the recipe names a folder; the owner compares them with the Mac app.
    internal static void Shot(string? folder, string name, RECT area, Screens? already = null)
    {
        if (string.IsNullOrEmpty(folder))
        {
            return;
        }
        (already ?? Screens.Capture(area)).SavePng(Path.Combine(folder, name + ".png"));
    }
}

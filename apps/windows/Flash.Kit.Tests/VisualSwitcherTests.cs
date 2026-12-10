using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class VisualSwitcherTests
{
    private sealed class FakeVisualSwitcherDriver : IVisualSwitcherDriver
    {
        public List<VisualWindowCard> Windows { get; } = [];
        public List<VisualWindowCard> ActivatedCards { get; } = [];
        public int ClearThumbnailsCount { get; private set; }
        public int SyncThumbnailsCount { get; private set; }

        public IReadOnlyList<VisualWindowCard> EnumerateWindows(nint excludeHwnd) =>
            Windows.Where(w => w.Hwnd != excludeHwnd).ToList();

        public bool ActivateWindow(VisualWindowCard card)
        {
            ActivatedCards.Add(card);
            return true;
        }

        public void SyncThumbnails(nint hostHwnd, IReadOnlyList<ThumbnailPlacement> placements) =>
            SyncThumbnailsCount++;

        public void ClearThumbnails() => ClearThumbnailsCount++;
    }

    private sealed class FakeVisualSwitcherHost : IVisualSwitcherHost
    {
        public int RenderCount { get; private set; }
        public void RenderOverlay() => RenderCount++;
    }

    [Fact]
    public void Alt_tab_defaults_to_second_card_when_multiple_windows_exist()
    {
        var host = new FakeVisualSwitcherHost();
        var driver = new FakeVisualSwitcherDriver();
        var model = new VisualSwitcherModel();

        // 0 windows => -1
        model.Open(driver, excludeHwnd: 0, host);
        Assert.Equal(-1, model.SelectedIndex);
        Assert.Null(model.SelectedCard);

        // 1 window => 0
        driver.Windows.Add(new VisualWindowCard(101, "Terminal", "WindowsTerminal", false, true, 0));
        model.Open(driver, excludeHwnd: 0, host);
        Assert.Equal(0, model.SelectedIndex);
        Assert.Equal((nint)101, model.SelectedCard?.Hwnd);

        // >= 2 windows => 1 (previous window)
        driver.Windows.Add(new VisualWindowCard(202, "Browser", "msedge", false, false, 0));
        driver.Windows.Add(new VisualWindowCard(303, "Editor", "Code", true, false, 1));
        model.Open(driver, excludeHwnd: 0, host);
        Assert.Equal(1, model.SelectedIndex);
        Assert.Equal((nint)202, model.SelectedCard?.Hwnd);
    }

    [Fact]
    public void Live_search_matches_turkish_case_and_diacritics_insensitively()
    {
        var host = new FakeVisualSwitcherHost();
        var driver = new FakeVisualSwitcherDriver();
        driver.Windows.Add(new VisualWindowCard(1, "Çağrı Merkezi Raporu", "Teams", false, true, 0));
        driver.Windows.Add(new VisualWindowCard(2, "İstanbul Finans Tablosu", "EXCEL", false, false, 0));
        driver.Windows.Add(new VisualWindowCard(3, "Şifre Yöneticisi Kasası", "Bitwarden", false, false, 0));
        driver.Windows.Add(new VisualWindowCard(4, "Güneş ve Öğrenci Notları", "Obsidian", false, false, 0));

        var model = new VisualSwitcherModel();
        model.Open(driver, 0, host);

        model.SetQuery("cagri", host);
        Assert.Single(model.FilteredCards);
        Assert.Equal((nint)1, model.FilteredCards[0].Hwnd);

        model.SetQuery("istanbul", host);
        Assert.Single(model.FilteredCards);
        Assert.Equal((nint)2, model.FilteredCards[0].Hwnd);

        model.SetQuery("ISTANBUL", host);
        Assert.Single(model.FilteredCards);
        Assert.Equal((nint)2, model.FilteredCards[0].Hwnd);

        model.SetQuery("sifre", host);
        Assert.Single(model.FilteredCards);
        Assert.Equal((nint)3, model.FilteredCards[0].Hwnd);

        model.SetQuery("gunes ogrenci", host);
        Assert.Single(model.FilteredCards);
        Assert.Equal((nint)4, model.FilteredCards[0].Hwnd);

        // Clearing query restores all windows and Alt-Tab 2nd-card selection
        model.SetQuery(string.Empty, host);
        Assert.Equal(4, model.FilteredCards.Count);
        Assert.Equal(1, model.SelectedIndex);
    }

    [Fact]
    public void Navigates_2d_grid_with_arrows_tab_and_quick_digits()
    {
        var host = new FakeVisualSwitcherHost();
        var driver = new FakeVisualSwitcherDriver();
        for (var i = 1; i <= 5; i++)
        {
            driver.Windows.Add(new VisualWindowCard(i, $"Window {i}", "App", false, i == 1, 0));
        }

        var model = new VisualSwitcherModel();
        model.Open(driver, 0, host);
        Assert.Equal(1, model.SelectedIndex);

        // Down in 3-column grid: 1 -> 4
        model.MoveSelection(VisualSwitcherDirection.Down, columns: 3, host);
        Assert.Equal(4, model.SelectedIndex);

        // Up: 4 -> 1
        model.MoveSelection(VisualSwitcherDirection.Up, columns: 3, host);
        Assert.Equal(1, model.SelectedIndex);

        // Right: 1 -> 2, Left: 2 -> 1
        model.MoveSelection(VisualSwitcherDirection.Right, columns: 3, host);
        Assert.Equal(2, model.SelectedIndex);
        model.MoveSelection(VisualSwitcherDirection.Left, columns: 3, host);
        Assert.Equal(1, model.SelectedIndex);

        // Tab wraps at end; Shift+Tab wraps at start
        Assert.True(model.SelectQuickDigit(5, host));
        Assert.Equal(4, model.SelectedIndex);
        model.MoveSelection(VisualSwitcherDirection.Next, columns: 3, host);
        Assert.Equal(0, model.SelectedIndex);
        model.MoveSelection(VisualSwitcherDirection.Previous, columns: 3, host);
        Assert.Equal(4, model.SelectedIndex);

        // Out-of-bounds quick digits return false and preserve selection
        Assert.False(model.SelectQuickDigit(0, host));
        Assert.False(model.SelectQuickDigit(6, host));
        Assert.False(model.SelectQuickDigit(10, host));
        Assert.Equal(4, model.SelectedIndex);
    }

    [Fact]
    public void Activation_clears_thumbnails_logs_stay_privacy_safe_and_shortcut_is_conflict_free()
    {
        var host = new FakeVisualSwitcherHost();
        var driver = new FakeVisualSwitcherDriver();
        driver.Windows.Add(new VisualWindowCard(10, "Confidential M&A Deck - TopSecret", "POWERPNT", false, true, 0));
        driver.Windows.Add(new VisualWindowCard(20, "Private Salary Sheet 2026", "EXCEL", IsMinimized: true, IsForeground: false, 0));

        var model = new VisualSwitcherModel();
        model.Open(driver, 0, host);
        Assert.Equal(1, model.SelectedIndex);

        // Activate selected (minimized) window
        var ok = model.ActivateSelected(driver, host);
        Assert.True(ok);
        Assert.False(model.IsVisible);
        Assert.True(model.LastActivated);
        Assert.Single(driver.ActivatedCards);
        Assert.Equal((nint)20, driver.ActivatedCards[0].Hwnd);
        Assert.True(driver.ActivatedCards[0].IsMinimized);
        Assert.Equal(1, driver.ClearThumbnailsCount);

        // Negative privacy test: logs and summary MUST NOT leak window titles or process names
        var logLine = model.FormatLogLine();
        var summary = model.FormatSummary();
        Assert.Contains("visual_switcher", logLine, StringComparison.Ordinal);
        Assert.Contains("total=2", logLine, StringComparison.Ordinal);
        Assert.Contains("activated=True", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("Confidential", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("Salary", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("POWERPNT", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("EXCEL", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("Salary", summary, StringComparison.OrdinalIgnoreCase);

        // Shutdown clears thumbnails cleanly
        model.Shutdown(driver);
        Assert.False(model.IsVisible);
        Assert.Equal(2, driver.ClearThumbnailsCount);

        // Action mapping & conflict-free Ctrl+Alt+X shortcut
        var actions = VisualSwitcherAction.CreateRowActions();
        Assert.Equal(2, actions.Count);
        Assert.Equal(VisualSwitcherActionKind.ToggleOverlay, VisualSwitcherAction.Match(actions[0]));
        Assert.Equal(VisualSwitcherActionKind.NextWindow, VisualSwitcherAction.Match(actions[1]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('X', Primary: true, Shift: false, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
            CameraMirrorAction.ToggleShortcut,
            BatteryHealthAction.ToggleShortcut,
            VideoToolsAction.ToggleShortcut,
            BluetoothHudAction.ToggleShortcut,
            AutoThemeAction.CreateRowActions()[0].Shortcut,
            AmbientNoiseAction.CreateRowActions()[0].Shortcut,
            QuickChecklistAction.CreateRowActions()[0].Shortcut,
            WorldClockAction.CreateRowActions()[0].Shortcut,
            ScreenDrawAction.CreateRowActions()[0].Shortcut,
            TeleprompterAction.CreateRowActions()[0].Shortcut,
            BreakCurtainAction.CreateRowActions()[0].Shortcut,
            CleanKeyboardAction.CreateRowActions()[0].Shortcut,
        };
        Assert.DoesNotContain(toggleShortcut, otherShortcuts);
    }
}

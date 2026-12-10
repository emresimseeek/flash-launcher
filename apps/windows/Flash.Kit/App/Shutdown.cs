namespace Flash.Kit.App;

/// <summary>What quitting releases; the app implements it, the tests fake it.</summary>
public interface IQuitSteps
{
    /// <summary>File search first: every folder watch disposed, then the change funnel drained (bounded),
    /// so the core is freed only after its last batch went in.</summary>
    void StopFiles();

    /// <summary>The settings, What's New and welcome windows, their models dropped; a recording cancelled.</summary>
    void CloseWindows();

    /// <summary>Quitting marked for the key thread (an expansion not started drops itself), then the key
    /// watcher stopped: its registration removed and its thread ended.</summary>
    void StopKeyWatcher();

    /// <summary>The clipboard thread's queue drained, a pending restore flushed, then the thread ended;
    /// then the capture worker and the password-field thread.</summary>
    void StopClipboard();

    /// <summary>Every command hotkey unregistered.</summary>
    void ReleaseCommandHotkeys();

    /// <summary>The actions panel closed.</summary>
    void CloseActionsPanel();

    /// <summary>UnregisterHotKey.</summary>
    void ReleaseHotkey();

    /// <summary>NIM_DELETE.</summary>
    void RemoveTrayIcon();

    /// <summary>Package events and the folder watchers.</summary>
    void StopWatchers();

    /// <summary>Cancel and join the catalog, icon and launch workers, each with a bounded wait.</summary>
    void StopWorkers();

    /// <summary>The search session's result block.</summary>
    void DropBlock();

    /// <summary>The acrylic controller.</summary>
    void ReleaseBackdrop();

    /// <summary>Session notifications off, then the owner window destroyed.</summary>
    void CloseOwnerWindow();

    /// <summary>The core, which joins its own threads.</summary>
    void DisposeCore();

    /// <summary>The log, after its last line and after the core is freed.</summary>
    void ShutdownLog();

    /// <summary>Ends the application.</summary>
    void Exit();
}

/// <summary>
/// The quit order. The core is freed before the log stops, because the log is process-wide and its
/// shutdown stops it for every later line, the core's included; the log stops last of the resources.
/// Every step runs even when an earlier one throws: quitting, or the session ending, is best effort.
/// </summary>
public static class Shutdown
{
    /// <summary>Runs every step in order; returns how many threw.</summary>
    public static int Run(IQuitSteps steps)
    {
        var failed = 0;
        void Step(Action step)
        {
            try
            {
                step();
            }
            catch (Exception)
            {
                // Best effort: the next step still runs, and the count is the only record (the log
                // may already be gone).
                failed++;
            }
        }

        Step(steps.StopFiles);
        Step(steps.CloseWindows);
        Step(steps.StopKeyWatcher);
        Step(steps.StopClipboard);
        Step(steps.ReleaseCommandHotkeys);
        Step(steps.CloseActionsPanel);
        Step(steps.ReleaseHotkey);
        Step(steps.RemoveTrayIcon);
        Step(steps.StopWatchers);
        Step(steps.StopWorkers);
        Step(steps.DropBlock);
        Step(steps.ReleaseBackdrop);
        Step(steps.CloseOwnerWindow);
        Step(steps.DisposeCore);
        Step(steps.ShutdownLog);
        Step(steps.Exit);
        return failed;
    }
}

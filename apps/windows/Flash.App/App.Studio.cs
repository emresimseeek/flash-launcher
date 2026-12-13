using Flash.Kit.Actions;
using Flash.Kit.Look;
using Flash.Kit.Settings;
using Flash.Kit.Studio;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// Milestone M7 Studio integration on Windows: Theme Studio &amp; <c>.flashtheme</c> live multi-window recoloring,
/// Opt-In Root Search Widgets, Scheduled Encrypted Backups, BYO-Folder Sync, and Cloud Sync Client-Side E2EE.
/// Passphrases, recovery keys, and private file paths are never logged.
/// </summary>
public partial class App
{
    private StudioController? _studio;

    private void StartStudio()
    {
        if (_core is null)
        {
            return;
        }
        _studio = new StudioController(
            new CoreStudio(new CoreClient(_core)),
            new StudioDesktop(this),
            line => ((IActionHost)this).SetActionStatus(line));
        _ = _studio.Refresh();
        ReportBatteryAndCheckBackupSchedule();
    }

    private void OnStudioChangedEvent()
    {
        if (_studio is null)
        {
            return;
        }
        _ = _studio.OnCoreChanged();
        _settings?.OnSettingsChanged("theme_studio");
        _settings?.OnSettingsChanged("widgets");
        _settings?.OnSettingsChanged("backup");
        _settings?.OnSettingsChanged("byo_sync");
        _settings?.OnSettingsChanged("sync_e2ee");
    }

    private void OnStudioSettingsChanged(string section)
    {
        if (_studio is null)
        {
            return;
        }
        _ = _studio.Refresh();
        if (section == "theme_studio")
        {
            ApplyAppearance();
        }
        _settings?.OnSettingsChanged(section);
    }

    private static bool IsStudioSection(string section) =>
        section is "theme_studio" or "widgets" or "backup" or "byo_sync" or "sync_e2ee";

    private void ReportBatteryAndCheckBackupSchedule()
    {
        if (_studio is null)
        {
            return;
        }
        try
        {
            var onBattery = Windows.System.Power.PowerManager.PowerSupplyStatus
                == Windows.System.Power.PowerSupplyStatus.NotPresent;
            _ = _studio.SetBatteryState(onBattery);
        }
        catch (Exception)
        {
            // Some desktop/VM environments do not report a battery status; default AC applies.
        }
        _ = _studio.CheckBackupSchedule();
    }

    private void DisposeStudio() => _studio = null;

    private void RunStudioCommand(string name)
    {
        if (_studio is null)
        {
            ((IActionHost)this).SetActionStatus("Flash Studio needs the core, which did not start");
            return;
        }
        switch (name)
        {
            case "studio_themes":
                OpenSettingsWindow(new SettingsTarget(SettingsTarget.ThemeStudioPage, "themes", SettingsFocus.Plugin));
                break;
            case "studio_widgets":
                OpenSettingsWindow(new SettingsTarget(SettingsTarget.ThemeStudioPage, "widgets", SettingsFocus.Plugin));
                break;
            case "studio_backup_now":
                if (_studio.Current.Backup.HasSavedPassphrase)
                {
                    _ = _studio.BackupNow();
                }
                else
                {
                    ((IActionHost)this).SetActionStatus("Save a backup passphrase in Settings › Advanced › Encrypted Backups first.");
                    OpenSettingsWindow(new SettingsTarget(SettingsTarget.AdvancedPage, "backup", SettingsFocus.Plugin));
                }
                break;
            case "studio_byo_sync_now":
                if (!string.IsNullOrWhiteSpace(_studio.Current.ByoSync.Folder))
                {
                    _ = _studio.ByoSyncNow();
                }
                else
                {
                    ((IActionHost)this).SetActionStatus("Choose a BYO-Folder Sync folder in Settings › Advanced first.");
                    OpenSettingsWindow(new SettingsTarget(SettingsTarget.AdvancedPage, "byo_sync", SettingsFocus.Plugin));
                }
                break;
            case "studio_e2ee_settings":
                OpenSettingsWindow(new SettingsTarget(SettingsTarget.AdvancedPage, "sync_e2ee", SettingsFocus.Plugin));
                break;
            default:
                break;
        }
    }

    private void DispatchWidgetOutcome(WidgetActionOutcome outcome)
    {
        switch (outcome.Dispatch)
        {
            case "open_url":
                if (Uri.TryCreate(outcome.Target, UriKind.Absolute, out var uri))
                {
                    ((IActionHost)this).HideForAction();
                    _ = ((IActionPerformers)this).OpenUrl(uri);
                }
                break;
            case "flash_command":
                DispatchWidgetFlashCommand(outcome.Target, outcome.Arg);
                break;
            case "show_scope":
                if (outcome.Target.StartsWith("plugin:", StringComparison.Ordinal))
                {
                    ((IActionHost)this).ShowPluginScope(outcome.Target["plugin:".Length..], openPanel: true, initialText: outcome.Arg);
                }
                break;
            case "system":
                _systemRunner?.Run(outcome.Target, _ => { });
                _ = _studio?.RefreshWidgets();
                break;
            default:
                break;
        }
    }

    private void DispatchWidgetFlashCommand(string target, string arg)
    {
        switch (target)
        {
            case "calendar":
                ((IActionHost)this).HideForAction();
                OpenCalendarWindow(arg);
                break;
            case "notes":
                ((IActionHost)this).HideForAction();
                ((IActionPerformers)this).OpenNotesWindow(arg);
                break;
            case "focus_toggle":
                RunFocusCommand("focus_toggle");
                _ = _studio?.RefreshWidgets();
                break;
            case "ai_chat":
                RunAiCommand("ai_chat");
                break;
            default:
                ((IActionPerformers)this).RunHostTool(target);
                break;
        }
    }

    private sealed class StudioDesktop(App app) : IStudioHost
    {
        public void Copy(string text, Action<string?> done) => ((IActionPerformers)app).CopyText(text, done);

        public void CopyConcealed(string text, Action<string?> done) => ((IActionPerformers)app).CopyConcealed(text, done);

        public void ApplyCustomTheme(CustomThemePalette? palette)
        {
            _ = palette;
            app.ApplyAppearance();
        }

        public void OnWidgetsChanged(WidgetsSnapshot snapshot) => app._window?.UpdateWidgets(snapshot);

        public void DispatchWidgetOutcome(WidgetActionOutcome outcome) => app.DispatchWidgetOutcome(outcome);
    }
}

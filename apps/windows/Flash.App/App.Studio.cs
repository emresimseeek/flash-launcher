using Flash.Kit.Actions;
using Flash.Kit.Look;
using Flash.Kit.Settings;
using Flash.Kit.Studio;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// Studio integration on Windows: Theme Studio &amp; <c>.flashtheme</c> live multi-window recoloring,
/// Opt-In Root Search Widgets, and Cloud Sync Client-Side E2EE.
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
        _settings?.OnSettingsChanged("widgets_layout");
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
        section is "theme_studio" or "widgets" or "widgets_layout" or "sync_e2ee";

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
                OpenSettingsWindow(new SettingsTarget(SettingsTarget.WidgetsPage, "", SettingsFocus.Plugin));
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
                // The widget's seek has no position control on this PC; transport keys go to the current session.
                if (outcome.Target != "media_seek")
                {
                    _systemRunner?.Run(outcome.Target, _ => { });
                }
                _ = _studio?.RefreshWidgets();
                break;
            case "widget_inline":
                RunWidgetInline(outcome.Target, outcome.Arg);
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
            case "ai_chat" or "new_ai_chat":
                RunAiCommand("ai_chat");
                break;
            case "quick_note":
                ((IActionHost)this).HideForAction();
                ((IActionPerformers)this).OpenNotesWindow(arg);
                break;
            case "new_calendar_event":
                ((IActionHost)this).HideForAction();
                OpenCalendarWindow(arg);
                break;
            case "system_monitor":
                ((IActionPerformers)this).RunHostTool("menubar_monitor");
                break;
            case "widget_config":
                OpenWidgetSettings(arg);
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

        public void OnWidgetsChanged(WidgetsSnapshot snapshot) => app.OnWidgetsSnapshot(snapshot);

        public void DispatchWidgetOutcome(WidgetActionOutcome outcome) => app.DispatchWidgetOutcome(outcome);
    }
}

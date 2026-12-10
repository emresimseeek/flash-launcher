using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Automatic Solar/Scheduled Day-Night Theme &amp; Wallpaper Switcher wiring and shutdown cleanup.</summary>
public partial class App
{
    private AutoThemeController? _autoTheme;

    private void AppendAutoThemeActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(AutoThemeAction.CreateRowActions());
    }

    private bool TryRunAutoThemeShortcut(Shortcut shortcut)
    {
        var open = AutoThemeAction.CreateRowActions()[0];
        if (open.Shortcut != shortcut)
        {
            return false;
        }
        RunAutoThemeAction(AutoThemeActionKind.OpenHud);
        return true;
    }

    private bool TryRunAutoThemeAction(RowAction action)
    {
        if (AutoThemeAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunAutoThemeAction(kind);
        return true;
    }

    private void RunAutoThemeAction(AutoThemeActionKind kind)
    {
        _autoTheme ??= new AutoThemeController(
            CreateAutoThemeStore(),
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case AutoThemeActionKind.OpenHud:
                _autoTheme.ToggleHud();
                break;
            case AutoThemeActionKind.ToggleSchedule:
                _autoTheme.ToggleSchedule();
                break;
            case AutoThemeActionKind.ApplyLight:
                _autoTheme.ApplyNow(AutoThemeAppearance.Light);
                break;
            case AutoThemeActionKind.ApplyDark:
                _autoTheme.ApplyNow(AutoThemeAppearance.Dark);
                break;
        }
    }

    private IAutoThemeStore CreateAutoThemeStore() =>
        Program.Switches.MemoryStores
            ? new InMemoryAutoThemeStore()
            : new FileAutoThemeStore(Path.Combine(_paths.Data, "auto-theme.json"));

    private void RestoreAutoThemeOnStartup()
    {
        if (_autoTheme is not null || Program.Switches.MemoryStores)
        {
            return;
        }
        var path = Path.Combine(_paths.Data, "auto-theme.json");
        if (!File.Exists(path))
        {
            return;
        }
        var store = new FileAutoThemeStore(path);
        var config = store.Load();
        if (!config.Enabled || config.Mode == AutoThemeScheduleMode.Manual)
        {
            return;
        }
        _autoTheme = new AutoThemeController(
            store,
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
    }

    private void ApplyAutoThemeAppearance(string? appearance) =>
        _autoTheme?.ApplyAppearance(appearance);

    private void DisposeAutoTheme()
    {
        _autoTheme?.Dispose();
        _autoTheme = null;
    }
}

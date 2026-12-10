using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>File Locksmith ("Who is locking this file?") host wiring and shutdown cleanup.</summary>
public partial class App
{
    private FileLocksmithController? _fileLocksmith;

    private void AppendFileLocksmithActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(FileLocksmithAction.CreateRowActions());
    }

    private bool TryRunFileLocksmithShortcut(Shortcut shortcut)
    {
        if (FileLocksmithAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunFileLocksmithAction(FileLocksmithActionKind.ToggleHud);
        return true;
    }

    private bool TryRunFileLocksmithAction(RowAction action)
    {
        if (FileLocksmithAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunFileLocksmithAction(kind);
        return true;
    }

    private void RunFileLocksmithAction(FileLocksmithActionKind kind)
    {
        _fileLocksmith ??= new FileLocksmithController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case FileLocksmithActionKind.ToggleHud:
                _fileLocksmith.ToggleHud();
                break;
            case FileLocksmithActionKind.RefreshScan:
                _fileLocksmith.RefreshScan();
                break;
        }
    }

    private void ApplyFileLocksmithAppearance(string? appearance) =>
        _fileLocksmith?.ApplyAppearance(appearance);

    private void DisposeFileLocksmith()
    {
        _fileLocksmith?.Dispose();
        _fileLocksmith = null;
    }
}

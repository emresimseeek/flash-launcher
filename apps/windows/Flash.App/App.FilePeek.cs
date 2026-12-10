using Flash.App.FilePeek;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.FilePeek;
using Flash.Kit.FileShelf;

namespace Flash.App;

/// <summary>Quick Peek (Spacebar File Preview) action wiring and shutdown cleanup.</summary>
public partial class App
{
    private FilePeekController? _filePeek;

    private void AppendFilePeekAction(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !FileShelfAction.IsEligibleFileRow(row.Kind, _session.Scope, row.IconKey))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.Add(FilePeekAction.CreateRowAction());
    }

    private bool TryRunFilePeekShortcut(Shortcut shortcut)
    {
        if (shortcut != FilePeekAction.CreateRowAction().Shortcut)
        {
            return false;
        }
        return PeekSelectedFileRow();
    }

    private bool TryRunFilePeekAction(RowAction action)
    {
        if (!FilePeekAction.IsMatch(action))
        {
            return false;
        }
        HideActionsPanel();
        _ = PeekSelectedFileRow();
        return true;
    }

    private bool PeekSelectedFileRow()
    {
        if (_session?.Block is not { Count: > 0 } block || _session.Selection >= block.Count)
        {
            return false;
        }
        var row = block.Record(_session.Selection);
        if (!FileShelfAction.IsEligibleFileRow(row.Kind, _session.Scope, row.IconKey))
        {
            return false;
        }
        ((IActionHost)this).HideForAction();
        _filePeek ??= new FilePeekController(
            Appearance,
            path => _ = ShellVerb("open", path),
            path => _ = ((IActionPerformers)this).RevealFile(path),
            text => ((IActionPerformers)this).CopyText(text, _ => { }));
        _filePeek.Peek(row.IconKey);
        return true;
    }

    private void ApplyFilePeekAppearance(string? appearance) =>
        _filePeek?.ApplyAppearance(appearance);

    private void CloseFilePeek()
    {
        _filePeek?.Close();
        _filePeek = null;
    }
}

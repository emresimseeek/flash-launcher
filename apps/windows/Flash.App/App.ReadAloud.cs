using Flash.App.Speech;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Speech;

namespace Flash.App;

/// <summary>Native OS Read Aloud action wiring, shortcut dispatch, and shutdown cleanup.</summary>
public partial class App
{
    private ReadAloudController? _readAloud;

    private void AppendReadAloudActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null)
        {
            return;
        }
        if (ReadAloudAction.IsEligibleTextRow(row.Kind, _session.Scope, row.Title))
        {
            extended ??= new List<RowAction>(baseActions);
            extended.Add(ReadAloudAction.CreateReadRowAction());
        }
        if (_readAloud?.IsActive == true)
        {
            extended ??= new List<RowAction>(baseActions);
            extended.Add(ReadAloudAction.CreateStopRowAction());
        }
    }

    private bool TryRunReadAloudShortcut(Shortcut shortcut)
    {
        if (shortcut != ReadAloudAction.CreateReadRowAction().Shortcut)
        {
            return false;
        }
        return SpeakSelectedRowText();
    }

    private bool TryRunReadAloudAction(RowAction action)
    {
        if (ReadAloudAction.IsReadMatch(action))
        {
            HideActionsPanel();
            _ = SpeakSelectedRowText();
            return true;
        }
        if (ReadAloudAction.IsStopMatch(action))
        {
            HideActionsPanel();
            _readAloud?.Stop();
            return true;
        }
        return false;
    }

    private bool SpeakSelectedRowText()
    {
        if (_session?.Block is not { Count: > 0 } block || _session.Selection >= block.Count)
        {
            return false;
        }
        var row = block.Record(_session.Selection);
        if (!ReadAloudAction.IsEligibleTextRow(row.Kind, _session.Scope, row.Title))
        {
            return false;
        }
        var payload = string.IsNullOrWhiteSpace(row.Subtitle)
            ? row.Title
            : $"{row.Title}. {row.Subtitle}";
        _readAloud ??= new ReadAloudController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        _ = _readAloud.SpeakAsync(payload);
        return true;
    }

    private void ApplyReadAloudAppearance(string? appearance) =>
        _readAloud?.ApplyAppearance(appearance);

    private void DisposeReadAloud()
    {
        _readAloud?.Dispose();
        _readAloud = null;
    }
}

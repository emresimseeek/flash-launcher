using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Floating Always-on-Top Quick Checklist HUD wiring, shortcut dispatch, and shutdown cleanup.</summary>
public partial class App
{
    private QuickChecklistController? _quickChecklist;

    private void AppendQuickChecklistActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(QuickChecklistAction.CreateRowActions());
    }

    private bool TryRunQuickChecklistShortcut(Shortcut shortcut)
    {
        var toggle = QuickChecklistAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunQuickChecklistAction(QuickChecklistActionKind.ToggleHud);
        return true;
    }

    private bool TryRunQuickChecklistAction(RowAction action)
    {
        if (QuickChecklistAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunQuickChecklistAction(kind);
        return true;
    }

    private void RunQuickChecklistAction(QuickChecklistActionKind kind)
    {
        _quickChecklist ??= new QuickChecklistController(
            CreateQuickChecklistStore(),
            Appearance,
            text => ((IActionPerformers)this).CopyText(text, _ => { }),
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case QuickChecklistActionKind.ToggleHud:
                _quickChecklist.ToggleHud();
                break;
            case QuickChecklistActionKind.CopyMarkdown:
                _quickChecklist.CopyMarkdown();
                break;
            case QuickChecklistActionKind.ClearCompleted:
                _quickChecklist.ClearCompleted();
                break;
        }
    }

    private IQuickChecklistStore CreateQuickChecklistStore() =>
        Program.Switches.MemoryStores
            ? new InMemoryQuickChecklistStore()
            : new FileQuickChecklistStore(Path.Combine(_paths.Data, "quick-checklist.json"));

    private void ApplyQuickChecklistAppearance(string? appearance) =>
        _quickChecklist?.ApplyAppearance(appearance);

    private void DisposeQuickChecklist()
    {
        _quickChecklist?.Dispose();
        _quickChecklist = null;
    }
}

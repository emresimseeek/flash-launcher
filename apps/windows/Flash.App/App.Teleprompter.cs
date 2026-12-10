using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Clipboard;
using Flash.Kit.Display;
using Flash.Kit.Support;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Floating Webcam-Aligned Teleprompter HUD action wiring, shortcut dispatch, and shutdown cleanup.</summary>
public partial class App
{
    private TeleprompterController? _teleprompter;
    private TeleprompterClipboard? _scriptClipboard;

    private void AppendTeleprompterActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(TeleprompterAction.CreateRowActions());
    }

    private bool TryRunTeleprompterShortcut(Shortcut shortcut)
    {
        var toggle = TeleprompterAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunTeleprompterAction(TeleprompterActionKind.ToggleHud);
        return true;
    }

    private bool TryRunTeleprompterAction(RowAction action)
    {
        if (TeleprompterAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunTeleprompterAction(kind);
        return true;
    }

    private void RunTeleprompterAction(TeleprompterActionKind kind)
    {
        _teleprompter ??= new TeleprompterController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line),
            ReadScriptClipboard);
        switch (kind)
        {
            case TeleprompterActionKind.ToggleHud:
                _teleprompter.ToggleHud();
                break;
            case TeleprompterActionKind.PasteScript:
                _teleprompter.PasteScriptFromClipboard();
                break;
        }
    }

    // UI thread in, clipboard thread for the read, UI thread for the answer.
    private void ReadScriptClipboard(Action<ScriptRead, string?> done)
    {
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        var ignored = SkipRules.IgnoredSet(IgnoredApps());
        void Back(ScriptRead read, string? text)
        {
            if (!queue.TryEnqueue(() => done(read, text)))
            {
                AppLog.Warn("script read dropped: the app is quitting");
            }
        }
        if (_scriptClipboard is not { } reader || _clipboard?.Post(() => reader.Read(ignored, Back)) != true)
        {
            done(ScriptRead.Busy, null);
        }
    }

    private void ApplyTeleprompterAppearance(string? appearance) =>
        _teleprompter?.ApplyAppearance(appearance);

    private void DisposeTeleprompter()
    {
        _teleprompter?.Dispose();
        _teleprompter = null;
    }
}

using Flash.App.Sparks;
using Flash.Kit.Actions;
using Flash.Kit.DesktopShell;
using Flash.Kit.Sparks;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// Flash Sparks autonomous multi-agent coding workspace on Windows: controller over Rust core,
/// standalone WinUI 3 desktop window (lazy-created, never closes on Escape), launcher commands,
/// and <c>flash-shell</c> Island ambient presence with 1-click Allow/Deny for local and remote runs.
/// </summary>
public partial class App
{
    private SparksController? _sparks;
    private SparksWindow? _sparksWindow;
    private ShellSparksActivity? _shellSparks;

    private void StartSparks()
    {
        if (_core is null)
        {
            return;
        }
        _sparks = new SparksController(new CoreSparks(new CoreClient(_core)), line => ((IActionHost)this).SetActionStatus(line));
        _sparks.StateChanged += OnSparksStateChanged;
        _sparks.Refresh();
    }

    private void OnAgentsChangedEvent() => _sparks?.OnCoreChanged();

    private void OnSparksStateChanged(SparksState _)
    {
        var next = _sparks?.BuildShellActivity();
        if (Equals(next, _shellSparks))
        {
            return;
        }
        _shellSparks = next;
        if (_shellHost is not null)
        {
            SendShellActivity();
        }
    }

    private void RunSparksCommand(string name)
    {
        if (_sparks is null)
        {
            ((IActionHost)this).SetActionStatus("Flash Sparks needs the core, which did not start");
            return;
        }
        ((IActionHost)this).HideForAction();
        switch (name)
        {
            case "sparks_open":
                OpenSparks();
                break;
            case "sparks_new":
                OpenSparks(createNewThread: true);
                break;
            case "sparks_automations":
                OpenSparks(tab: SparksTab.Automations);
                break;
            case "sparks_mcp":
                OpenSparks(tab: SparksTab.Mcp);
                break;
            default:
                break;
        }
    }

    private void OpenSparks(SparksTab? tab = null, string? threadId = null, bool createNewThread = false)
    {
        if (_sparks is null)
        {
            return;
        }
        _sparksWindow ??= new SparksWindow(_sparks, Appearance());
        _sparksWindow.ShowSparks(tab, threadId, createNewThread);
    }

    private void OnShellSparksAction(string code, string? payload)
    {
        if (_sparks is null)
        {
            return;
        }
        switch (code)
        {
            case "sparks_open":
                var tid = PayloadText(payload, "thread_id") is { Length: > 0 } fromPayload
                    ? fromPayload
                    : _sparks.State.Presence.PrimaryThreadId;
                OpenSparks(threadId: tid);
                break;
            case "sparks_approve":
                if (PayloadText(payload, "approval_id") is { Length: > 0 } approveId)
                {
                    _ = _sparks.DecideApprovalAsync(approveId, "allow_once");
                }
                break;
            case "sparks_deny":
                if (PayloadText(payload, "approval_id") is { Length: > 0 } denyId)
                {
                    _ = _sparks.DecideApprovalAsync(denyId, "deny");
                }
                break;
            default:
                break;
        }
    }

    private void ApplySparksAppearance(string? appearance) => _sparksWindow?.ApplyAppearance(appearance);

    private void DisposeSparks()
    {
        if (_sparks is not null)
        {
            _sparks.StateChanged -= OnSparksStateChanged;
        }
        _sparksWindow?.ForceClose();
        _sparksWindow = null;
        _sparks = null;
        _shellSparks = null;
    }
}

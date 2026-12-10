using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.Com;
using Windows.Win32.UI.Accessibility;

namespace Flash.App.Platform;

/// <summary>
/// The one thread that asks UI Automation about the focused element. It owns no window and joins the
/// multithreaded apartment, because the element in focus can be one of Flash's own and a client that
/// may touch its own UI must call from such a thread. Short connection and transaction timeouts keep a
/// hung target from holding the question long; the asker gives up even sooner on its own clock.
/// </summary>
internal sealed unsafe partial class UiaThread : IDisposable
{
    private const uint TimeoutMs = 100;
    private readonly WorkerThread _worker;
    private IUIAutomation2* _automation;

    /// <summary>The error number when the automation object could not be made, else 0.</summary>
    public int StartError { get; private set; }

    private bool _comEntered;

    public UiaThread()
    {
        _worker = new WorkerThread("uia", Start, End);
    }

    private void Start()
    {
        var init = PInvoke.CoInitializeEx(null, COINIT.COINIT_MULTITHREADED);
        _comEntered = init.Succeeded;
        if (init.Failed)
        {
            StartError = init.Value;
            AppLog.Error($"automation thread not started hr=0x{init.Value:X8}");
            return;
        }
        var created = CUIAutomation8.CreateInstance(out IUIAutomation2* automation);
        if (created.Failed)
        {
            // Every expansion then counts as a password field, so this line explains the drops.
            StartError = created.Value;
            AppLog.Error($"automation object not created hr=0x{created.Value:X8}");
            return;
        }
        _automation = automation;
        _ = _automation->put_ConnectionTimeout(TimeoutMs);
        _ = _automation->put_TransactionTimeout(TimeoutMs);
    }

    private void End()
    {
        if (_automation is not null)
        {
            _automation->Release();
            _automation = null;
        }
        // Only a successful entry, S_FALSE included, is balanced.
        if (_comEntered)
        {
            PInvoke.CoUninitialize();
            _comEntered = false;
        }
    }

    /// <summary>Asks on the thread whether the focused element is a password field; the answer (null
    /// for any failure) runs on this thread.</summary>
    public bool Ask(Action<bool?> answer) => _worker.Post(() => answer(IsPassword()));

    private bool? IsPassword()
    {
        if (_automation is null)
        {
            return null;
        }
        IUIAutomationElement* element = null;
        try
        {
            if (_automation->GetFocusedElement(&element).Failed || element is null)
            {
                return null;
            }
            BOOL password;
            if (element->get_CurrentIsPassword(&password).Failed)
            {
                return null;
            }
            return password;
        }
        finally
        {
            if (element is not null)
            {
                element->Release();
            }
        }
    }

    public void Dispose() => _worker.Dispose();
}

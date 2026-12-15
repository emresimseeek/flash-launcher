using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Accessibility;

namespace Flash.App.Platform;

/// <summary>The focused element's selected text, read through UI Automation's Text pattern for Quicklink argument
/// prefill: no key is sent and the clipboard is never touched. A password field never answers.</summary>
internal sealed unsafe partial class UiaThread
{
    // A Quicklink argument is one line of search text; more than this is never a query.
    private const int SelectionChars = 1024;

    // The core takes about this much selected text into a prompt.
    private const int LongSelectionChars = 32 * 1024;

    /// <summary>Asks on the thread for the focused element's selection; the answer (null for none or any failure)
    /// runs on this thread.</summary>
    public bool AskSelection(Action<string?> answer) => _worker.Post(() => answer(Selection(SelectionChars)));

    /// <summary>The selection for an AI rewrite: the whole of a long one, since Replace puts the answer over all of it
    /// and an answer about a cut selection would drop the rest.</summary>
    public bool AskLongSelection(Action<string?> answer) => _worker.Post(() => answer(Selection(LongSelectionChars)));

    private string? Selection(int maxChars)
    {
        if (_automation is null)
        {
            return null;
        }
        IUIAutomationElement* element = null;
        IUIAutomationTextPattern* pattern = null;
        IUIAutomationTextRangeArray* ranges = null;
        IUIAutomationTextRange* range = null;
        BSTR text = default;
        try
        {
            if (_automation->GetFocusedElement(&element).Failed || element is null)
            {
                return null;
            }
            BOOL password;
            if (element->get_CurrentIsPassword(&password).Failed || password)
            {
                return null;
            }
            var iid = IUIAutomationTextPattern.IID_Guid;
            void* raw = null;
            if (element->GetCurrentPatternAs(UIA_PATTERN_ID.UIA_TextPatternId, &iid, &raw).Failed || raw is null)
            {
                return null;
            }
            pattern = (IUIAutomationTextPattern*)raw;
            int count;
            if (pattern->GetSelection(&ranges).Failed || ranges is null || ranges->get_Length(&count).Failed || count < 1)
            {
                return null;
            }
            if (ranges->GetElement(0, &range).Failed || range is null || range->GetText(maxChars, &text).Failed)
            {
                return null;
            }
            var value = text.ToString()?.Trim();
            return string.IsNullOrEmpty(value) ? null : value;
        }
        finally
        {
            if (text.Value is not null)
            {
                PInvoke.SysFreeString(text);
            }
            if (range is not null)
            {
                range->Release();
            }
            if (ranges is not null)
            {
                ranges->Release();
            }
            if (pattern is not null)
            {
                pattern->Release();
            }
            if (element is not null)
            {
                element->Release();
            }
        }
    }
}

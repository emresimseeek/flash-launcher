using System.Runtime.InteropServices;
using System.Runtime.InteropServices.Marshalling;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Accessibility;

namespace Flash.UiTests;

/// <summary>A thin reader over UI Automation, through CsWin32's COM wrappers.</summary>
internal sealed class UiaReader
{
    // A hung provider must fail a read within the suite's own waits, not stall the run.
    private const uint ConnectionTimeoutMs = 2000;
    private const uint TransactionTimeoutMs = 2000;

    private readonly IUIAutomation2 _uia;

    public UiaReader()
    {
        _uia = CUIAutomation8.CreateInstance<IUIAutomation2>();
        _uia.put_ConnectionTimeout(ConnectionTimeoutMs);
        _uia.put_TransactionTimeout(TransactionTimeoutMs);
    }

    /// <summary>The automation id of the element that has the keyboard focus, or null.</summary>
    public string? FocusedAutomationId()
    {
        try
        {
            var element = _uia.GetFocusedElement();
            return Read(element.get_CurrentAutomationId());
        }
        catch (COMException)
        {
            // The focused element went away while it was read; the caller polls again.
            return null;
        }
    }

    /// <summary>Whether an element with <paramref name="automationId"/> exists under the window <paramref name="hwnd"/>.</summary>
    public bool Exists(HWND hwnd, string automationId)
    {
        var root = _uia.ElementFromHandle(hwnd);
        using var value = ComVariant.Create(automationId);
        var condition = _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_AutomationIdPropertyId, value);
        return root.FindFirst(TreeScope.TreeScope_Subtree, condition) is not null;
    }

    /// <summary>The element that has the keyboard focus, or null while it cannot be read.</summary>
    public IUIAutomationElement? Focused()
    {
        try
        {
            return _uia.GetFocusedElement();
        }
        catch (COMException)
        {
            return null;
        }
    }

    /// <summary>Whether two elements have the same runtime identity.</summary>
    public bool Same(IUIAutomationElement a, IUIAutomationElement b) => _uia.CompareElements(a, b);

    /// <summary>The name and class name UI Automation reports for a window.</summary>
    public (string Name, string ClassName) Describe(HWND hwnd)
    {
        try
        {
            var element = _uia.ElementFromHandle(hwnd);
            return (Read(element.get_CurrentName()), Read(element.get_CurrentClassName()));
        }
        catch (COMException)
        {
            return ("", "");
        }
    }

    /// <summary>The first element with <paramref name="automationId"/> under the window, or null.</summary>
    public IUIAutomationElement? Find(HWND hwnd, string automationId)
    {
        var root = _uia.ElementFromHandle(hwnd);
        using var value = ComVariant.Create(automationId);
        var condition = _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_AutomationIdPropertyId, value);
        return root.FindFirst(TreeScope.TreeScope_Subtree, condition);
    }

    /// <summary>The screen rectangle (physical pixels) of the first element with <paramref name="automationId"/>, or null.</summary>
    public RECT? Bounds(HWND hwnd, string automationId)
    {
        try
        {
            return Find(hwnd, automationId) is { } e ? e.get_CurrentBoundingRectangle() : null;
        }
        catch (COMException)
        {
            return null;
        }
    }

    /// <summary>The screen rectangle of a window as UI Automation reports it, or null.</summary>
    public RECT? WindowBounds(HWND hwnd)
    {
        try
        {
            return _uia.ElementFromHandle(hwnd).get_CurrentBoundingRectangle();
        }
        catch (COMException)
        {
            return null;
        }
    }

    /// <summary>The screen rectangles of the list items of <paramref name="automationId"/>, in order.</summary>
    public IReadOnlyList<RECT> RowBounds(HWND hwnd, string automationId)
    {
        var all = new List<RECT>();
        try
        {
            if (Find(hwnd, automationId) is not { } list)
            {
                return all;
            }
            using var type = ComVariant.Create((int)UIA_CONTROLTYPE_ID.UIA_ListItemControlTypeId);
            var items = list.FindAll(TreeScope.TreeScope_Children, _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_ControlTypePropertyId, type));
            for (var i = 0; i < items.get_Length(); i++)
            {
                all.Add(items.GetElement(i).get_CurrentBoundingRectangle());
            }
        }
        catch (COMException)
        {
            // The list changed while it was read.
        }
        return all;
    }

    /// <summary>The screen rectangle of the part <paramref name="partId"/> inside each list item of
    /// <paramref name="listId"/>, in row order; null for a row without that part.</summary>
    public IReadOnlyList<RECT?> RowParts(HWND hwnd, string listId, string partId)
    {
        var all = new List<RECT?>();
        try
        {
            if (Find(hwnd, listId) is not { } list)
            {
                return all;
            }
            using var type = ComVariant.Create((int)UIA_CONTROLTYPE_ID.UIA_ListItemControlTypeId);
            using var id = ComVariant.Create(partId);
            var part = _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_AutomationIdPropertyId, id);
            var items = list.FindAll(TreeScope.TreeScope_Children, _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_ControlTypePropertyId, type));
            for (var i = 0; i < items.get_Length(); i++)
            {
                all.Add(items.GetElement(i).FindFirst(TreeScope.TreeScope_Descendants, part) is { } e ? e.get_CurrentBoundingRectangle() : null);
            }
        }
        catch (COMException)
        {
            // The list changed while it was read.
        }
        return all;
    }

    /// <summary>
    /// Whether the taskbar shows a button for <paramref name="aumid"/>. Windows 11's taskbar names each
    /// button's automation id "Appid: " and the app id (read from its UIA tree on this PC).
    /// </summary>
    public bool TaskbarHasButton(string aumid)
    {
        using var trayClass = ComVariant.Create("Shell_TrayWnd");
        var tray = _uia.GetRootElement().FindFirst(TreeScope.TreeScope_Children,
            _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_ClassNamePropertyId, trayClass));
        if (tray is null)
        {
            throw new InvalidOperationException("the taskbar was not found in the UIA tree");
        }
        using var id = ComVariant.Create("Appid: " + aumid);
        return tray.FindFirst(TreeScope.TreeScope_Subtree, _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_AutomationIdPropertyId, id)) is not null;
    }

    /// <summary>The rows of the list <paramref name="automationId"/> under the window, with whether each
    /// is selected; empty when the list is not there.</summary>
    public IReadOnlyList<(string Name, bool Selected)> Rows(HWND hwnd, string automationId)
    {
        var rows = new List<(string, bool)>();
        try
        {
            if (Find(hwnd, automationId) is not { } list)
            {
                return rows;
            }
            using var type = ComVariant.Create((int)UIA_CONTROLTYPE_ID.UIA_ListItemControlTypeId);
            var items = list.FindAll(TreeScope.TreeScope_Children, _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_ControlTypePropertyId, type));
            for (var i = 0; i < items.get_Length(); i++)
            {
                var item = items.GetElement(i);
                using var selected = item.GetCurrentPropertyValue(UIA_PROPERTY_ID.UIA_SelectionItemIsSelectedPropertyId);
                rows.Add((NameOf(item), selected.VarType == VarEnum.VT_BOOL && selected.As<bool>()));
            }
        }
        catch (COMException)
        {
            // The list changed while it was read; the caller polls again.
        }
        return rows;
    }

    /// <summary>The Value pattern's text of the element <paramref name="automationId"/>, or null.</summary>
    public string? ValueOf(HWND hwnd, string automationId)
    {
        try
        {
            if (Find(hwnd, automationId) is not { } element)
            {
                return null;
            }
            using var value = element.GetCurrentPropertyValue(UIA_PROPERTY_ID.UIA_ValueValuePropertyId);
            return value.VarType == VarEnum.VT_BSTR ? value.As<string>() : null;
        }
        catch (COMException)
        {
            return null;
        }
    }

    /// <summary>The names of the menu items of a popup menu window, in order.</summary>
    public IReadOnlyList<string> MenuItems(HWND menu)
    {
        var names = new List<string>();
        try
        {
            using var type = ComVariant.Create((int)UIA_CONTROLTYPE_ID.UIA_MenuItemControlTypeId);
            var items = _uia.ElementFromHandle(menu).FindAll(TreeScope.TreeScope_Children, _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_ControlTypePropertyId, type));
            for (var i = 0; i < items.get_Length(); i++)
            {
                names.Add(NameOf(items.GetElement(i)));
            }
        }
        catch (COMException)
        {
            // The menu went away while it was read.
        }
        return names;
    }

    /// <summary>The name of the first element with <paramref name="automationId"/> under the window, or null.</summary>
    public string? NameOf(HWND hwnd, string automationId)
    {
        try
        {
            return Find(hwnd, automationId) is { } e ? NameOf(e) : null;
        }
        catch (COMException)
        {
            return null;
        }
    }

    /// <summary>The name of an element.</summary>
    public static string NameOf(IUIAutomationElement element) => Read(element.get_CurrentName());

    /// <summary>Presses the element <paramref name="automationId"/> through its Invoke pattern, as a click
    /// would; false when it is not there or cannot be invoked.</summary>
    public bool Invoke(HWND hwnd, string automationId)
    {
        try
        {
            if (Find(hwnd, automationId) is not { } element)
            {
                return false;
            }
            element.GetCurrentPatternAs<IUIAutomationInvokePattern>(UIA_PATTERN_ID.UIA_InvokePatternId, out var invoke);
            if (invoke is null)
            {
                return false;
            }
            invoke.Invoke();
            return true;
        }
        catch (COMException)
        {
            return false;
        }
    }

    /// <summary>Sets a text field's value through its Value pattern; false when it is not there or read-only.</summary>
    public unsafe bool SetValue(HWND hwnd, string automationId, string text)
    {
        try
        {
            if (Find(hwnd, automationId) is not { } element)
            {
                return false;
            }
            element.GetCurrentPatternAs<IUIAutomationValuePattern>(UIA_PATTERN_ID.UIA_ValuePatternId, out var value);
            if (value is null)
            {
                return false;
            }
            var bstr = Marshal.StringToBSTR(text);
            try
            {
                value.SetValue(new BSTR((char*)bstr));
            }
            finally
            {
                Marshal.FreeBSTR(bstr);
            }
            return true;
        }
        catch (COMException)
        {
            return false;
        }
    }

    /// <summary>Flips a switch through its Toggle pattern; the state after, or null when it cannot be toggled.</summary>
    public ToggleState? Toggle(HWND hwnd, string automationId)
    {
        try
        {
            if (Find(hwnd, automationId) is not { } element)
            {
                return null;
            }
            element.GetCurrentPatternAs<IUIAutomationTogglePattern>(UIA_PATTERN_ID.UIA_TogglePatternId, out var toggle);
            if (toggle is null)
            {
                return null;
            }
            toggle.Toggle();
            return toggle.get_CurrentToggleState();
        }
        catch (COMException)
        {
            return null;
        }
    }

    /// <summary>A switch's state through its Toggle pattern, or null.</summary>
    public ToggleState? ToggleStateOf(HWND hwnd, string automationId)
    {
        try
        {
            if (Find(hwnd, automationId) is not { } element)
            {
                return null;
            }
            element.GetCurrentPatternAs<IUIAutomationTogglePattern>(UIA_PATTERN_ID.UIA_TogglePatternId, out var toggle);
            return toggle?.get_CurrentToggleState();
        }
        catch (COMException)
        {
            return null;
        }
    }

    /// <summary>Selects an element (a list item, a sidebar entry) through its SelectionItem pattern.</summary>
    public bool Select(HWND hwnd, string automationId)
    {
        try
        {
            return Find(hwnd, automationId) is { } element && Select(element);
        }
        catch (COMException)
        {
            return false;
        }
    }

    /// <summary>Selects the list item at <paramref name="index"/> of the list <paramref name="listId"/>.</summary>
    public bool SelectRow(HWND hwnd, string listId, int index)
    {
        try
        {
            if (Find(hwnd, listId) is not { } list)
            {
                return false;
            }
            using var type = ComVariant.Create((int)UIA_CONTROLTYPE_ID.UIA_ListItemControlTypeId);
            var items = list.FindAll(TreeScope.TreeScope_Children, _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_ControlTypePropertyId, type));
            return index < items.get_Length() && Select(items.GetElement(index));
        }
        catch (COMException)
        {
            return false;
        }
    }

    private static bool Select(IUIAutomationElement element)
    {
        element.GetCurrentPatternAs<IUIAutomationSelectionItemPattern>(UIA_PATTERN_ID.UIA_SelectionItemPatternId, out var item);
        if (item is null)
        {
            return false;
        }
        item.Select();
        return true;
    }

    /// <summary>The screen rectangles of every element with <paramref name="automationId"/>, in tree order.</summary>
    public IReadOnlyList<RECT> BoundsOfAll(HWND hwnd, string automationId)
    {
        var all = new List<RECT>();
        try
        {
            var root = _uia.ElementFromHandle(hwnd);
            using var value = ComVariant.Create(automationId);
            var found = root.FindAll(TreeScope.TreeScope_Subtree, _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_AutomationIdPropertyId, value));
            for (var i = 0; i < found.get_Length(); i++)
            {
                all.Add(found.GetElement(i).get_CurrentBoundingRectangle());
            }
        }
        catch (COMException)
        {
            // The window changed while it was read; the caller polls again.
        }
        return all;
    }

    /// <summary>
    /// Closes the tab named <paramref name="name"/> in a tabbed window through its own close button's
    /// Invoke pattern: only that tab goes, never the window or its other tabs. The button is found by its
    /// control type inside the tab item, not by its (localized) name. False when either is not there.
    /// </summary>
    public bool CloseTab(HWND window, string name)
    {
        try
        {
            using var tabType = ComVariant.Create((int)UIA_CONTROLTYPE_ID.UIA_TabItemControlTypeId);
            var tabs = _uia.ElementFromHandle(window).FindAll(TreeScope.TreeScope_Subtree, _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_ControlTypePropertyId, tabType));
            for (var i = 0; i < tabs.get_Length(); i++)
            {
                var tab = tabs.GetElement(i);
                if (NameOf(tab) != name)
                {
                    continue;
                }
                using var buttonType = ComVariant.Create((int)UIA_CONTROLTYPE_ID.UIA_ButtonControlTypeId);
                if (tab.FindFirst(TreeScope.TreeScope_Descendants, _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_ControlTypePropertyId, buttonType)) is not { } close)
                {
                    return false;
                }
                close.GetCurrentPatternAs<IUIAutomationInvokePattern>(UIA_PATTERN_ID.UIA_InvokePatternId, out var invoke);
                if (invoke is null)
                {
                    return false;
                }
                invoke.Invoke();
                return true;
            }
        }
        catch (COMException)
        {
            // The window changed while it was read.
        }
        return false;
    }

    /// <summary>The names of the selected list items anywhere under the window (a File Explorer
    /// folder view's selection), in tree order; empty when none is selected or the tree cannot be read.</summary>
    public IReadOnlyList<string> SelectedItemNames(HWND hwnd)
    {
        var names = new List<string>();
        try
        {
            using var type = ComVariant.Create((int)UIA_CONTROLTYPE_ID.UIA_ListItemControlTypeId);
            using var selected = ComVariant.Create(true);
            var condition = _uia.CreateAndCondition(
                _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_ControlTypePropertyId, type),
                _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_SelectionItemIsSelectedPropertyId, selected));
            var found = _uia.ElementFromHandle(hwnd).FindAll(TreeScope.TreeScope_Subtree, condition);
            for (var i = 0; i < found.get_Length(); i++)
            {
                names.Add(NameOf(found.GetElement(i)));
            }
        }
        catch (COMException)
        {
            // The view changed while it was read; the caller polls again.
        }
        return names;
    }

    /// <summary>The names of every element under the window, in tree order.</summary>
    public IReadOnlyList<string> AllNames(HWND hwnd)
    {
        var names = new List<string>();
        try
        {
            var found = _uia.ElementFromHandle(hwnd).FindAll(TreeScope.TreeScope_Subtree, _uia.CreateTrueCondition());
            for (var i = 0; i < found.get_Length(); i++)
            {
                names.Add(NameOf(found.GetElement(i)));
            }
        }
        catch (COMException)
        {
            // The window changed while it was read; the caller polls again.
        }
        return names;
    }

    /// <summary>The names of every element with <paramref name="automationId"/> under the window, in tree order.</summary>
    public IReadOnlyList<string> NamesOf(HWND hwnd, string automationId)
    {
        var names = new List<string>();
        try
        {
            var root = _uia.ElementFromHandle(hwnd);
            using var value = ComVariant.Create(automationId);
            var found = root.FindAll(TreeScope.TreeScope_Subtree, _uia.CreatePropertyCondition(UIA_PROPERTY_ID.UIA_AutomationIdPropertyId, value));
            for (var i = 0; i < found.get_Length(); i++)
            {
                names.Add(NameOf(found.GetElement(i)));
            }
        }
        catch (COMException)
        {
            // The window changed while it was read; the caller polls again.
        }
        return names;
    }

    private static string Read(BSTR value)
    {
        var text = value.ToString() ?? "";
        Marshal.FreeBSTR((IntPtr)value);
        return text;
    }
}

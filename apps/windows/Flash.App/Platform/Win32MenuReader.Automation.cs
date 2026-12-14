using Flash.Kit.MenuItems;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.Variant;
using Windows.Win32.UI.Accessibility;

namespace Flash.App.Platform;

/// <summary>The UI Automation half of <see cref="Win32MenuReader"/>: menu bars that are not menu handles.</summary>
internal sealed unsafe partial class Win32MenuReader
{
    // The system menu bar every window has (Restore, Move, Close) is not the app's menu.
    private const string SystemMenuBarName = "System";

    private static List<IMenuNode> ReadAutomation(Pointer automation, HWND hwnd, CancellationToken ct)
    {
        var nodes = new List<IMenuNode>();
        IUIAutomationElement* root = null;
        IUIAutomationCondition* barCondition = null;
        IUIAutomationElementArray* bars = null;
        try
        {
            if (automation.Value->ElementFromHandle(hwnd, &root).Failed || root is null
                || (barCondition = TypeCondition(automation, UIA_CONTROLTYPE_ID.UIA_MenuBarControlTypeId)) is null
                || root->FindAll(TreeScope.TreeScope_Descendants, barCondition, &bars).Failed || bars is null)
            {
                return nodes;
            }
            var count = 0;
            _ = bars->get_Length(&count);
            for (var i = 0; i < count && !ct.IsCancellationRequested; i++)
            {
                IUIAutomationElement* bar = null;
                try
                {
                    if (bars->GetElement(i, &bar).Failed || bar is null || Name(bar) == SystemMenuBarName)
                    {
                        continue;
                    }
                    nodes.AddRange(ReadItems(automation, bar, 1, ct));
                }
                finally
                {
                    ComPtr.Release(bar);
                }
            }
            return nodes;
        }
        finally
        {
            ComPtr.Release(bars);
            ComPtr.Release(barCondition);
            ComPtr.Release(root);
        }
    }

    // The menu items under a bar or an item, looking through a "Menu" container the way classic menus nest
    // (MenuItem > Menu > MenuItem). Only items the app already exposes are read: nothing is expanded.
    private static List<IMenuNode> ReadItems(Pointer automation, IUIAutomationElement* parent, int depth, CancellationToken ct)
    {
        var nodes = new List<IMenuNode>();
        if (depth > MaxDepth)
        {
            return nodes;
        }
        IUIAutomationCondition* all = null;
        IUIAutomationElementArray* children = null;
        try
        {
            if (automation.Value->CreateTrueCondition(&all).Failed || all is null
                || parent->FindAll(TreeScope.TreeScope_Children, all, &children).Failed || children is null)
            {
                return nodes;
            }
            var count = 0;
            _ = children->get_Length(&count);
            for (var i = 0; i < count && !ct.IsCancellationRequested; i++)
            {
                IUIAutomationElement* child = null;
                try
                {
                    if (children->GetElement(i, &child).Failed || child is null)
                    {
                        continue;
                    }
                    UIA_CONTROLTYPE_ID type = default;
                    _ = child->get_CurrentControlType(&type);
                    if (type == UIA_CONTROLTYPE_ID.UIA_MenuControlTypeId)
                    {
                        nodes.AddRange(ReadItems(automation, child, depth, ct));
                        continue;
                    }
                    if (type == UIA_CONTROLTYPE_ID.UIA_SeparatorControlTypeId)
                    {
                        nodes.Add(new MenuDataNode("", "", true, false, true, false, [], MenuNodeSource.Automation));
                        continue;
                    }
                    if (type != UIA_CONTROLTYPE_ID.UIA_MenuItemControlTypeId)
                    {
                        continue;
                    }
                    BOOL enabled = default;
                    _ = child->get_CurrentIsEnabled(&enabled);
                    var submenu = IsSubmenu(child);
                    IReadOnlyList<IMenuNode> items = submenu ? ReadItems(automation, child, depth + 1, ct) : [];
                    nodes.Add(new MenuDataNode(Name(child), AcceleratorKey(child), enabled, false, false, submenu, items,
                        MenuNodeSource.Automation));
                }
                finally
                {
                    ComPtr.Release(child);
                }
            }
            return nodes;
        }
        finally
        {
            ComPtr.Release(children);
            ComPtr.Release(all);
        }
    }

    // Opens each step of the path the way a user would (the app is in front again by now), then runs the last.
    private static bool InvokeAutomation(Pointer automation, HWND hwnd, IReadOnlyList<string> path)
    {
        if (path.Count == 0)
        {
            return false;
        }
        IUIAutomationElement* root = null;
        try
        {
            if (automation.Value->ElementFromHandle(hwnd, &root).Failed || root is null)
            {
                return false;
            }
            for (var step = 0; step < path.Count; step++)
            {
                IUIAutomationElement* item = FindItem(automation, root, path[step]);
                if (item is null)
                {
                    return false;
                }
                try
                {
                    var last = step == path.Count - 1;
                    if (last && Invoke(item))
                    {
                        return true;
                    }
                    if (!Expand(item))
                    {
                        return false;
                    }
                    if (last)
                    {
                        return true;
                    }
                }
                finally
                {
                    ComPtr.Release(item);
                }
            }
            return false;
        }
        finally
        {
            ComPtr.Release(root);
        }
    }

    // The first enabled menu item under the window whose cleaned name matches; an opened submenu's items are
    // then in the window's tree.
    private static IUIAutomationElement* FindItem(Pointer automation, IUIAutomationElement* root, string title)
    {
        IUIAutomationCondition* items = null;
        IUIAutomationElementArray* found = null;
        try
        {
            if ((items = TypeCondition(automation, UIA_CONTROLTYPE_ID.UIA_MenuItemControlTypeId)) is null
                || root->FindAll(TreeScope.TreeScope_Descendants, items, &found).Failed || found is null)
            {
                return null;
            }
            var count = 0;
            _ = found->get_Length(&count);
            for (var i = 0; i < count; i++)
            {
                IUIAutomationElement* candidate = null;
                if (found->GetElement(i, &candidate).Failed || candidate is null)
                {
                    continue;
                }
                if (MenuItemsWalker.Clean(Name(candidate)).Title == title)
                {
                    return candidate;
                }
                ComPtr.Release(candidate);
            }
            return null;
        }
        finally
        {
            ComPtr.Release(found);
            ComPtr.Release(items);
        }
    }

    private static bool IsSubmenu(IUIAutomationElement* item)
    {
        IUIAutomationExpandCollapsePattern* expand = null;
        try
        {
            if (item->GetCurrentPatternAs(UIA_PATTERN_ID.UIA_ExpandCollapsePatternId, out expand).Failed || expand is null)
            {
                return false;
            }
            ExpandCollapseState state = default;
            return expand->get_CurrentExpandCollapseState(&state).Succeeded && state != ExpandCollapseState.ExpandCollapseState_LeafNode;
        }
        finally
        {
            ComPtr.Release(expand);
        }
    }

    private static bool Expand(IUIAutomationElement* item)
    {
        IUIAutomationExpandCollapsePattern* expand = null;
        try
        {
            return item->GetCurrentPatternAs(UIA_PATTERN_ID.UIA_ExpandCollapsePatternId, out expand).Succeeded
                && expand is not null && expand->Expand().Succeeded;
        }
        finally
        {
            ComPtr.Release(expand);
        }
    }

    private static bool Invoke(IUIAutomationElement* item)
    {
        IUIAutomationInvokePattern* invoke = null;
        try
        {
            return item->GetCurrentPatternAs(UIA_PATTERN_ID.UIA_InvokePatternId, out invoke).Succeeded
                && invoke is not null && invoke->Invoke().Succeeded;
        }
        finally
        {
            ComPtr.Release(invoke);
        }
    }

    private static IUIAutomationCondition* TypeCondition(Pointer automation, UIA_CONTROLTYPE_ID type)
    {
        var value = new VARIANT();
        value.vt = VARENUM.VT_I4;
        value.lVal = (int)type;
        IUIAutomationCondition* condition = null;
        return automation.Value->CreatePropertyCondition(UIA_PROPERTY_ID.UIA_ControlTypePropertyId, value, &condition).Succeeded
            ? condition
            : null;
    }

    private static string Name(IUIAutomationElement* element)
    {
        BSTR name = default;
        try
        {
            return element->get_CurrentName(&name).Succeeded ? name.ToString() ?? "" : "";
        }
        finally
        {
            PInvoke.SysFreeString(name);
        }
    }

    private static string AcceleratorKey(IUIAutomationElement* element)
    {
        BSTR key = default;
        try
        {
            return element->get_CurrentAcceleratorKey(&key).Succeeded ? key.ToString() ?? "" : "";
        }
        finally
        {
            PInvoke.SysFreeString(key);
        }
    }
}

using Flash.Core;
using Flash.Kit.App;
using Flash.Kit.Launcher;

namespace Flash.App;

// flash:// links: Windows hands them over on a cold protocol launch and on a redirected one; Program keeps the
// latest and the router opens it here once the panel, the session and the core are wired.
public partial class App : ILinkTarget
{
    private void StartLinks() => Program.Links.Attach(LinkCore.For(_core), this);

    void ILinkTarget.OpenSearch(SearchScope scope, string text)
    {
        if (!ShowForLink())
        {
            return;
        }
        _pluginPage?.CloseAll();
        _session!.OpenSearchLink(scope, text);
    }

    void ILinkTarget.OpenItem(IRowBlock block)
    {
        if (!ShowForLink())
        {
            block.Dispose();
            return;
        }
        _pluginPage?.CloseAll();
        _session!.ShowLinkItem(block);
    }

    void ILinkTarget.Refuse()
    {
        if (!ShowForLink())
        {
            return;
        }
        _pluginPage?.CloseAll();
        _session!.OpenSearchLink(SearchScope.Root, "");
        ((Flash.Kit.Actions.IActionHost)this).ShowInlineMessage(LinkRouter.RefusedLine);
    }

    // The panel shows first: a show of a hidden panel may build the home, which the link's content then replaces.
    private bool ShowForLink()
    {
        if (_controller is null || _session is null)
        {
            return false;
        }
        if (!_controller.IsVisible)
        {
            _controller.Show(ShowSource.Redirect);
        }
        return true;
    }
}

using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Support;

namespace Flash.Kit.App;

/// <summary>Which <c>flash://</c> URIs Windows may hand the app, before the core judges them.</summary>
public static class FlashLinkUri
{
    /// <summary>The scheme the package registers.</summary>
    public const string Scheme = "flash";

    // A link is a few hundred bytes at most; anything far longer is refused before it reaches the core.
    private const int MaxLength = 16 * 1024;

    /// <summary>
    /// The URI as the core should parse it, or null when it is not a <c>flash://</c> link: another scheme, a
    /// relative or empty string, or one past the length bound.
    /// </summary>
    public static string? Accept(string? uri)
    {
        if (string.IsNullOrWhiteSpace(uri) || uri.Length > MaxLength)
        {
            return null;
        }
        if (!Uri.TryCreate(uri, UriKind.Absolute, out var parsed)
            || !string.Equals(parsed.Scheme, Scheme, StringComparison.OrdinalIgnoreCase))
        {
            return null;
        }
        return uri;
    }
}

/// <summary>
/// The latest link a launch or a redirected launch carried, kept across threads: the redirect event fires on a
/// thread the documentation does not name, and only the UI thread opens links. The last one wins, as on the Mac.
/// </summary>
public sealed class LinkInbox
{
    private readonly Lock _lock = new();
    private string? _url;

    /// <summary>Keeps <paramref name="uri"/> when it is a <c>flash://</c> link; true when it was kept.</summary>
    public bool Offer(string? uri)
    {
        if (FlashLinkUri.Accept(uri) is not { } url)
        {
            return false;
        }
        lock (_lock)
        {
            _url = url;
        }
        return true;
    }

    /// <summary>The kept link, once; null when there is none.</summary>
    public string? Take()
    {
        lock (_lock)
        {
            var url = _url;
            _url = null;
            return url;
        }
    }
}

/// <summary>What a link does to the launcher; the app implements it and the tests fake it.</summary>
public interface ILinkTarget
{
    /// <summary>Shows the panel searching <paramref name="text"/> in <paramref name="scope"/>.</summary>
    void OpenSearch(SearchScope scope, string text);

    /// <summary>Shows the panel with an item link's single confirmation row; the target owns the block.</summary>
    void OpenItem(IRowBlock block);

    /// <summary>Shows the panel with the line that the link could not be opened.</summary>
    void Refuse();
}

/// <summary>The core calls a link needs; null when the core did not start.</summary>
/// <param name="Parse">Parses and validates a link.</param>
/// <param name="ItemBlock">Builds an item link's confirmation block from its key and text.</param>
public sealed record LinkCore(Func<string, FlashLink> Parse, Func<string, string, IRowBlock> ItemBlock)
{
    /// <summary>The running core's link calls, or null without a core.</summary>
    public static LinkCore? For(Flash.Core.Core? core) =>
        core is null ? null : new(core.ParseLink, (key, text) => new CoreRowBlock(core.LinkItemBlock(key, text)));
}

/// <summary>
/// Opens <c>flash://</c> links on the UI thread. A link that arrives before the launcher is ready is held, the
/// last one winning, and opened once when it is attached. Only the link's kind is ever logged: its text and
/// item key are the user's.
/// </summary>
public sealed class LinkRouter
{
    /// <summary>The line the panel shows for a link it refused.</summary>
    public const string RefusedLine = "That link could not be opened";

    private LinkCore? _core;
    private ILinkTarget? _target;
    private string? _pending;

    /// <summary>The launcher is ready; a link held meanwhile opens now.</summary>
    public void Attach(LinkCore? core, ILinkTarget target)
    {
        _core = core;
        _target = target;
        if (_pending is { } url)
        {
            _pending = null;
            Open(url);
        }
    }

    /// <summary>Opens <paramref name="uri"/>, or holds it until <see cref="Attach"/>.</summary>
    public void Request(string? uri)
    {
        if (FlashLinkUri.Accept(uri) is not { } url)
        {
            AppLog.Info("link refused: not a flash link");
            _target?.Refuse();
            return;
        }
        if (_target is null)
        {
            _pending = url;
            return;
        }
        Open(url);
    }

    private void Open(string url)
    {
        var target = _target!;
        if (_core is not { } core)
        {
            AppLog.Error("link failed: core unavailable");
            target.Refuse();
            return;
        }
        FlashLink link;
        try
        {
            link = core.Parse(url);
        }
        catch (FlashException e)
        {
            AppLog.Info($"link refused kind={e.Kind}");
            target.Refuse();
            return;
        }
        switch (link.Kind)
        {
            case FlashLinkKind.Item:
                IRowBlock block;
                try
                {
                    block = core.ItemBlock(link.ItemKey, link.Text);
                }
                catch (FlashException e)
                {
                    AppLog.Info($"link=item failed kind={e.Kind}");
                    target.Refuse();
                    return;
                }
                AppLog.Info("link=item");
                target.OpenItem(block);
                break;
            case FlashLinkKind.Search:
                // Only the scopes a search link may name; anything newer opens the root, as on the Mac.
                var scope = link.Scope == SearchScope.Files ? SearchScope.Files : SearchScope.Root;
                AppLog.Info($"link=search scope={(scope == SearchScope.Files ? "files" : "root")}");
                target.OpenSearch(scope, link.Text);
                break;
            default:
                AppLog.Info("link refused: unknown kind");
                target.Refuse();
                break;
        }
    }
}

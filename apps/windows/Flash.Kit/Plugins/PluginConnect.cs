using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Plugins;

/// <summary>The core calls the in-launcher Connect surface makes.</summary>
public interface IPluginConnectCore
{
    /// <summary>Starts the plugin's OAuth sign-in; the core opens nothing itself.</summary>
    void SignInPlugin(string plugin);

    /// <summary>The plugin's grant as the core holds it.</summary>
    OAuthGrantRecord PluginOAuth(string plugin);

    /// <summary>Writes one plugin setting; a secret setting goes to the OS secret store.</summary>
    void SetPluginSetting(string plugin, string key, string value);
}

/// <summary>The connect calls on the app's core client.</summary>
public sealed class CorePluginConnect(ICoreClient core) : IPluginConnectCore
{
    /// <inheritdoc />
    public void SignInPlugin(string plugin) => core.SignInPlugin(plugin);

    /// <inheritdoc />
    public OAuthGrantRecord PluginOAuth(string plugin) => core.PluginOAuth(plugin);

    /// <inheritdoc />
    public void SetPluginSetting(string plugin, string key, string value) => core.SetPluginSetting(plugin, key, value);
}

/// <summary>What the launcher does after the surface handled a step.</summary>
public enum ConnectFollowUp
{
    /// <summary>Nothing beyond showing the status line.</summary>
    None,
    /// <summary>Search the scope again: the plugin can now load the workspace.</summary>
    Research,
    /// <summary>Put the keyboard in the token field.</summary>
    FocusToken,
}

/// <summary>
/// The in-launcher Connect surface a plugin scope shows instead of its one sign-in row, as on the Mac: sign in
/// through the system browser, or paste an integration token. All grant state comes from the core.
/// </summary>
public sealed class PluginConnectModel(IPluginConnectCore core, Action<Uri> openUrl)
{
    /// <summary>The title of the one row that asks for the surface.</summary>
    public const string SignInRowTitle = "Sign in to Notion";

    /// <summary>The name the surface shows.</summary>
    public const string ServiceName = "Notion";

    /// <summary>Where an integration token is made.</summary>
    public static readonly Uri TokenPortal = new("https://www.notion.so/profile/integrations");

    /// <summary>The footer's Enter words.</summary>
    public const string EnterTitle = "Sign in with Notion";

    /// <summary>The footer's second action; Tab is its key.</summary>
    public const string AlternateTitle = "Paste Token";

    /// <summary>The plugin scope the surface shows in, or empty while it is not shown.</summary>
    public string ScopeId { get; private set; } = "";

    /// <summary>The line under the sign-in button, or null.</summary>
    public string? Status { get; private set; }

    /// <summary>Raised when <see cref="Status"/> changed.</summary>
    public event Action? Changed;

    // The grant page last handed to the browser: the core reports the same grant more than once while it waits.
    private string? _openedGrantUrl;

    /// <summary>Whether the surface is up.</summary>
    public bool IsActive => ScopeId.Length > 0;

    /// <summary>Whether <see cref="SaveToken"/> stored the token; the field empties only then.</summary>
    public static bool IsSaved(ConnectFollowUp afterSave) => afterSave == ConnectFollowUp.Research;

    /// <summary>Whether a scope's rows ask for the surface: one row, the sign-in row.</summary>
    public static bool Wants(int rowCount, string firstTitle) => rowCount == 1 && firstTitle == SignInRowTitle;

    /// <summary>The installed plugin's id: a scope id may carry a <c>#command</c> after it.</summary>
    public static string BasePluginId(string scopeId)
    {
        var hash = scopeId.IndexOf('#', StringComparison.Ordinal);
        return hash < 0 ? scopeId : scopeId[..hash];
    }

    /// <summary>Shows the surface for <paramref name="scopeId"/>; a different scope starts with no status.</summary>
    public void Enter(string scopeId)
    {
        if (scopeId != ScopeId)
        {
            ScopeId = scopeId;
            Status = null;
            _openedGrantUrl = null;
        }
    }

    /// <summary>The surface went away.</summary>
    public void Leave()
    {
        ScopeId = "";
        Status = null;
        _openedGrantUrl = null;
    }

    /// <summary>Starts the browser sign-in; asking again opens the grant page again.</summary>
    public ConnectFollowUp SignIn()
    {
        if (!IsActive)
        {
            return ConnectFollowUp.None;
        }
        _openedGrantUrl = null;
        var plugin = BasePluginId(ScopeId);
        try
        {
            core.SignInPlugin(plugin);
        }
        catch (FlashException e)
        {
            Show(e.Message);
            return ConnectFollowUp.None;
        }
        Show("Opening browser to sign in…");
        return HandleOAuthChanged(plugin);
    }

    /// <summary>Saves a pasted integration token as the plugin's token setting; <see cref="ConnectFollowUp.Research"/>
    /// exactly when it was stored.</summary>
    public ConnectFollowUp SaveToken(string token)
    {
        var trimmed = token.Trim();
        if (!IsActive || trimmed.Length == 0)
        {
            return ConnectFollowUp.None;
        }
        try
        {
            core.SetPluginSetting(BasePluginId(ScopeId), "token", trimmed);
        }
        catch (FlashException e)
        {
            Show(e.Message);
            return ConnectFollowUp.None;
        }
        Show("Connected — loading workspace…");
        return ConnectFollowUp.Research;
    }

    /// <summary>Follows the grant after the core reported a change for <paramref name="plugin"/>.</summary>
    public ConnectFollowUp HandleOAuthChanged(string plugin)
    {
        if (!IsActive || BasePluginId(plugin) != BasePluginId(ScopeId))
        {
            return ConnectFollowUp.None;
        }
        OAuthGrantRecord record;
        try
        {
            record = core.PluginOAuth(BasePluginId(plugin));
        }
        catch (FlashException)
        {
            return ConnectFollowUp.None;
        }
        if (record.State == OAuthState.SignedIn)
        {
            Show("Signed in — loading workspace…");
            return ConnectFollowUp.Research;
        }
        if (record.State is OAuthState.InBrowser or OAuthState.CodeShown && WebUrl(record.OpenUrl) is { } url)
        {
            if (url.AbsoluteUri != _openedGrantUrl)
            {
                _openedGrantUrl = url.AbsoluteUri;
                openUrl(url);
            }
            Show("Finish sign-in in your browser — Flash updates automatically.");
            return ConnectFollowUp.None;
        }
        return FollowReason(record);
    }

    private ConnectFollowUp FollowReason(OAuthGrantRecord record)
    {
        switch (record.Reason)
        {
            case OAuthReason.ClientIdMissing or OAuthReason.Unavailable:
                Show("OAuth isn't configured on this build — press Tab to paste an integration token below.");
                return ConnectFollowUp.FocusToken;
            case OAuthReason.Offline:
                Show("No internet connection. Try again when online.");
                return ConnectFollowUp.None;
            case OAuthReason.Declined:
                Show("Sign-in cancelled. Press Enter to try again.");
                return ConnectFollowUp.None;
            case OAuthReason.TimedOut or OAuthReason.CodeExpired:
                Show("Sign-in timed out. Press Enter to try again.");
                return ConnectFollowUp.None;
            case OAuthReason.None:
                if (record.State is OAuthState.Starting or OAuthState.Finishing)
                {
                    Show("Connecting…");
                }
                return ConnectFollowUp.None;
            default:
                Show("Sign-in failed — press Tab to paste an integration token or open Settings.");
                return ConnectFollowUp.FocusToken;
        }
    }

    // Only a web address is handed to the browser; anything else from a grant is ignored.
    private static Uri? WebUrl(string text) =>
        Uri.TryCreate(text, UriKind.Absolute, out var uri) && (uri.Scheme == Uri.UriSchemeHttps || uri.Scheme == Uri.UriSchemeHttp) ? uri : null;

    private void Show(string line)
    {
        Status = line;
        Changed?.Invoke();
    }
}

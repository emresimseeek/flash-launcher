using System.Globalization;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Plugins;

/// <summary>
/// Headless model for Plugin OAuth Sign-In (`PluginOAuth`, `SignInPlugin`, `SignOutPlugin`).
/// All OAuth state comes exclusively from the core snapshot; the UI never invents grant states.
/// </summary>
public sealed class PluginOAuthModel(
    ICoreClient core,
    Action<Uri>? openUrl = null,
    Action<string>? copyTransient = null)
{
    private string? _lastOpenedUrl;

    /// <summary>Currently selected plugin id.</summary>
    public string PluginId { get; private set; } = "";

    /// <summary>Whether the selected plugin declares an OAuth sign-in flow.</summary>
    public bool HasSignIn { get; private set; }

    /// <summary>Latest grant snapshot read from <see cref="ICoreClient.PluginOAuth"/>.</summary>
    public OAuthGrantRecord Record { get; private set; } = new();

    /// <summary>Last error returned by <see cref="SignIn"/> or <see cref="SignOut"/>.</summary>
    public string? ActionError { get; private set; }

    /// <summary>Raised whenever the OAuth snapshot or error line changes.</summary>
    public event Action? Changed;

    /// <summary>Display name of the OAuth provider.</summary>
    public string ProviderName => string.IsNullOrWhiteSpace(Record.ProviderName) ? "the service" : Record.ProviderName;

    /// <summary>Primary status sentence for <see cref="Record"/>.</summary>
    public string StatusLine => Record.State switch
    {
        OAuthState.SignedOut => $"Not signed in to {ProviderName}.",
        OAuthState.Starting => "Getting ready\u2026",
        OAuthState.InBrowser => "Finish signing in in your browser.",
        OAuthState.CodeShown => $"Enter this code at {Record.ShownUri}",
        OAuthState.Finishing => "Finishing\u2026",
        OAuthState.SignedIn => Record.SignedInAt > 0
            ? $"Signed in to {ProviderName} on {FormatDate(Record.SignedInAt)}."
            : $"Signed in to {ProviderName}.",
        OAuthState.SigningOut => "Signing out\u2026",
        _ => $"Not signed in to {ProviderName}.",
    };

    /// <summary>Formatted expiry text for a device-flow user code, or null when not shown.</summary>
    public string? CodeExpiresLine =>
        Record.State == OAuthState.CodeShown && Record.CodeExpiresAt > 0
            ? $"The code works until {DateTimeOffset.FromUnixTimeSeconds(Record.CodeExpiresAt).ToLocalTime().ToString("t", CultureInfo.CurrentCulture)}"
            : null;

    /// <summary>Fixed user-facing explanation for <see cref="OAuthGrantRecord.Reason"/>, or null when none.</summary>
    public string? ReasonLine => Record.Reason switch
    {
        OAuthReason.None => null,
        OAuthReason.Offline => "No internet connection. Try again when you are back online.",
        OAuthReason.Proxy => "The proxy refused the connection. Check your network settings.",
        OAuthReason.ProxyAutoUnsupported => "Automatic proxy configuration is not supported for sign-in.",
        OAuthReason.Tls => "Secure connection failed while contacting the provider.",
        OAuthReason.Declined => "Sign-in was cancelled.",
        OAuthReason.TimedOut => "Sign-in timed out. Try again.",
        OAuthReason.CodeExpired => "The sign-in code expired. Start sign-in again.",
        OAuthReason.Expired => $"Your {ProviderName} session expired. Sign in again.",
        OAuthReason.ScopesChanged => $"{ProviderName} permissions changed. Sign in again to update access.",
        OAuthReason.ClientIdChanged => "The OAuth client ID changed. Sign in again.",
        OAuthReason.ClientIdMissing => "Enter a client ID in this plugin's settings before signing in.",
        OAuthReason.PortInUse => "The local sign-in callback port is busy. Close conflicting apps and try again.",
        OAuthReason.Provider => Record.HostStatus > 0
            ? $"{ProviderName} rejected the request (HTTP {Record.HostStatus})."
            : $"{ProviderName} rejected the sign-in request.",
        OAuthReason.Server => $"{ProviderName} returned a server error. Try again shortly.",
        OAuthReason.RateLimited => $"{ProviderName} rate-limited sign-in. Wait a moment and try again.",
        OAuthReason.SecretStore => "Windows Credential Manager could not store the sign-in token.",
        OAuthReason.Unavailable => $"{ProviderName} sign-in is currently unavailable.",
        OAuthReason.AdminConsent => $"An administrator must approve access to {ProviderName} for your account.",
        _ => "Sign-in could not be completed.",
    };

    /// <summary>Informational flag notes shown under the status line.</summary>
    public IReadOnlyList<string> FlagNotes
    {
        get
        {
            var notes = new List<string>();
            if (Record.Flags.HasFlag(OAuthFlags.ScopesPartial))
            {
                notes.Add("Some requested permissions were not granted.");
            }
            if (Record.Flags.HasFlag(OAuthFlags.RevokeUnreached))
            {
                notes.Add("Signed out locally; the provider could not be reached to revoke the token.");
            }
            if (Record.Flags.HasFlag(OAuthFlags.DevelopmentRegistration))
            {
                notes.Add("Using a development OAuth registration.");
            }
            return notes;
        }
    }

    /// <summary>Selects <paramref name="pluginId"/> and reloads its OAuth snapshot when it supports sign-in.</summary>
    public void Select(string pluginId, bool hasSignIn)
    {
        if (!string.Equals(PluginId, pluginId, StringComparison.Ordinal))
        {
            _lastOpenedUrl = null;
        }
        PluginId = pluginId;
        HasSignIn = hasSignIn;
        Reload();
    }

    /// <summary>Re-reads the lock-free OAuth snapshot for <see cref="PluginId"/>.</summary>
    public void Reload()
    {
        if (!HasSignIn || string.IsNullOrWhiteSpace(PluginId))
        {
            Record = new OAuthGrantRecord();
            ActionError = null;
            _lastOpenedUrl = null;
            Changed?.Invoke();
            return;
        }
        try
        {
            var fresh = core.PluginOAuth(PluginId);
            Record = fresh;
            ActionError = null;
            AutoOpenIfNewUrl(fresh);
        }
        catch (FlashException)
        {
            Record = new OAuthGrantRecord();
        }
        Changed?.Invoke();
    }

    /// <summary>Handles an <see cref="OAuthChangedEvent"/> from the core.</summary>
    public void HandleOAuthChanged(string plugin)
    {
        if (string.Equals(plugin, PluginId, StringComparison.Ordinal))
        {
            Reload();
        }
    }

    /// <summary>Starts or resumes OAuth sign-in for the selected plugin.</summary>
    public bool SignIn()
    {
        if (string.IsNullOrWhiteSpace(PluginId))
        {
            return false;
        }
        ActionError = null;
        try
        {
            core.SignInPlugin(PluginId);
            Reload();
            return true;
        }
        catch (FlashException e)
        {
            ActionError = e.Message;
            Changed?.Invoke();
            return false;
        }
    }

    /// <summary>Cancels an active sign-in or revokes and removes the stored grant.</summary>
    public bool SignOut()
    {
        if (string.IsNullOrWhiteSpace(PluginId))
        {
            return false;
        }
        ActionError = null;
        try
        {
            core.SignOutPlugin(PluginId);
            Reload();
            return true;
        }
        catch (FlashException e)
        {
            ActionError = e.Message;
            Changed?.Invoke();
            return false;
        }
    }

    /// <summary>Re-opens the authorization URL in the system browser.</summary>
    public bool OpenBrowserAgain()
    {
        if (TryValidHttpUri(Record.OpenUrl) is not { } uri)
        {
            return false;
        }
        openUrl?.Invoke(uri);
        return true;
    }

    /// <summary>Opens the provider's account/grant management URL in the system browser.</summary>
    public bool OpenManageUrl()
    {
        if (TryValidHttpUri(Record.ManageUrl) is not { } uri)
        {
            return false;
        }
        openUrl?.Invoke(uri);
        return true;
    }

    /// <summary>Copies the device-flow user code to the clipboard.</summary>
    public bool CopyUserCode()
    {
        if (string.IsNullOrEmpty(Record.UserCode))
        {
            return false;
        }
        copyTransient?.Invoke(Record.UserCode);
        return true;
    }

    /// <summary>Copies the setup redirect URI for user-supplied OAuth client registrations.</summary>
    public bool CopySetupRedirectUri()
    {
        if (string.IsNullOrEmpty(Record.SetupRedirectUri))
        {
            return false;
        }
        copyTransient?.Invoke(Record.SetupRedirectUri);
        return true;
    }

    private void AutoOpenIfNewUrl(OAuthGrantRecord fresh)
    {
        if (fresh.State is not (OAuthState.InBrowser or OAuthState.CodeShown))
        {
            _lastOpenedUrl = null;
            return;
        }
        if (string.Equals(_lastOpenedUrl, fresh.OpenUrl, StringComparison.Ordinal))
        {
            return;
        }
        if (TryValidHttpUri(fresh.OpenUrl) is { } uri)
        {
            _lastOpenedUrl = fresh.OpenUrl;
            openUrl?.Invoke(uri);
        }
    }

    private static Uri? TryValidHttpUri(string raw) =>
        Uri.TryCreate(raw, UriKind.Absolute, out var uri)
        && (uri.Scheme == Uri.UriSchemeHttps || uri.Scheme == Uri.UriSchemeHttp)
            ? uri
            : null;

    private static string FormatDate(long unixSeconds) =>
        DateTimeOffset.FromUnixTimeSeconds(unixSeconds)
            .ToLocalTime()
            .ToString("d", CultureInfo.CurrentCulture);
}

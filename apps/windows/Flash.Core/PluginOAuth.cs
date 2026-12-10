using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Lifecycle state of a plugin OAuth grant; same numbers as <c>FlashOAuthState</c>.</summary>
public enum OAuthState : uint
{
    /// <summary>Not signed in.</summary>
    SignedOut = 0,
    /// <summary>Preparing the authorization flow.</summary>
    Starting = 1,
    /// <summary>Waiting for the user to finish sign-in in the browser.</summary>
    InBrowser = 2,
    /// <summary>Showing a device-flow user code while polling.</summary>
    CodeShown = 3,
    /// <summary>Exchanging the authorization code for tokens.</summary>
    Finishing = 4,
    /// <summary>Signed in with an active grant.</summary>
    SignedIn = 5,
    /// <summary>Revoking and removing the grant.</summary>
    SigningOut = 6,
}

/// <summary>Why the last OAuth operation failed or sign-in is required; same numbers as <c>FlashOAuthReason</c>.</summary>
public enum OAuthReason : uint
{
    /// <summary>No error or pending reason.</summary>
    None = 0,
    /// <summary>Network is unreachable or offline.</summary>
    Offline = 1,
    /// <summary>Proxy authentication or connection failed.</summary>
    Proxy = 2,
    /// <summary>Automatic proxy configuration is unsupported.</summary>
    ProxyAutoUnsupported = 3,
    /// <summary>TLS verification or handshake failed.</summary>
    Tls = 4,
    /// <summary>The user declined or cancelled sign-in.</summary>
    Declined = 5,
    /// <summary>Authorization timed out.</summary>
    TimedOut = 6,
    /// <summary>Device-flow user code expired.</summary>
    CodeExpired = 7,
    /// <summary>The grant expired or was revoked.</summary>
    Expired = 8,
    /// <summary>Requested scopes changed; re-authorization required.</summary>
    ScopesChanged = 9,
    /// <summary>Configured client ID changed; re-authorization required.</summary>
    ClientIdChanged = 10,
    /// <summary>Required user client ID is missing.</summary>
    ClientIdMissing = 11,
    /// <summary>Loopback callback port could not be bound.</summary>
    PortInUse = 12,
    /// <summary>Provider rejected the OAuth request.</summary>
    Provider = 13,
    /// <summary>Provider or relay returned a server error.</summary>
    Server = 14,
    /// <summary>Provider rate-limited the request.</summary>
    RateLimited = 15,
    /// <summary>OS secret store read or write failed.</summary>
    SecretStore = 16,
    /// <summary>Registration or service is unavailable.</summary>
    Unavailable = 17,
    /// <summary>Tenant administrator consent is required.</summary>
    AdminConsent = 18,
}

/// <summary>Flags on <see cref="OAuthGrantRecord"/>; same bits as <c>FLASH_OAUTH_FLAG_*</c>.</summary>
[Flags]
public enum OAuthFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>Grant uses a development OAuth client registration.</summary>
    DevelopmentRegistration = NativeMethods.FLASH_OAUTH_FLAG_DEVELOPMENT_REGISTRATION,
    /// <summary>Token exchange is routed through the Flash relay server.</summary>
    ThroughFlashServer = NativeMethods.FLASH_OAUTH_FLAG_THROUGH_FLASH_SERVER,
    /// <summary>Plugin requires a user-supplied OAuth client ID.</summary>
    UserClientId = NativeMethods.FLASH_OAUTH_FLAG_USER_CLIENT_ID,
    /// <summary>Provider uses device authorization flow.</summary>
    DeviceFlow = NativeMethods.FLASH_OAUTH_FLAG_DEVICE_FLOW,
    /// <summary>Provider granted fewer scopes than requested.</summary>
    ScopesPartial = NativeMethods.FLASH_OAUTH_FLAG_SCOPES_PARTIAL,
    /// <summary>Sign-out could not reach the provider revoke endpoint.</summary>
    RevokeUnreached = NativeMethods.FLASH_OAUTH_FLAG_REVOKE_UNREACHED,
}

/// <summary>A plugin's OAuth sign-in state or grant changed.</summary>
public sealed record OAuthChangedEvent(string Plugin) : FlashEvent;

/// <summary>Snapshot of a plugin's OAuth grant returned by <see cref="Core.PluginOAuth"/>.</summary>
public sealed record OAuthGrantRecord(
    OAuthState State = OAuthState.SignedOut,
    OAuthReason Reason = OAuthReason.None,
    OAuthFlags Flags = OAuthFlags.None,
    int HostStatus = 0,
    long SignedInAt = 0,
    long CodeExpiresAt = 0,
    string ProviderName = "",
    string OpenUrl = "",
    string ShownUri = "",
    string UserCode = "",
    string SetupRedirectUri = "",
    string ManageUrl = "")
{
    internal static OAuthGrantRecord FromNative(ReadOnlySpan<byte> record, ReadOnlySpan<byte> raw, uint textOffset)
    {
        var rawState = MemoryMarshal.Read<uint>(record);
        var state = rawState <= (uint)OAuthState.SigningOut
            ? (OAuthState)rawState
            : OAuthState.SignedOut;
        var rawReason = MemoryMarshal.Read<uint>(record[4..]);
        var reason = rawReason <= (uint)OAuthReason.AdminConsent
            ? (OAuthReason)rawReason
            : OAuthReason.Server;
        var flags = (OAuthFlags)MemoryMarshal.Read<uint>(record[8..]);
        var hostStatus = MemoryMarshal.Read<int>(record[12..]);
        var signedInAt = MemoryMarshal.Read<long>(record[16..]);
        var codeExpiresAt = MemoryMarshal.Read<long>(record[24..]);
        return new OAuthGrantRecord(
            state,
            reason,
            flags,
            hostStatus,
            signedInAt,
            codeExpiresAt,
            ListBlock.Text(record, 32, raw, textOffset),
            ListBlock.Text(record, 40, raw, textOffset),
            ListBlock.Text(record, 48, raw, textOffset),
            ListBlock.Text(record, 56, raw, textOffset),
            ListBlock.Text(record, 64, raw, textOffset),
            ListBlock.Text(record, 72, raw, textOffset));
    }
}

/// <summary>Plugin OAuth sign-in, sign-out, and grant inspection operations.</summary>
public sealed partial class Core
{
    /// <summary>Reads the current OAuth grant snapshot for <paramref name="plugin"/>.</summary>
    public unsafe OAuthGrantRecord PluginOAuth(string plugin)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        var bytes = Encoding.UTF8.GetBytes(plugin);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_oauth_get(lease.Raw, ptr, (nuint)bytes.Length, &block, &error);
        }
        FlashException.Check(status, error);
        var list = ListBlock.Read(
            block,
            FlashListKind.PluginOauth,
            sizeof(FlashOAuthGrantRecord),
            static (record, raw, textOffset) => OAuthGrantRecord.FromNative(record, raw, textOffset));
        return list.Count > 0 ? list[0] : new OAuthGrantRecord();
    }

    /// <summary>Queues an OAuth sign-in for <paramref name="plugin"/> without blocking.</summary>
    public unsafe void SignInPlugin(string plugin)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        var bytes = Encoding.UTF8.GetBytes(plugin);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_oauth_sign_in(lease.Raw, ptr, (nuint)bytes.Length, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Cancels an in-flight OAuth sign-in or removes the stored grant for <paramref name="plugin"/>.</summary>
    public unsafe void SignOutPlugin(string plugin)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        var bytes = Encoding.UTF8.GetBytes(plugin);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_oauth_sign_out(lease.Raw, ptr, (nuint)bytes.Length, &error);
        }
        FlashException.Check(status, error);
    }
}

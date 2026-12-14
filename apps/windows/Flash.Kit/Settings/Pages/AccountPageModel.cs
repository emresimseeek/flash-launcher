using System.Globalization;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>What the sidebar's account card shows: a name line, a status line and the avatar's initial.</summary>
/// <param name="Title">The name line: the signed-in email, else "Flash Account".</param>
/// <param name="Caption">The status line under it.</param>
/// <param name="Initial">The avatar's letter, or null to draw the glyph.</param>
public readonly record struct AccountSummary(string Title, string Caption, string? Initial)
{
    /// <summary>The name line of every state without an email.</summary>
    public const string ProductName = "Flash Account";

    /// <summary>The summary of <paramref name="record"/>; null (no account service) reads as local only.</summary>
    public static AccountSummary Of(AccountRecord? record)
    {
        if (record is null)
        {
            return new(ProductName, "Local only", null);
        }
        return record.State switch
        {
            AccountState.SignedIn when record.Email.Length > 0 =>
                new(record.Email, record.Flags.HasFlag(AccountFlags.Stale) ? "Signed in, not checked yet" : "Signed in", InitialOf(record.Email)),
            AccountState.SignedIn => new(ProductName, "Signed in", null),
            AccountState.Starting => new(ProductName, "Getting sign-in code…", null),
            AccountState.AwaitingApproval => new(ProductName, "Approve in browser", null),
            AccountState.SigningOut => new(ProductName, "Signing out…", null),
            _ => new(ProductName, record.Flags.HasFlag(AccountFlags.Server) ? "Sign in & Sync" : "Local only", null),
        };
    }

    private static string? InitialOf(string email) =>
        email.Length > 0 && char.IsLetterOrDigit(email[0]) ? char.ToUpperInvariant(email[0]).ToString() : null;
}

/// <summary>
/// The Flash Account page, as the Mac's account tab: who is signed in, the device-code sign-in while it waits for
/// approval, and the server's notices. Reading the record is the core's lock-free snapshot, which touches neither the
/// network nor the secret store; only a signed-in account is asked to refresh, and only when the page appears.
/// </summary>
public sealed class AccountPageModel : PageModel
{
    /// <summary>The pseudo-section an account event reloads (the core sends no settings section for it).</summary>
    public const string Section = "account";

    /// <summary>The sections whose change reloads this model.</summary>
    public static IReadOnlyList<string> Sections { get; } = [Section];

    private readonly Action<Uri>? _openUrl;
    private readonly Action<string>? _copyTransient;
    private string? _openedCode;

    /// <summary>A model over the core; <paramref name="openUrl"/> opens the browser and <paramref name="copyTransient"/>
    /// copies the sign-in code without it entering the clipboard history.</summary>
    public AccountPageModel(ICoreClient core, Action<Uri>? openUrl = null, Action<string>? copyTransient = null) : base(core)
    {
        _openUrl = openUrl;
        _copyTransient = copyTransient;
    }

    /// <summary>The account now; null when the app has no account service.</summary>
    public AccountRecord? Record { get; private set; }

    /// <summary>The state now; signed out without an account service.</summary>
    public AccountState State => Record?.State ?? AccountState.SignedOut;

    /// <summary>Whether an account server is configured, so signing in is offered at all.</summary>
    public bool IsServerConfigured => Record?.Flags.HasFlag(AccountFlags.Server) == true;

    /// <summary>The sidebar card's lines for the record now.</summary>
    public AccountSummary Summary => AccountSummary.Of(Record);

    /// <inheritdoc />
    public override void Reload()
    {
        try
        {
            Record = Core.Account();
        }
        catch (FlashException e)
        {
            AppLog.Warn($"account not read kind={e.Kind}");
            Record = null;
        }
        OpenNewCode();
        RaiseChanged();
    }

    /// <summary>The page came on screen: a signed-in account is checked again; a signed-out one reads nothing more.</summary>
    public void Appeared()
    {
        Reload();
        if (State == AccountState.SignedIn)
        {
            _ = Write("action", Core.RefreshAccount);
        }
    }

    /// <summary>Starts the device-code sign-in.</summary>
    public void SignIn() => Write("action", Core.SignIn);

    /// <summary>Cancels a sign-in in progress, or signs out.</summary>
    public void SignOut() => Write("action", Core.SignOut);

    /// <summary>Asks the core to read the signed-in account again.</summary>
    public void Refresh()
    {
        if (State == AccountState.SignedIn)
        {
            _ = Write("action", Core.RefreshAccount);
        }
    }

    /// <summary>Copies the sign-in code.</summary>
    public void CopyCode()
    {
        if (Record is { State: AccountState.AwaitingApproval, UserCode.Length: > 0 } record)
        {
            _copyTransient?.Invoke(record.UserCode);
        }
    }

    /// <summary>Opens the verification page again.</summary>
    public void OpenBrowser()
    {
        if (VerificationUrl is { } url)
        {
            _openUrl?.Invoke(url);
        }
    }

    /// <summary>Opens the account's page on the website.</summary>
    public void OpenManage()
    {
        if (WebUrl(Record?.ManageUrl) is { } url)
        {
            _openUrl?.Invoke(url);
        }
    }

    /// <summary>Whether the website's account page can be opened.</summary>
    public bool CanManage => WebUrl(Record?.ManageUrl) is not null;

    /// <summary>The page the browser opens to approve the code: the complete link when the server gave one.</summary>
    public Uri? VerificationUrl =>
        Record is not { } r ? null : WebUrl(r.VerificationUriComplete.Length > 0 ? r.VerificationUriComplete : r.VerificationUri);

    /// <summary>The verification address without its scheme, as the user reads it.</summary>
    public string VerificationHost
    {
        get
        {
            var raw = Record?.VerificationUri ?? "";
            var at = raw.IndexOf("://", StringComparison.Ordinal);
            return at < 0 ? raw : raw[(at + 3)..];
        }
    }

    /// <summary>The headline of the account card for the state now.</summary>
    public string Headline => Record switch
    {
        { State: AccountState.SignedIn, Email.Length: > 0 } r => r.Email,
        { State: AccountState.AwaitingApproval } r => $"Approve in browser: {r.UserCode}",
        { State: AccountState.Starting } => "Getting sign-in code…",
        { State: AccountState.SigningOut } => "Signing out…",
        _ => AccountSummary.ProductName,
    };

    /// <summary>The line under the headline.</summary>
    public string Detail => State switch
    {
        AccountState.SignedIn => TwoFactorText,
        AccountState.AwaitingApproval => CodeExpiresText is { } until
            ? $"Check {VerificationHost} and confirm this code. {until}"
            : $"Check {VerificationHost} and confirm this code.",
        AccountState.Starting or AccountState.SigningOut => "",
        _ => IsServerConfigured
            ? "Sign in to sync settings, snippets, and quicklinks. Flash works without one."
            : "Everything stays on this PC. Sign in only if you want to sync across devices.",
    };

    /// <summary>The two-factor line of a signed-in account.</summary>
    public string TwoFactorText => Record is { } r && r.Flags.HasFlag(AccountFlags.TwoFactor)
        ? $"Two-factor sign-in: On ({r.BackupCodesLeft} backup codes left)"
        : "Two-factor sign-in: Off";

    /// <summary>When the sign-in code stops working, or null.</summary>
    public string? CodeExpiresText => Record is { State: AccountState.AwaitingApproval, CodeExpiresAt: > 0 } r
        ? $"The code works until {DateTimeOffset.FromUnixTimeSeconds(r.CodeExpiresAt).ToLocalTime().ToString("t", CultureInfo.CurrentCulture)}."
        : null;

    /// <summary>The development server line, or null.</summary>
    public string? DevelopmentServerText => Record is { State: AccountState.SignedOut, ServerOrigin.Length: > 0 } r
        && r.Flags.HasFlag(AccountFlags.DevelopmentServer) && r.Flags.HasFlag(AccountFlags.Server)
            ? $"Development server: {r.ServerOrigin}"
            : null;

    /// <summary>The failed action's line, else the reason the core gave, or null.</summary>
    public string? ProblemText => ErrorOf("action") ?? (Record is { } r ? ReasonText(r.Reason, r.HostStatus) : null);

    /// <summary>The server's notices about a signed-in account, in the Mac's order.</summary>
    public IReadOnlyList<string> Banners
    {
        get
        {
            if (Record is not { State: AccountState.SignedIn } r)
            {
                return [];
            }
            var lines = new List<string>(3);
            if (r.Flags.HasFlag(AccountFlags.RecoveryDue))
            {
                lines.Add("Two-factor recovery can now be finished. If this wasn't you, cancel it on the website now.");
            }
            else if (r.Flags.HasFlag(AccountFlags.RecoveryWaiting))
            {
                lines.Add($"Someone started turning off two-factor sign-in for your Flash account. It can be finished on {Date(r.RecoveryCompletesAt)}.");
            }
            if (r.Flags.HasFlag(AccountFlags.DeletionPending) && r.DeletionPurgeAt > 0)
            {
                lines.Add($"This account will be deleted on {Date(r.DeletionPurgeAt)}. Cancel the deletion on the website.");
            }
            if (r.Flags.HasFlag(AccountFlags.EmailChangeOpen) && r.EmailChangedAt > 0 && r.EmailRevertUntil > 0)
            {
                lines.Add($"Your address was changed on {Date(r.EmailChangedAt)}. The previous address can undo the change until {Date(r.EmailRevertUntil)}.");
            }
            return lines;
        }
    }

    /// <summary>The fixed line for a reason, or null for none; the Mac's words with this PC's names.</summary>
    public static string? ReasonText(AccountReason reason, int hostStatus) => reason switch
    {
        AccountReason.None => null,
        AccountReason.Offline => "Flash can't reach the server. Check your connection.",
        AccountReason.Proxy => "The proxy refused the connection. Flash doesn't support proxies that ask for a password yet.",
        AccountReason.ProxyAutoUnsupported => "This network sets its proxy automatically, which Flash doesn't support yet. Set the proxy in Settings > Advanced.",
        AccountReason.Tls => "The server's certificate wasn't trusted. Networks that inspect secure connections aren't supported yet.",
        AccountReason.Declined => "Sign-in was declined in the browser.",
        AccountReason.CodeExpired => "The sign-in code expired. Try again.",
        AccountReason.SessionEnded => "You were signed out because this PC's session ended on the server.",
        AccountReason.SecretStore => $"Flash couldn't use Windows Credential Manager (error {hostStatus.ToString(CultureInfo.InvariantCulture)}).",
        AccountReason.Server => "The server had a problem. Try again later.",
        AccountReason.RateLimited => "Too many attempts. Try again in a few minutes.",
        AccountReason.SignOutUnreached => "Signed out on this PC. Flash could not reach the server to end the session there. Sign it out on the website, or it ends by itself after 90 days unused.",
        _ => null,
    };

    // As the Mac does, a new code opens the browser once by itself; the same code never opens it twice.
    private void OpenNewCode()
    {
        if (Record is { State: AccountState.AwaitingApproval, UserCode.Length: > 0 } r)
        {
            if (_openedCode != r.UserCode)
            {
                _openedCode = r.UserCode;
                OpenBrowser();
            }
            return;
        }
        _openedCode = null;
    }

    // Only an absolute web address is ever handed to the shell.
    private static Uri? WebUrl(string? raw) =>
        Uri.TryCreate(raw, UriKind.Absolute, out var url) && (url.Scheme == Uri.UriSchemeHttps || url.Scheme == Uri.UriSchemeHttp) ? url : null;

    private static string Date(long unixSeconds) =>
        DateTimeOffset.FromUnixTimeSeconds(unixSeconds).ToLocalTime().ToString("d", CultureInfo.CurrentCulture);
}

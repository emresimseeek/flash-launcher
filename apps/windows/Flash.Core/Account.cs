using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Status codes returned by <see cref="ICoreHostServices"/> implementations to the native core.</summary>
public enum HostStatus : uint
{
    /// <summary>Operation succeeded.</summary>
    Ok = NativeMethods.FLASH_HOST_OK,
    /// <summary>Key was not found in the secret store.</summary>
    NotFound = NativeMethods.FLASH_HOST_NOT_FOUND,
    /// <summary>User denied access or the secret store cannot prompt.</summary>
    Denied = NativeMethods.FLASH_HOST_DENIED,
    /// <summary>Value did not fit in the caller buffer.</summary>
    TooLarge = NativeMethods.FLASH_HOST_TOO_LARGE,
    /// <summary>Any other host error.</summary>
    Failed = NativeMethods.FLASH_HOST_FAILED,
}

/// <summary>Exception thrown by <see cref="ICoreHostServices"/> to report a mapped status and OS error number.</summary>
public sealed class HostServicesException(HostStatus status, int osStatus = 0) : Exception($"Host service failed: {status} ({osStatus})")
{
    /// <summary>Mapped host status code.</summary>
    public HostStatus Status { get; } = status;

    /// <summary>Underlying OS error number.</summary>
    public int OsStatus { get; } = osStatus;
}

/// <summary>App-provided OS secret store and proxy-settings callbacks invoked from the core's cloud thread.</summary>
public interface ICoreHostServices
{
    /// <summary>Reads the secret under <paramref name="key"/>, returning <see langword="null"/> when missing.</summary>
    byte[]? ReadSecret(string key);

    /// <summary>Replaces or inserts <paramref name="value"/> under <paramref name="key"/>.</summary>
    void WriteSecret(string key, ReadOnlySpan<byte> value);

    /// <summary>Deletes <paramref name="key"/>; deleting a missing key succeeds.</summary>
    void DeleteSecret(string key);

    /// <summary>Reads the OS proxy settings as plain UTF-8 <c>key=value</c> lines.</summary>
    string ReadProxySettings();
}

/// <summary>Lifecycle state of the Flash account.</summary>
public enum AccountState : uint
{
    /// <summary>Signed out.</summary>
    SignedOut = (uint)FlashAccountState.SignedOut,
    /// <summary>Requesting a device sign-in code.</summary>
    Starting = (uint)FlashAccountState.Starting,
    /// <summary>Showing the user code and polling for approval.</summary>
    AwaitingApproval = (uint)FlashAccountState.AwaitingApproval,
    /// <summary>Signed in.</summary>
    SignedIn = (uint)FlashAccountState.SignedIn,
    /// <summary>Signing out and revoking the session.</summary>
    SigningOut = (uint)FlashAccountState.SigningOut,
}

/// <summary>Why the last account operation failed or the user was signed out.</summary>
public enum AccountReason : uint
{
    /// <summary>No error.</summary>
    None = (uint)FlashAccountReason.None,
    /// <summary>Server unreachable.</summary>
    Offline = (uint)FlashAccountReason.Offline,
    /// <summary>Proxy refused CONNECT.</summary>
    Proxy = (uint)FlashAccountReason.Proxy,
    /// <summary>OS reports automatic proxy configuration only.</summary>
    ProxyAutoUnsupported = (uint)FlashAccountReason.ProxyAutoUnsupported,
    /// <summary>Server certificate was not trusted.</summary>
    Tls = (uint)FlashAccountReason.Tls,
    /// <summary>Sign-in declined in the browser.</summary>
    Declined = (uint)FlashAccountReason.Declined,
    /// <summary>Sign-in code expired before approval.</summary>
    CodeExpired = (uint)FlashAccountReason.CodeExpired,
    /// <summary>Session ended on the server.</summary>
    SessionEnded = (uint)FlashAccountReason.SessionEnded,
    /// <summary>OS secret store failed or denied access.</summary>
    SecretStore = (uint)FlashAccountReason.SecretStore,
    /// <summary>Unexpected server response.</summary>
    Server = (uint)FlashAccountReason.Server,
    /// <summary>Rate limited by the server.</summary>
    RateLimited = (uint)FlashAccountReason.RateLimited,
    /// <summary>Local sign-out succeeded, but server revoke could not be reached.</summary>
    SignOutUnreached = (uint)FlashAccountReason.SignOutUnreached,
}

/// <summary>Account record flag bits (<c>FLASH_ACCOUNT_FLAG_*</c>).</summary>
[Flags]
public enum AccountFlags : uint
{
    /// <summary>No flags set.</summary>
    None = 0,
    /// <summary>An account server is configured.</summary>
    Server = NativeMethods.FLASH_ACCOUNT_FLAG_SERVER,
    /// <summary>Active server is a developer-mode development origin.</summary>
    DevelopmentServer = NativeMethods.FLASH_ACCOUNT_FLAG_DEVELOPMENT_SERVER,
    /// <summary>Signed in, last account read failed or not yet completed.</summary>
    Stale = NativeMethods.FLASH_ACCOUNT_FLAG_STALE,
    /// <summary>Two-factor sign-in is enabled.</summary>
    TwoFactor = NativeMethods.FLASH_ACCOUNT_FLAG_TWO_FACTOR,
    /// <summary>Account deletion is pending.</summary>
    DeletionPending = NativeMethods.FLASH_ACCOUNT_FLAG_DELETION_PENDING,
    /// <summary>Two-factor recovery is in its waiting period.</summary>
    RecoveryWaiting = NativeMethods.FLASH_ACCOUNT_FLAG_RECOVERY_WAITING,
    /// <summary>Two-factor recovery can now be finished.</summary>
    RecoveryDue = NativeMethods.FLASH_ACCOUNT_FLAG_RECOVERY_DUE,
    /// <summary>Recent email change can still be reverted.</summary>
    EmailChangeOpen = NativeMethods.FLASH_ACCOUNT_FLAG_EMAIL_CHANGE_OPEN,
}

/// <summary>One-shot notice bits carried by <see cref="AccountChangedEvent"/>.</summary>
[Flags]
public enum AccountNotices : uint
{
    /// <summary>No notice due.</summary>
    None = 0,
    /// <summary>Two-factor recovery started.</summary>
    RecoveryWaiting = NativeMethods.FLASH_ACCOUNT_NOTICE_RECOVERY_WAITING,
    /// <summary>Two-factor recovery is now due.</summary>
    RecoveryDue = NativeMethods.FLASH_ACCOUNT_NOTICE_RECOVERY_DUE,
}

/// <summary>The Flash account state or record changed; re-read <see cref="Core.Account"/>.</summary>
public sealed record AccountChangedEvent(AccountNotices Notices) : FlashEvent;

/// <summary>Snapshot of the Flash account returned by <see cref="Core.Account"/>.</summary>
public sealed record AccountRecord(
    AccountState State,
    AccountReason Reason,
    AccountFlags Flags,
    uint BackupCodesLeft,
    long CodeExpiresAt,
    long CheckedAt,
    long DeletionPurgeAt,
    long RecoveryRequestedAt,
    long RecoveryCompletesAt,
    long EmailChangedAt,
    long EmailRevertUntil,
    int HostStatus,
    string Email,
    string UserCode,
    string VerificationUri,
    string VerificationUriComplete,
    string ManageUrl,
    string ServerOrigin)
{
    internal static AccountRecord FromNative(ReadOnlySpan<byte> record, ReadOnlySpan<byte> block, uint textOffset)
    {
        var rawState = MemoryMarshal.Read<uint>(record[0..]);
        var rawReason = MemoryMarshal.Read<uint>(record[4..]);
        var state = Enum.IsDefined((AccountState)rawState) ? (AccountState)rawState : AccountState.SignedOut;
        var reason = Enum.IsDefined((AccountReason)rawReason) ? (AccountReason)rawReason : AccountReason.Server;
        return new AccountRecord(
            State: state,
            Reason: reason,
            Flags: (AccountFlags)MemoryMarshal.Read<uint>(record[8..]),
            BackupCodesLeft: MemoryMarshal.Read<uint>(record[12..]),
            CodeExpiresAt: MemoryMarshal.Read<long>(record[16..]),
            CheckedAt: MemoryMarshal.Read<long>(record[24..]),
            DeletionPurgeAt: MemoryMarshal.Read<long>(record[32..]),
            RecoveryRequestedAt: MemoryMarshal.Read<long>(record[40..]),
            RecoveryCompletesAt: MemoryMarshal.Read<long>(record[48..]),
            EmailChangedAt: MemoryMarshal.Read<long>(record[56..]),
            EmailRevertUntil: MemoryMarshal.Read<long>(record[64..]),
            HostStatus: MemoryMarshal.Read<int>(record[72..]),
            Email: ListBlock.Text(record, 80, block, textOffset),
            UserCode: ListBlock.Text(record, 88, block, textOffset),
            VerificationUri: ListBlock.Text(record, 96, block, textOffset),
            VerificationUriComplete: ListBlock.Text(record, 104, block, textOffset),
            ManageUrl: ListBlock.Text(record, 112, block, textOffset),
            ServerOrigin: ListBlock.Text(record, 120, block, textOffset));
    }
}

internal static unsafe class HostServicesTrampolines
{
    internal static FlashHostServices MakeTable(GCHandle handle) => new()
    {
        struct_size = (uint)sizeof(FlashHostServices),
        ctx = (void*)GCHandle.ToIntPtr(handle),
        secret_read = &SecretRead,
        secret_write = &SecretWrite,
        secret_delete = &SecretDelete,
        proxy_read = &ProxyRead,
    };

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static uint SecretRead(void* ctx, byte* key, nuint keyLen, byte* buf, nuint bufCap, nuint* outLen, int* outOsStatus)
    {
        if (outLen != null)
        {
            *outLen = 0;
        }
        if (outOsStatus != null)
        {
            *outOsStatus = 0;
        }
        try
        {
            if (ctx == null || key == null || buf == null || outLen == null)
            {
                return NativeMethods.FLASH_HOST_FAILED;
            }
            var host = (ICoreHostServices)GCHandle.FromIntPtr((nint)ctx).Target!;
            var keyStr = Encoding.UTF8.GetString(new ReadOnlySpan<byte>(key, (int)keyLen));
            var data = host.ReadSecret(keyStr);
            if (data == null)
            {
                return NativeMethods.FLASH_HOST_NOT_FOUND;
            }
            if ((nuint)data.Length > bufCap)
            {
                return NativeMethods.FLASH_HOST_TOO_LARGE;
            }
            data.CopyTo(new Span<byte>(buf, (int)bufCap));
            *outLen = (nuint)data.Length;
            return NativeMethods.FLASH_HOST_OK;
        }
        catch (HostServicesException ex)
        {
            if (outOsStatus != null)
            {
                *outOsStatus = ex.OsStatus;
            }
            return (uint)ex.Status;
        }
        catch
        {
            return NativeMethods.FLASH_HOST_FAILED;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static uint SecretWrite(void* ctx, byte* key, nuint keyLen, byte* value, nuint valueLen, int* outOsStatus)
    {
        if (outOsStatus != null)
        {
            *outOsStatus = 0;
        }
        try
        {
            if (ctx == null || key == null || value == null)
            {
                return NativeMethods.FLASH_HOST_FAILED;
            }
            var host = (ICoreHostServices)GCHandle.FromIntPtr((nint)ctx).Target!;
            var keyStr = Encoding.UTF8.GetString(new ReadOnlySpan<byte>(key, (int)keyLen));
            host.WriteSecret(keyStr, new ReadOnlySpan<byte>(value, (int)valueLen));
            return NativeMethods.FLASH_HOST_OK;
        }
        catch (HostServicesException ex)
        {
            if (outOsStatus != null)
            {
                *outOsStatus = ex.OsStatus;
            }
            return (uint)ex.Status;
        }
        catch
        {
            return NativeMethods.FLASH_HOST_FAILED;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static uint SecretDelete(void* ctx, byte* key, nuint keyLen, int* outOsStatus)
    {
        if (outOsStatus != null)
        {
            *outOsStatus = 0;
        }
        try
        {
            if (ctx == null || key == null)
            {
                return NativeMethods.FLASH_HOST_FAILED;
            }
            var host = (ICoreHostServices)GCHandle.FromIntPtr((nint)ctx).Target!;
            var keyStr = Encoding.UTF8.GetString(new ReadOnlySpan<byte>(key, (int)keyLen));
            host.DeleteSecret(keyStr);
            return NativeMethods.FLASH_HOST_OK;
        }
        catch (HostServicesException ex)
        {
            if (outOsStatus != null)
            {
                *outOsStatus = ex.OsStatus;
            }
            return (uint)ex.Status;
        }
        catch
        {
            return NativeMethods.FLASH_HOST_FAILED;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static uint ProxyRead(void* ctx, byte* buf, nuint bufCap, nuint* outLen, int* outOsStatus)
    {
        if (outLen != null)
        {
            *outLen = 0;
        }
        if (outOsStatus != null)
        {
            *outOsStatus = 0;
        }
        try
        {
            if (ctx == null || buf == null || outLen == null)
            {
                return NativeMethods.FLASH_HOST_FAILED;
            }
            var host = (ICoreHostServices)GCHandle.FromIntPtr((nint)ctx).Target!;
            var text = host.ReadProxySettings() ?? string.Empty;
            var bytes = Encoding.UTF8.GetBytes(text);
            if ((nuint)bytes.Length > bufCap)
            {
                return NativeMethods.FLASH_HOST_TOO_LARGE;
            }
            bytes.CopyTo(new Span<byte>(buf, (int)bufCap));
            *outLen = (nuint)bytes.Length;
            return NativeMethods.FLASH_HOST_OK;
        }
        catch (HostServicesException ex)
        {
            if (outOsStatus != null)
            {
                *outOsStatus = ex.OsStatus;
            }
            return (uint)ex.Status;
        }
        catch
        {
            return NativeMethods.FLASH_HOST_FAILED;
        }
    }
}

public sealed partial class Core
{
    /// <summary>Lock-free read of the current Flash account state and record.</summary>
    public unsafe AccountRecord Account()
    {
        using var lease = Acquire();
        FlashListHeader* list = null;
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_account_get(lease.Raw, &list, &error), error);
        var items = ListBlock.Read(list, FlashListKind.Account, sizeof(FlashAccountRecord), AccountRecord.FromNative);
        if (items.Count != 1)
        {
            throw new FlashException(FlashErrorKind.Internal, "account list block did not contain 1 record", "");
        }
        return items[0];
    }

    /// <summary>Starts a device-code sign-in. Non-blocking.</summary>
    public unsafe void SignIn()
    {
        using var lease = Acquire();
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_account_sign_in(lease.Raw, &error), error);
    }

    /// <summary>Cancels a sign-in in progress or signs out. Non-blocking.</summary>
    public unsafe void SignOut()
    {
        using var lease = Acquire();
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_account_sign_out(lease.Raw, &error), error);
    }

    /// <summary>Requests an account read now (rate-limited inside the core). Non-blocking.</summary>
    public unsafe void RefreshAccount()
    {
        using var lease = Acquire();
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_account_refresh(lease.Raw, &error), error);
    }

    /// <summary>Test hook: runs a secret write/read/delete and proxy read roundtrip on the calling thread.</summary>
    public unsafe void TestHostServicesRoundtrip()
    {
        using var lease = Acquire();
        FlashError* error = null;
        FlashException.Check(NativeMethods.flash_test_host_services_roundtrip(lease.Raw, &error), error);
    }
}

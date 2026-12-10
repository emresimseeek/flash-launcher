using System.Security.Cryptography;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Outcome of a password-manager secret fetch; same numbers as <c>FlashSecretOutcome</c>.</summary>
public enum SecretOutcome : uint
{
    /// <summary>Secret bytes are available to copy.</summary>
    Copied = 0,
    /// <summary>Fetch failed; see the event's message.</summary>
    Failed = 1,
}

/// <summary>Kind of secret fetched from a password manager; same numbers as <c>FlashSecretKind</c>.</summary>
public enum SecretKind : uint
{
    /// <summary>A login password.</summary>
    Password = 0,
    /// <summary>A one-time password code.</summary>
    OneTimeCode = 1,
}

/// <summary>A secret fetch completed; wipe <see cref="SecretBytes"/> immediately after copying.</summary>
public sealed record SecretReadyEvent(
    SecretOutcome Outcome,
    ulong RunId,
    byte[] SecretBytes,
    string Message,
    SecretKind Kind,
    uint ClearAfterMs) : FlashEvent
{
    /// <summary>Overwrites <see cref="SecretBytes"/> in place with zeros.</summary>
    public void Wipe() => CryptographicOperations.ZeroMemory(SecretBytes);

    internal static unsafe SecretReadyEvent Copy(in FlashSecretReady raw)
    {
        byte[] bytes;
        if (raw.secret.ptr != null && raw.secret.len > 0)
        {
            var len = checked((int)raw.secret.len);
            bytes = new byte[len];
            new ReadOnlySpan<byte>(raw.secret.ptr, len).CopyTo(bytes);
        }
        else
        {
            bytes = [];
        }

        return new SecretReadyEvent(
            (SecretOutcome)raw.outcome,
            raw.run_id,
            bytes,
            Strings.Read(raw.message),
            (SecretKind)raw.kind,
            raw.clear_after_ms);
    }
}

/// <summary>Lock status of Bitwarden's vault; same numbers as <c>FlashVaultStatus</c>.</summary>
public enum VaultStatus : uint
{
    /// <summary>The vault is locked.</summary>
    Locked = 0,
    /// <summary>The vault is unlocked.</summary>
    Unlocked = 1,
}

/// <summary>Bitwarden's vault lock state or idle lock deadline changed.</summary>
public sealed record VaultStateEvent(
    VaultStatus Status,
    ulong RunId,
    string Message,
    ulong LockAfterMs) : FlashEvent
{
    internal static unsafe VaultStateEvent Copy(in FlashVaultState raw) =>
        new((VaultStatus)raw.status, raw.run_id, Strings.Read(raw.message), raw.lock_after_ms);
}

public sealed partial class Core
{
    /// <summary>Queues a secret fetch for the request id in <paramref name="arg"/> and returns its run id.</summary>
    public unsafe ulong FetchSecret(string arg)
    {
        ArgumentNullException.ThrowIfNull(arg);
        var utf8 = Encoding.UTF8.GetBytes(arg);
        ulong runId = 0;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            fixed (byte* ptr = utf8)
            {
                var raw = new FlashStr { ptr = utf8.Length == 0 ? null : ptr, len = (nuint)utf8.Length };
                status = NativeMethods.flash_secret_fetch(lease.Raw, raw, &runId, &error);
            }
        }
        FlashException.Check(status, error);
        return runId;
    }

    /// <summary>Starts unlocking Bitwarden with <paramref name="masterPassword"/> and returns its run id.</summary>
    public unsafe ulong UnlockPasswords(ReadOnlySpan<byte> masterPassword)
    {
        ulong runId = 0;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            fixed (byte* ptr = masterPassword)
            {
                var raw = new FlashStr
                {
                    ptr = masterPassword.IsEmpty ? null : ptr,
                    len = (nuint)masterPassword.Length,
                };
                status = NativeMethods.flash_passwords_unlock(lease.Raw, raw, &runId, &error);
            }
        }
        FlashException.Check(status, error);
        return runId;
    }

    /// <summary>Locks Bitwarden immediately in memory and queues <c>bw lock</c>.</summary>
    public unsafe void LockPasswords()
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_passwords_lock(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Checks Bitwarden's idle lock deadline and locks if expired or reposts remaining time.</summary>
    public unsafe void ExpirePasswords()
    {
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_passwords_expire(lease.Raw, &error);
        }
        FlashException.Check(status, error);
    }
}

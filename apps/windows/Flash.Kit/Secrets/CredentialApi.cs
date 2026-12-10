using System.Runtime.InteropServices;
using System.Security.Cryptography;
using Flash.Core;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Security.Credentials;

namespace Flash.Kit.Secrets;

/// <summary>One generic credential as read back: its blob and the Flash attribute, when it has one.</summary>
/// <param name="Blob">A copy of the credential blob; the reader wipes it after use.</param>
/// <param name="Tag">A copy of the Flash attribute's value, or null when the credential has none.</param>
internal sealed record StoredCredential(byte[] Blob, byte[]? Tag);

/// <summary>The generic-credential calls the secret store needs; production uses Credential Manager, the
/// tests and memory-store runs a map.</summary>
internal interface ICredentialApi
{
    /// <summary>The credential at <paramref name="target"/>, or null when there is none.</summary>
    StoredCredential? Read(string target);

    /// <summary>Creates or replaces the credential at <paramref name="target"/>; an empty
    /// <paramref name="tag"/> writes no attribute.</summary>
    void Write(string target, ReadOnlySpan<byte> blob, ReadOnlySpan<byte> tag);

    /// <summary>Deletes the credential at <paramref name="target"/>; a missing one is no error.</summary>
    void Delete(string target);

    /// <summary>The targets that start with <paramref name="prefix"/>.</summary>
    IReadOnlyList<string> Enumerate(string prefix);
}

/// <summary>How a Credential Manager error reaches the core and the settings page.</summary>
internal static class CredentialErrors
{
    /// <summary>The store's data is not what it wrote (a chunk is missing or the header is broken).</summary>
    internal const int InvalidData = (int)WIN32_ERROR.ERROR_INVALID_DATA;

    /// <summary>The host status for a Win32 error of a credential call.</summary>
    internal static HostServicesException From(int error) => new(
        error is (int)WIN32_ERROR.ERROR_ACCESS_DENIED or (int)WIN32_ERROR.ERROR_NO_SUCH_LOGON_SESSION
            ? HostStatus.Denied
            : HostStatus.Failed,
        error);
}

/// <summary>Windows Credential Manager: generic credentials kept on this machine for this user.</summary>
internal sealed unsafe class WindowsCredentialApi : ICredentialApi
{
    /// <summary>The attribute that marks a value split into chunks; the vendor_name form the docs ask for.</summary>
    internal const string TagKeyword = "FlashLauncher_FlashChunks";

    /// <inheritdoc />
    public StoredCredential? Read(string target)
    {
        CREDENTIALW* credential;
        fixed (char* name = target)
        {
            if (!PInvoke.CredRead(name, CRED_TYPE.CRED_TYPE_GENERIC, 0, &credential))
            {
                var error = Marshal.GetLastPInvokeError();
                return error == (int)WIN32_ERROR.ERROR_NOT_FOUND ? null : throw CredentialErrors.From(error);
            }
        }
        try
        {
            var blob = new Span<byte>(credential->CredentialBlob, (int)credential->CredentialBlobSize);
            var copy = blob.ToArray();
            // The buffer is ours until CredFree; wiping it leaves no copy of the secret on the heap.
            CryptographicOperations.ZeroMemory(blob);
            byte[]? tag = null;
            for (var i = 0; i < credential->AttributeCount; i++)
            {
                var attribute = credential->Attributes[i];
                if (attribute.Keyword.AsSpan().SequenceEqual(TagKeyword))
                {
                    tag = new ReadOnlySpan<byte>(attribute.Value, (int)attribute.ValueSize).ToArray();
                }
            }
            return new StoredCredential(copy, tag);
        }
        finally
        {
            PInvoke.CredFree(credential);
        }
    }

    /// <inheritdoc />
    public void Write(string target, ReadOnlySpan<byte> blob, ReadOnlySpan<byte> tag)
    {
        fixed (char* name = target)
        fixed (char* keyword = TagKeyword)
        fixed (byte* data = blob)
        fixed (byte* value = tag)
        {
            var attribute = new CREDENTIAL_ATTRIBUTEW
            {
                Keyword = keyword,
                ValueSize = (uint)tag.Length,
                Value = value,
            };
            var credential = new CREDENTIALW
            {
                Type = CRED_TYPE.CRED_TYPE_GENERIC,
                TargetName = name,
                CredentialBlobSize = (uint)blob.Length,
                CredentialBlob = data,
                // Kept across sign-ins on this machine only: a roaming copy would carry the secret to
                // machines that never asked for it.
                Persist = CRED_PERSIST.CRED_PERSIST_LOCAL_MACHINE,
                AttributeCount = tag.IsEmpty ? 0u : 1u,
                Attributes = tag.IsEmpty ? null : &attribute,
            };
            if (!PInvoke.CredWrite(&credential, 0))
            {
                throw CredentialErrors.From(Marshal.GetLastPInvokeError());
            }
        }
    }

    /// <inheritdoc />
    public void Delete(string target)
    {
        fixed (char* name = target)
        {
            if (!PInvoke.CredDelete(name, CRED_TYPE.CRED_TYPE_GENERIC, 0))
            {
                var error = Marshal.GetLastPInvokeError();
                if (error != (int)WIN32_ERROR.ERROR_NOT_FOUND)
                {
                    throw CredentialErrors.From(error);
                }
            }
        }
    }

    /// <inheritdoc />
    public IReadOnlyList<string> Enumerate(string prefix)
    {
        uint count;
        CREDENTIALW** credentials;
        fixed (char* filter = prefix + "*")
        {
            if (!PInvoke.CredEnumerate(filter, 0, &count, &credentials))
            {
                var error = Marshal.GetLastPInvokeError();
                return error == (int)WIN32_ERROR.ERROR_NOT_FOUND ? [] : throw CredentialErrors.From(error);
            }
        }
        try
        {
            var targets = new List<string>((int)count);
            for (var i = 0; i < count; i++)
            {
                if (credentials[i]->Type == CRED_TYPE.CRED_TYPE_GENERIC)
                {
                    targets.Add(credentials[i]->TargetName.ToString());
                }
            }
            return targets;
        }
        finally
        {
            PInvoke.CredFree(credentials);
        }
    }
}

/// <summary>Credentials in a map: the tests and the memory-store runs, which must never touch the user's vault.</summary>
internal sealed class MemoryCredentialApi : ICredentialApi
{
    private readonly Lock _gate = new();

    // Case-insensitive like a generic credential's target name.
    private readonly Dictionary<string, StoredCredential> _credentials = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>Every target held now.</summary>
    internal IReadOnlyList<string> Targets
    {
        get
        {
            lock (_gate)
            {
                return [.. _credentials.Keys];
            }
        }
    }

    /// <inheritdoc />
    public StoredCredential? Read(string target)
    {
        lock (_gate)
        {
            return _credentials.TryGetValue(target, out var held)
                ? new StoredCredential([.. held.Blob], held.Tag is null ? null : [.. held.Tag])
                : null;
        }
    }

    /// <inheritdoc />
    public void Write(string target, ReadOnlySpan<byte> blob, ReadOnlySpan<byte> tag)
    {
        var credential = new StoredCredential(blob.ToArray(), tag.IsEmpty ? null : tag.ToArray());
        lock (_gate)
        {
            if (_credentials.Remove(target, out var old))
            {
                CryptographicOperations.ZeroMemory(old.Blob);
            }
            _credentials[target] = credential;
        }
    }

    /// <inheritdoc />
    public void Delete(string target)
    {
        lock (_gate)
        {
            if (_credentials.Remove(target, out var old))
            {
                CryptographicOperations.ZeroMemory(old.Blob);
            }
        }
    }

    /// <inheritdoc />
    public IReadOnlyList<string> Enumerate(string prefix)
    {
        lock (_gate)
        {
            return [.. _credentials.Keys.Where(t => t.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))];
        }
    }
}

using System.Buffers.Binary;
using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Secrets;

/// <summary>
/// Secrets in generic credentials under one target root. A value that fits one credential is stored as
/// is; a larger one keeps its first part in the key's own credential, marked with a header attribute
/// (generation, chunk count, length), and the rest in chunk credentials below it.
/// </summary>
internal sealed class CredentialSecretStore(ICredentialApi api, string root)
{
    /// <summary>The most a credential blob holds (CRED_MAX_CREDENTIAL_BLOB_SIZE).</summary>
    internal const int BlobLimit = 2560;

    // One lock for read, write and delete: a reader between a chunked write's header and its cleanup
    // would otherwise see a chunk vanish under it.
    private readonly Lock _gate = new();

    /// <summary>The value under <paramref name="key"/>, or null when there is none; the caller wipes it.</summary>
    public byte[]? Read(string key)
    {
        var target = Target(key);
        lock (_gate)
        {
            var head = api.Read(target);
            if (head is null)
            {
                return null;
            }
            if (head.Tag is null)
            {
                return head.Blob;
            }
            try
            {
                return Assemble(target, head);
            }
            finally
            {
                CryptographicOperations.ZeroMemory(head.Blob);
            }
        }
    }

    /// <summary>Replaces the value under <paramref name="key"/>; no chunk of an earlier value outlives it.</summary>
    public void Write(string key, ReadOnlySpan<byte> value)
    {
        var target = Target(key);
        lock (_gate)
        {
            if (value.Length <= BlobLimit)
            {
                api.Write(target, value, []);
                DropChunksAfterWrite(target, ChunkHeader.None);
                return;
            }
            var header = new ChunkHeader(NextGeneration(target), (value.Length - 1) / BlobLimit, value.Length);
            var written = new List<string>(header.Count);
            try
            {
                for (var index = 1; index <= header.Count; index++)
                {
                    var name = ChunkTarget(target, header.Generation, index);
                    var start = index * BlobLimit;
                    api.Write(name, value.Slice(start, Math.Min(BlobLimit, value.Length - start)), []);
                    written.Add(name);
                }
                // The header goes last: until it lands, readers still find the old value whole.
                Span<byte> tag = stackalloc byte[ChunkHeader.Size];
                header.WriteTo(tag);
                api.Write(target, value[..BlobLimit], tag);
            }
            catch (HostServicesException)
            {
                foreach (var name in written)
                {
                    TryDelete(name);
                }
                throw;
            }
            DropChunksAfterWrite(target, header);
        }
    }

    /// <summary>Deletes the value under <paramref name="key"/> and all its chunks; a missing key is no error.</summary>
    public void Delete(string key)
    {
        var target = Target(key);
        lock (_gate)
        {
            // The header first: a delete cut short leaves only chunks no header points to, which the next
            // write or delete of the key removes.
            api.Delete(target);
            foreach (var name in api.Enumerate(target + ChunkSeparator))
            {
                api.Delete(name);
            }
        }
    }

    /// <summary>Deletes every value whose key starts with <paramref name="keyPrefix"/>, chunks included.</summary>
    public void DeleteAll(string keyPrefix)
    {
        lock (_gate)
        {
            foreach (var name in api.Enumerate(root + Encode(keyPrefix)))
            {
                api.Delete(name);
            }
        }
    }

    /// <summary>
    /// The key as a target name. Generic targets compare case-insensitively, so only lower-case letters,
    /// digits and <c>._-</c> stay as they are and every other UTF-8 byte becomes <c>%xx</c>: two keys never
    /// meet, and no key reaches into the chunk names below another key.
    /// </summary>
    internal static string Encode(string key)
    {
        var text = new StringBuilder(key.Length);
        foreach (var b in Encoding.UTF8.GetBytes(key))
        {
            if (b is >= (byte)'a' and <= (byte)'z' or >= (byte)'0' and <= (byte)'9' or (byte)'.' or (byte)'_' or (byte)'-')
            {
                text.Append((char)b);
            }
            else
            {
                text.Append('%').Append(b.ToString("x2", CultureInfo.InvariantCulture));
            }
        }
        return text.ToString();
    }

    private const string ChunkSeparator = "/";

    private string Target(string key) => root + Encode(key);

    private static string ChunkTarget(string target, uint generation, int index) =>
        string.Create(CultureInfo.InvariantCulture, $"{target}{ChunkSeparator}{generation}.{index}");

    private byte[] Assemble(string target, StoredCredential head)
    {
        if (!ChunkHeader.TryRead(head.Tag, out var header) || head.Blob.Length != BlobLimit)
        {
            throw new HostServicesException(HostStatus.Failed, CredentialErrors.InvalidData);
        }
        var value = new byte[header.Length];
        try
        {
            head.Blob.CopyTo(value, 0);
            var offset = head.Blob.Length;
            for (var index = 1; index <= header.Count; index++)
            {
                var chunk = api.Read(ChunkTarget(target, header.Generation, index))
                    ?? throw new HostServicesException(HostStatus.Failed, CredentialErrors.InvalidData);
                try
                {
                    if (chunk.Blob.Length > value.Length - offset)
                    {
                        throw new HostServicesException(HostStatus.Failed, CredentialErrors.InvalidData);
                    }
                    chunk.Blob.CopyTo(value, offset);
                    offset += chunk.Blob.Length;
                }
                finally
                {
                    CryptographicOperations.ZeroMemory(chunk.Blob);
                }
            }
            return offset == value.Length
                ? value
                : throw new HostServicesException(HostStatus.Failed, CredentialErrors.InvalidData);
        }
        catch
        {
            CryptographicOperations.ZeroMemory(value);
            throw;
        }
    }

    // A new generation never shares a chunk name with the value it replaces, so the old value stays whole
    // until the new header lands.
    private uint NextGeneration(string target)
    {
        var head = api.Read(target);
        if (head is null)
        {
            return 1;
        }
        CryptographicOperations.ZeroMemory(head.Blob);
        return ChunkHeader.TryRead(head.Tag, out var header) ? unchecked(header.Generation + 1) : 1;
    }

    // The value is stored once its header lands, so a failed cleanup is not a failed write: the next
    // write or delete of the key enumerates the leftovers again.
    private void DropChunksAfterWrite(string target, ChunkHeader kept)
    {
        try
        {
            foreach (var name in api.Enumerate(target + ChunkSeparator))
            {
                if (!kept.Owns(name.AsSpan(target.Length + ChunkSeparator.Length)))
                {
                    api.Delete(name);
                }
            }
        }
        catch (HostServicesException e)
        {
            AppLog.Warn($"secret chunks not cleaned status={e.Status} os={e.OsStatus}");
        }
    }

    private void TryDelete(string target)
    {
        try
        {
            api.Delete(target);
        }
        catch (HostServicesException e)
        {
            AppLog.Warn($"secret chunk not deleted status={e.Status} os={e.OsStatus}");
        }
    }

    /// <summary>The attribute of a chunked value: format, generation, chunks past the first part, total length.</summary>
    private readonly record struct ChunkHeader(uint Generation, int Count, int Length)
    {
        public const int Size = 13;
        private const byte Format = 1;

        public static ChunkHeader None => new(0, 0, 0);

        public void WriteTo(Span<byte> tag)
        {
            tag[0] = Format;
            BinaryPrimitives.WriteUInt32LittleEndian(tag[1..], Generation);
            BinaryPrimitives.WriteInt32LittleEndian(tag[5..], Count);
            BinaryPrimitives.WriteInt32LittleEndian(tag[9..], Length);
        }

        public static bool TryRead(byte[]? tag, out ChunkHeader header)
        {
            header = None;
            if (tag is not { Length: Size } || tag[0] != Format)
            {
                return false;
            }
            var count = BinaryPrimitives.ReadInt32LittleEndian(tag.AsSpan(5));
            var length = BinaryPrimitives.ReadInt32LittleEndian(tag.AsSpan(9));
            // The first part fills its credential and every chunk but the last fills its own.
            if (count < 1 || length <= BlobLimit || (length - 1) / BlobLimit != count)
            {
                return false;
            }
            header = new(BinaryPrimitives.ReadUInt32LittleEndian(tag.AsSpan(1)), count, length);
            return true;
        }

        /// <summary>Whether a chunk name (<c>generation.index</c>) belongs to this value.</summary>
        public bool Owns(ReadOnlySpan<char> chunk)
        {
            var dot = chunk.IndexOf('.');
            return dot > 0
                && uint.TryParse(chunk[..dot], NumberStyles.None, CultureInfo.InvariantCulture, out var generation)
                && int.TryParse(chunk[(dot + 1)..], NumberStyles.None, CultureInfo.InvariantCulture, out var index)
                && generation == Generation
                && index >= 1
                && index <= Count;
        }
    }
}

using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>One result row read from a block.</summary>
public sealed record ResultRecord(
    uint Slot,
    ushort Plugin,
    ushort Kind,
    float Score,
    string Title,
    string Subtitle,
    string IconKey,
    string Accessory,
    IReadOnlyList<(ushort Start, ushort Length)> Matches);

/// <summary>A result block read in place; every read is bounds-checked against total_len.</summary>
/// <remarks>Dispose it as soon as it is read. A block nobody disposes is freed by its finalizer, so a
/// forgotten (for example stale) block costs memory until the next collection instead of leaking.</remarks>
public sealed unsafe class ResultBlock : IDisposable
{
    private const int HeaderLength = 32;
    private const int RecordLength = 52;

    // An address rather than a pointer so Dispose and the finalizer can claim it atomically.
    private nint _block;
    private readonly bool _owned;
    private readonly int _totalLength;
    private readonly int _textOffset;

    private ResultBlock(FlashResultHeader* block, in FlashResultHeader header, bool owned)
    {
        _block = (nint)block;
        _owned = owned;
        _totalLength = (int)header.total_len;
        _textOffset = (int)header.text_offset;
        LayoutVersion = header.layout_version;
        QueryNo = header.query_no;
        BlockNo = header.block_no;
        Count = (int)header.item_count;
        if (!owned)
        {
            GC.SuppressFinalize(this);
        }
    }

    /// <summary>Frees a block the app never disposed.</summary>
    ~ResultBlock() => Release();

    /// <summary>Layout version of the block; this reader understands 2.</summary>
    public uint LayoutVersion { get; }

    /// <summary>The query this block answers.</summary>
    public ulong QueryNo { get; }

    /// <summary>This block's number; <see cref="Core.Activate"/> takes it back so a row resolves against the
    /// block it was read from, the fast or the slow one.</summary>
    public ulong BlockNo { get; }

    /// <summary>Number of rows.</summary>
    public int Count { get; }

    /// <summary>Takes ownership of a native block; frees it at once if its header is invalid.</summary>
    internal static ResultBlock Take(FlashResultHeader* block)
    {
        var header = *block;
        if (Invalid(header, available: long.MaxValue) is { } problem)
        {
            NativeMethods.flash_results_free(block);
            throw problem;
        }
        return new ResultBlock(block, header, owned: true);
    }

    /// <summary>Reads <paramref name="length"/> borrowed bytes as a block without owning them (tests feed it broken blocks).</summary>
    internal static ResultBlock View(byte* bytes, int length)
    {
        if (length < HeaderLength)
        {
            throw new FlashException(FlashErrorKind.Internal, "result block header is invalid", $"only {length} bytes");
        }
        var header = Unsafe.ReadUnaligned<FlashResultHeader>(bytes);
        if (Invalid(header, available: length) is { } problem)
        {
            throw problem;
        }
        return new ResultBlock((FlashResultHeader*)bytes, header, owned: false);
    }

    private static FlashException? Invalid(in FlashResultHeader header, long available)
    {
        var total = (long)header.total_len;
        var valid = header.layout_version == 2
            && total >= HeaderLength
            && total <= available
            && header.text_offset == HeaderLength + (RecordLength * (long)header.item_count)
            && header.text_offset <= total;
        return valid
            ? null
            : new FlashException(FlashErrorKind.Internal, "result block header is invalid", $"version {header.layout_version}, total {total}, text offset {header.text_offset}");
    }

    /// <summary>True once the block is disposed (or freed by the core wrapper after a failed hand-over).</summary>
    internal bool IsDisposed => Volatile.Read(ref _block) == 0;

    private ReadOnlySpan<byte> Bytes
    {
        get
        {
            var block = Volatile.Read(ref _block);
            ObjectDisposedException.ThrowIf(block == 0, this);
            return new ReadOnlySpan<byte>((void*)block, _totalLength);
        }
    }

    /// <summary>A copy of the whole block, for tests that build broken blocks from a real one.</summary>
    internal byte[] BytesForTesting()
    {
        var copy = Bytes.ToArray();
        GC.KeepAlive(this);
        return copy;
    }

    /// <summary>The row at <paramref name="index"/>.</summary>
    public ResultRecord Record(int index)
    {
        if ((uint)index >= (uint)Count)
        {
            throw new FlashException(FlashErrorKind.Internal, $"result row {index} out of range (count {Count})", "");
        }
        var bytes = Bytes;
        var records = MemoryMarshal.Cast<byte, FlashResultRecord>(bytes[HeaderLength.._textOffset]);
        ref readonly var raw = ref records[index];
        var record = new ResultRecord(
            raw.slot,
            raw.plugin,
            raw.kind,
            raw.score,
            Text(bytes, raw.title),
            Text(bytes, raw.subtitle),
            Text(bytes, raw.icon_key),
            Text(bytes, raw.accessory),
            Matches(bytes, raw.matches));
        // The span points into native memory the finalizer frees: `this` must stay alive until the last read.
        GC.KeepAlive(this);
        return record;
    }

    private ReadOnlySpan<byte> Slice(ReadOnlySpan<byte> bytes, FlashTextRef text)
    {
        var start = (long)_textOffset + text.offset;
        var end = start + text.len;
        if (end > _totalLength)
        {
            throw new FlashException(FlashErrorKind.Internal, "result block text out of bounds", $"text {start}..{end}, block {_totalLength} bytes");
        }
        return bytes[(int)start..(int)end];
    }

    private string Text(ReadOnlySpan<byte> bytes, FlashTextRef text) => Encoding.UTF8.GetString(Slice(bytes, text));

    private (ushort, ushort)[] Matches(ReadOnlySpan<byte> bytes, FlashTextRef text)
    {
        var raw = MemoryMarshal.Cast<byte, ushort>(Slice(bytes, text));
        if (raw.Length % 2 != 0)
        {
            throw new FlashException(FlashErrorKind.Internal, "result block match ranges are not whole pairs", "");
        }
        var pairs = new (ushort, ushort)[raw.Length / 2];
        for (var i = 0; i < pairs.Length; i++)
        {
            pairs[i] = (raw[2 * i], raw[(2 * i) + 1]);
        }
        return pairs;
    }

    /// <summary>Frees the native block.</summary>
    public void Dispose()
    {
        Release();
        GC.SuppressFinalize(this);
    }

    private void Release()
    {
        var block = Interlocked.Exchange(ref _block, 0);
        if (block != 0 && _owned)
        {
            NativeMethods.flash_results_free((FlashResultHeader*)block);
        }
    }
}

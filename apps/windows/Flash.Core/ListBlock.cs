using System.Runtime.InteropServices;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Reads list blocks in place with every bound checked, copying the records out.</summary>
internal static class ListBlock
{
    private const int HeaderLength = 24;

    /// <summary>Validates the block, calls <paramref name="read"/> once per record with its bytes and the
    /// whole block, and frees the block in all cases.</summary>
    public static unsafe List<T> Read<T>(
        FlashListHeader* block,
        FlashListKind kind,
        int minimumRecordSize,
        Func<ReadOnlySpan<byte>, ReadOnlySpan<byte>, uint, T> read)
    {
        if (block == null)
        {
            throw new FlashException(FlashErrorKind.Internal, "list function returned no block", "");
        }
        try
        {
            var header = *block;
            var total = (int)header.total_len;
            var recordSize = (int)header.record_size;
            if (header.layout_version != 1
                || header.list_kind != (uint)kind
                || recordSize < minimumRecordSize
                || total < HeaderLength
                || header.text_offset != HeaderLength + (header.record_size * header.item_count)
                || header.text_offset > header.total_len)
            {
                throw new FlashException(
                    FlashErrorKind.Internal,
                    "list block header is invalid",
                    $"version {header.layout_version}, kind {header.list_kind}, total {total}");
            }
            var bytes = new ReadOnlySpan<byte>(block, total);
            var items = new List<T>((int)header.item_count);
            for (var i = 0; i < header.item_count; i++)
            {
                items.Add(read(bytes.Slice(HeaderLength + (i * recordSize), recordSize), bytes, header.text_offset));
            }
            return items;
        }
        finally
        {
            NativeMethods.flash_list_free(block);
        }
    }

    /// <summary>The text that the ref at <paramref name="at"/> of <paramref name="record"/> names.</summary>
    public static string Text(ReadOnlySpan<byte> record, int at, ReadOnlySpan<byte> block, uint textOffset)
    {
        var offset = MemoryMarshal.Read<uint>(record[at..]);
        var length = MemoryMarshal.Read<uint>(record[(at + 4)..]);
        var start = (long)textOffset + offset;
        var end = start + length;
        if (end > block.Length)
        {
            throw new FlashException(
                FlashErrorKind.Internal, "list block text out of bounds", $"text {start}..{end}, block {block.Length} bytes");
        }
        return System.Text.Encoding.UTF8.GetString(block.Slice((int)start, (int)length));
    }
}

using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>What kind of <c>flash://</c> link was parsed.</summary>
public enum FlashLinkKind : uint
{
    /// <summary>An item confirmation link (<c>flash://item/...</c>).</summary>
    Item = NativeMethods.FLASH_LINK_KIND_ITEM,
    /// <summary>A search link (<c>flash://search?...</c>).</summary>
    Search = NativeMethods.FLASH_LINK_KIND_SEARCH,
}

/// <summary>A validated <c>flash://</c> link returned by <see cref="Core.ParseLink"/>.</summary>
/// <param name="Kind">Item or search link.</param>
/// <param name="Scope">Target scope for a search link; Root for an item link.</param>
/// <param name="Text">Decoded <c>text</c> parameter; may be empty.</param>
/// <param name="ItemKey">Decoded item key for an item link; empty for a search link.</param>
public sealed record FlashLink(FlashLinkKind Kind, SearchScope Scope, string Text, string ItemKey);

public sealed partial class Core
{
    /// <summary>Parses and validates a <c>flash://</c> link without checking whether the target item exists now.</summary>
    public unsafe FlashLink ParseLink(string url)
    {
        ArgumentNullException.ThrowIfNull(url);
        var bytes = Encoding.UTF8.GetBytes(url);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.flash_link_parse(lease.Raw, ptr, (nuint)bytes.Length, &block, &error);
            }
        }
        FlashException.Check(status, error);
        var items = ListBlock.Read(block, FlashListKind.Link, sizeof(FlashLinkRecord), (rec, whole, textOffset) =>
        {
            var kind = (FlashLinkKind)MemoryMarshal.Read<uint>(rec);
            var scope = (SearchScope)MemoryMarshal.Read<uint>(rec[4..]);
            var text = ListBlock.Text(rec, 8, whole, textOffset);
            var itemKey = ListBlock.Text(rec, 16, whole, textOffset);
            return new FlashLink(kind, scope, text, itemKey);
        });
        if (items.Count != 1)
        {
            throw new FlashException(FlashErrorKind.Internal, $"flash_link_parse returned {items.Count} records", "");
        }
        return items[0];
    }

    /// <summary>Builds a single-row confirmation result block for <paramref name="itemKey"/> with optional
    /// <paramref name="text"/> argument. The caller disposes the block.</summary>
    public unsafe ResultBlock LinkItemBlock(string itemKey, string text = "")
    {
        ArgumentNullException.ThrowIfNull(itemKey);
        ArgumentNullException.ThrowIfNull(text);
        var keyBytes = Encoding.UTF8.GetBytes(itemKey);
        var textBytes = Encoding.UTF8.GetBytes(text);
        FlashResultHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            fixed (byte* keyPtr = keyBytes)
            fixed (byte* textPtr = textBytes)
            {
                status = NativeMethods.flash_link_item_block(
                    lease.Raw,
                    keyPtr,
                    (nuint)keyBytes.Length,
                    textPtr,
                    (nuint)textBytes.Length,
                    &block,
                    &error);
            }
        }
        FlashException.Check(status, error);
        if (block == null)
        {
            throw new FlashException(FlashErrorKind.Internal, "flash_link_item_block returned no block", "");
        }
        return ResultBlock.Take(block);
    }

    /// <summary>Formats an ASCII <c>flash://item/&lt;encoded key&gt;</c> link for a linkable item.</summary>
    public unsafe string LinkFor(string itemKey)
    {
        ArgumentNullException.ThrowIfNull(itemKey);
        var bytes = Encoding.UTF8.GetBytes(itemKey);
        FlashStr link;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.flash_link_for(lease.Raw, ptr, (nuint)bytes.Length, &link, &error);
            }
        }
        try
        {
            FlashException.Check(status, error);
            return Strings.Read(link);
        }
        finally
        {
            NativeMethods.flash_string_free(link);
        }
    }
}

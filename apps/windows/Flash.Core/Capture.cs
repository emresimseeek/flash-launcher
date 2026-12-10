using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

public sealed partial class Core
{
    /// <summary>Replaces the RAM-only screenshots feed searched by <see cref="SearchScope.Screenshots"/>.</summary>
    public unsafe void SetScreenshots(IReadOnlyList<ScreenshotRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        var (buffer, native) = PackScreenshots(records, out var offsets);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* bufPtr = buffer)
        fixed (FlashScreenshotRecord* recPtr = native)
        {
            FillScreenshotPaths(records, offsets, buffer, bufPtr, recPtr);
            using (var lease = Acquire())
            {
                status = NativeMethods.flash_screenshots_set(
                    lease.Raw,
                    records.Count == 0 ? null : recPtr,
                    (nuint)records.Count,
                    (nuint)sizeof(FlashScreenshotRecord),
                    &error);
            }
        }
        FlashException.Check(status, error);
    }

    /// <summary>Picks the newest valid image in <paramref name="records"/> for <paramref name="arg"/>
    /// (<c>"paste"</c> or <c>"copy"</c>) without changing the screenshots scope feed.</summary>
    public unsafe FlashAction ScreenshotsLatest(IReadOnlyList<ScreenshotRecord> records, string arg)
    {
        ArgumentNullException.ThrowIfNull(records);
        ArgumentNullException.ThrowIfNull(arg);
        var (buffer, native) = PackScreenshots(records, out var offsets);
        var argBytes = Encoding.UTF8.GetBytes(arg);
        Native.FlashAction action;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* bufPtr = buffer)
        fixed (FlashScreenshotRecord* recPtr = native)
        fixed (byte* argPtr = argBytes)
        {
            FillScreenshotPaths(records, offsets, buffer, bufPtr, recPtr);
            using (var lease = Acquire())
            {
                status = NativeMethods.flash_screenshots_latest(
                    lease.Raw,
                    records.Count == 0 ? null : recPtr,
                    (nuint)records.Count,
                    (nuint)sizeof(FlashScreenshotRecord),
                    argBytes.Length == 0 ? null : argPtr,
                    (nuint)argBytes.Length,
                    &action,
                    &error);
            }
        }
        try
        {
            FlashException.Check(status, error);
            return FlashAction.FromNative(action.kind, Strings.Read(action.arg));
        }
        finally
        {
            NativeMethods.flash_string_free(action.arg);
        }
    }

    private static (byte[] Buffer, FlashScreenshotRecord[] Native) PackScreenshots(
        IReadOnlyList<ScreenshotRecord> records,
        out int[] byteCounts)
    {
        var count = records.Count;
        var totalBytes = 0;
        byteCounts = count == 0 ? Array.Empty<int>() : new int[count];
        for (var i = 0; i < count; i++)
        {
            var n = Encoding.UTF8.GetByteCount(records[i].Path);
            byteCounts[i] = n;
            totalBytes += n;
        }
        var buffer = totalBytes == 0 ? Array.Empty<byte>() : new byte[totalBytes];
        var native = count == 0 ? Array.Empty<FlashScreenshotRecord>() : new FlashScreenshotRecord[count];
        return (buffer, native);
    }

    private static unsafe void FillScreenshotPaths(
        IReadOnlyList<ScreenshotRecord> records,
        int[] byteCounts,
        byte[] buffer,
        byte* bufPtr,
        FlashScreenshotRecord* recPtr)
    {
        var offset = 0;
        for (var i = 0; i < records.Count; i++)
        {
            var r = records[i];
            recPtr[i] = new FlashScreenshotRecord
            {
                created_ms = r.CreatedMs,
                size_bytes = r.SizeBytes,
                path = byteCounts[i] == 0
                    ? new FlashStr { ptr = null, len = 0 }
                    : PackStr(r.Path, buffer, bufPtr, ref offset),
            };
        }
    }

    /// <summary>Answers a <see cref="ImageTextWantedEvent"/> request and returns the follow-up action.</summary>
    public unsafe FlashAction ImageTextRecognized(ulong requestId, ImageTextStatus status, string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        var textBytes = Encoding.UTF8.GetBytes(text);
        Native.FlashAction action;
        FlashError* error = null;
        FlashStatus callStatus;
        fixed (byte* textPtr = textBytes)
        {
            using var lease = Acquire();
            callStatus = NativeMethods.flash_image_text_recognized(
                lease.Raw,
                requestId,
                (uint)status,
                textBytes.Length == 0 ? null : textPtr,
                (nuint)textBytes.Length,
                &action,
                &error);
        }
        try
        {
            FlashException.Check(callStatus, error);
            return FlashAction.FromNative(action.kind, Strings.Read(action.arg));
        }
        finally
        {
            NativeMethods.flash_string_free(action.arg);
        }
    }
}

/// <summary>Purpose of an <see cref="ImageTextWantedEvent"/> request; same numbers as <c>FlashImageTextPurpose</c>.</summary>
public enum ImageTextPurpose : uint
{
    /// <summary>Interactive screen-area OCR read at accurate level.</summary>
    ScreenArea = (uint)FlashImageTextPurpose.ScreenArea,
    /// <summary>Background OCR of a copied image clip.</summary>
    Clip = (uint)FlashImageTextPurpose.Clip,
    /// <summary>Background OCR of a screenshot file.</summary>
    Screenshot = (uint)FlashImageTextPurpose.Screenshot,
}

/// <summary>Recognition level requested by <see cref="ImageTextWantedEvent"/>; same numbers as <c>FlashImageTextLevel</c>.</summary>
public enum ImageTextLevel : uint
{
    /// <summary>Accurate recognition with language correction (default for 32-byte requests).</summary>
    Accurate = (uint)FlashImageTextLevel.Accurate,
    /// <summary>Fast low-priority recognition without language correction.</summary>
    Fast = (uint)FlashImageTextLevel.Fast,
}

/// <summary>Status reported by <see cref="Core.ImageTextRecognized"/>; same numbers as <c>FlashImageTextStatus</c>.</summary>
public enum ImageTextStatus : uint
{
    /// <summary>OCR succeeded and normalized lines follow in text.</summary>
    Read = (uint)FlashImageTextStatus.Read,
    /// <summary>The image could not be opened or OCR failed.</summary>
    NotRead = (uint)FlashImageTextStatus.NotRead,
}

/// <summary>Core wants text read from <paramref name="Path"/> and returned via <see cref="Core.ImageTextRecognized"/>.</summary>
public sealed record ImageTextWantedEvent(
    ImageTextPurpose Purpose,
    ulong RequestId,
    string Path,
    ImageTextLevel Level = ImageTextLevel.Accurate) : FlashEvent;

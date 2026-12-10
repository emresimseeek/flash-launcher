using System.Globalization;

namespace Flash.Kit.Display;

/// <summary>Raw BGRA32 pixel buffer for headless vertical overlap detection and stitching.</summary>
public sealed record ScrollFrameBuffer(int Width, int Height, byte[] Pixels)
{
    /// <summary>Row byte stride (<c>Width * 4</c>).</summary>
    public int Stride => Width * 4;

    /// <summary>True when dimensions are positive and <see cref="Pixels"/> holds at least <c>Width * Height * 4</c> bytes.</summary>
    public bool IsValid =>
        Width > 0
        && Height > 0
        && Pixels is not null
        && (long)Pixels.Length >= (long)Width * Height * 4L;
}

/// <summary>Detected vertical overlap between two adjacent scrolling capture frames.</summary>
public sealed record ScrollOverlapMatch(int OverlapPx, int ConfidencePercent);

/// <summary>Result produced by <see cref="ScrollStitcherEngine.StitchFrames"/>.</summary>
public sealed record ScrollStitchOutput(
    ScrollFrameBuffer Buffer,
    bool WasHeightCapped,
    int FrameCount);

/// <summary>
/// Pure headless pixel-level vertical overlap detector and OOM-safe vertical image stitcher.
/// Supports sticky header/footer exclusion bands and deterministic collision-free PNG naming.
/// </summary>
public static class ScrollStitcherEngine
{
    /// <summary>Minimum overlap band height in pixels considered for matching.</summary>
    public const int MinOverlapPx = 8;

    /// <summary>Minimum match confidence percentage required to accept a detected overlap.</summary>
    public const int MinConfidencePercent = 88;

    /// <summary>Minimum RGB channel spread required inside a candidate overlap band to reject flat-color ties.</summary>
    public const int MinBandContrastSpread = 8;

    /// <summary>Maximum sticky header or footer exclusion band in pixels.</summary>
    public const int MaxStickyMarginPx = 160;

    /// <summary>Maximum number of frames accepted in a single stitch session (OOM guard).</summary>
    public const int MaxFrames = 32;

    /// <summary>Maximum output image height in pixels (OOM guard).</summary>
    public const int MaxOutputHeight = 16_384;

    /// <summary>
    /// Detects the vertical overlap between the bottom band of <paramref name="upper"/> and the top band
    /// of <paramref name="lower"/> using subsampled L1 RGB row differences, skipping optional sticky headers/footers.
    /// </summary>
    public static ScrollOverlapMatch DetectVerticalOverlap(
        ScrollFrameBuffer upper,
        ScrollFrameBuffer lower,
        int stickyHeaderPx = 0,
        int stickyFooterPx = 0)
    {
        if (!upper.IsValid || !lower.IsValid)
        {
            return new ScrollOverlapMatch(0, 0);
        }

        var header = Math.Clamp(stickyHeaderPx, 0, MaxStickyMarginPx);
        var footer = Math.Clamp(stickyFooterPx, 0, MaxStickyMarginPx);

        var upperUsableEnd = upper.Height - footer;
        var lowerUsableStart = header;
        var lowerUsableHeight = lower.Height - lowerUsableStart;

        var maxOverlap = Math.Min(upperUsableEnd, lowerUsableHeight);
        if (maxOverlap < MinOverlapPx)
        {
            return new ScrollOverlapMatch(0, 0);
        }

        var commonWidth = Math.Min(upper.Width, lower.Width);
        var colStep = Math.Max(1, commonWidth / 64);

        var bestOverlap = 0;
        var bestMeanDiff = double.MaxValue;

        for (var k = MinOverlapPx; k <= maxOverlap; k++)
        {
            var rowStep = k > 64 ? Math.Max(1, k / 32) : 1;
            long totalDiff = 0;
            long sampleCount = 0;
            byte minB = 255, maxB = 0;
            byte minG = 255, maxG = 0;
            byte minR = 255, maxR = 0;

            var upperStartRow = upperUsableEnd - k;
            for (var r = 0; r < k; r += rowStep)
            {
                var uRowOffset = (upperStartRow + r) * upper.Stride;
                var lRowOffset = (lowerUsableStart + r) * lower.Stride;

                for (var x = 0; x < commonWidth; x += colStep)
                {
                    var uIdx = uRowOffset + (x * 4);
                    var lIdx = lRowOffset + (x * 4);

                    var ub = upper.Pixels[uIdx];
                    var ug = upper.Pixels[uIdx + 1];
                    var ur = upper.Pixels[uIdx + 2];

                    minB = Math.Min(minB, ub);
                    maxB = Math.Max(maxB, ub);
                    minG = Math.Min(minG, ug);
                    maxG = Math.Max(maxG, ug);
                    minR = Math.Min(minR, ur);
                    maxR = Math.Max(maxR, ur);

                    totalDiff += Math.Abs(ub - lower.Pixels[lIdx])
                        + Math.Abs(ug - lower.Pixels[lIdx + 1])
                        + Math.Abs(ur - lower.Pixels[lIdx + 2]);
                    sampleCount += 3;
                }
            }

            if (sampleCount == 0)
            {
                continue;
            }

            // Reject uniform/flat-color overlap bands so solid backgrounds never collapse a frame.
            var maxSpread = Math.Max(maxB - minB, Math.Max(maxG - minG, maxR - minR));
            if (maxSpread < MinBandContrastSpread)
            {
                continue;
            }

            var meanDiff = (double)totalDiff / sampleCount;
            // Prefer strictly lower diff; only prefer larger overlap on near-exact ties (< 0.25 L1)
            // when the band has genuine texture.
            if (meanDiff + 0.25 < bestMeanDiff || (Math.Abs(meanDiff - bestMeanDiff) <= 0.25 && k > bestOverlap))
            {
                bestMeanDiff = meanDiff;
                bestOverlap = k;
            }
        }

        if (bestOverlap < MinOverlapPx || bestMeanDiff >= 255.0)
        {
            return new ScrollOverlapMatch(0, 0);
        }

        var confidence = Math.Clamp((int)Math.Round((1.0 - (bestMeanDiff / 255.0)) * 100.0), 0, 100);
        return confidence >= MinConfidencePercent
            ? new ScrollOverlapMatch(bestOverlap, confidence)
            : new ScrollOverlapMatch(0, confidence);
    }

    /// <summary>
    /// Stitches up to <see cref="MaxFrames"/> vertically using per-seam overlaps and sticky margins,
    /// aligning to the smallest common width and capping total height at <see cref="MaxOutputHeight"/>.
    /// </summary>
    public static ScrollStitchOutput? StitchFrames(
        IReadOnlyList<ScrollFrameBuffer> frames,
        IReadOnlyList<int> seamOverlapsPx,
        int stickyHeaderPx = 0,
        int stickyFooterPx = 0)
    {
        if (frames.Count == 0)
        {
            return null;
        }

        var frameCount = Math.Min(frames.Count, MaxFrames);
        var commonWidth = int.MaxValue;
        for (var i = 0; i < frameCount; i++)
        {
            if (!frames[i].IsValid)
            {
                return null;
            }
            if (frames[i].Width < commonWidth)
            {
                commonWidth = frames[i].Width;
            }
        }

        var header = Math.Clamp(stickyHeaderPx, 0, MaxStickyMarginPx);
        var footer = Math.Clamp(stickyFooterPx, 0, MaxStickyMarginPx);

        var slices = new List<(ScrollFrameBuffer Frame, int StartRow, int RowCount)>(frameCount);
        var totalHeight = 0;
        var capped = false;

        for (var i = 0; i < frameCount; i++)
        {
            var frame = frames[i];
            var startRow = 0;
            if (i > 0)
            {
                var overlap = (i - 1) < seamOverlapsPx.Count ? Math.Max(0, seamOverlapsPx[i - 1]) : 0;
                startRow = Math.Clamp(header + overlap, 0, frame.Height);
            }

            var endRow = i < frameCount - 1
                ? Math.Max(startRow, frame.Height - footer)
                : frame.Height;

            var rows = Math.Max(0, endRow - startRow);
            if (rows == 0)
            {
                continue;
            }

            if (totalHeight + rows > MaxOutputHeight)
            {
                rows = MaxOutputHeight - totalHeight;
                capped = true;
            }

            if (rows > 0)
            {
                slices.Add((frame, startRow, rows));
                totalHeight += rows;
            }

            if (totalHeight >= MaxOutputHeight)
            {
                break;
            }
        }

        if (totalHeight <= 0)
        {
            return null;
        }

        var outStride = commonWidth * 4;
        var outPixels = new byte[outStride * totalHeight];
        var dstRow = 0;

        for (var s = 0; s < slices.Count; s++)
        {
            var (frame, startRow, rows) = slices[s];
            for (var r = 0; r < rows; r++)
            {
                var srcOffset = (startRow + r) * frame.Stride;
                var dstOffset = dstRow * outStride;
                Buffer.BlockCopy(frame.Pixels, srcOffset, outPixels, dstOffset, outStride);
                dstRow++;
            }
        }

        return new ScrollStitchOutput(
            Buffer: new ScrollFrameBuffer(commonWidth, totalHeight, outPixels),
            WasHeightCapped: capped,
            FrameCount: frameCount);
    }

    /// <summary>Builds a collision-free PNG output path (<c>flash-scroll-stitch-YYYYMMDD-HHMMSS.png</c>).</summary>
    public static string BuildNonOverwritingPngPath(
        string directory,
        DateTimeOffset now,
        Func<string, bool>? fileExists = null)
    {
        var exists = fileExists ?? File.Exists;
        var stem = string.Format(
            CultureInfo.InvariantCulture,
            "flash-scroll-stitch-{0:yyyyMMdd-HHmmss}",
            now);
        var candidate = Path.Combine(directory, stem + ".png");
        if (!exists(candidate))
        {
            return candidate;
        }

        for (var n = 2; n <= 10_000; n++)
        {
            candidate = Path.Combine(
                directory,
                string.Format(CultureInfo.InvariantCulture, "{0}-{1}.png", stem, n));
            if (!exists(candidate))
            {
                return candidate;
            }
        }

        return Path.Combine(directory, string.Concat(stem, "-", Guid.NewGuid().ToString("N")[..8], ".png"));
    }
}

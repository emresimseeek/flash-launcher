namespace Flash.Kit.Support;

/// <summary>
/// The one way a size reaches a log or timing line: a bucket, never the exact count, so a line can say
/// how big a copy was without saying what it was.
/// </summary>
public static class SizeBuckets
{
    private static readonly (long Below, string Name)[] _buckets =
    [
        (4L << 10, "<4K"),
        (16L << 10, "<16K"),
        (64L << 10, "<64K"),
        (256L << 10, "<256K"),
        (1L << 20, "<1M"),
        (4L << 20, "<4M"),
        (16L << 20, "<16M"),
        (64L << 20, "<64M"),
    ];

    /// <summary>The bucket name for <paramref name="bytes"/>.</summary>
    public static string Of(long bytes)
    {
        if (bytes <= 0)
        {
            return "0";
        }
        foreach (var (below, name) in _buckets)
        {
            if (bytes < below)
            {
                return name;
            }
        }
        return ">=64M";
    }
}

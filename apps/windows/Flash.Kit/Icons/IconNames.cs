using System.Security.Cryptography;
using System.Text;
using Flash.Design;

namespace Flash.Kit.Icons;

/// <summary>
/// Icon file names. An app id is outside input (it can hold "\", "!", "{" or start with "."), so it is
/// escaped to a name that cannot leave the cache folder or be empty, and hashed when long, since the
/// cache may sit under a deep folder.
/// </summary>
public static class IconNames
{
    /// <summary>Escaped names longer than this become a hash.</summary>
    public const int MaxEscapedLength = 150;

    /// <summary>The id as a file name part: lowercased (NTFS compares names without case), letters,
    /// digits and "-" kept, an inner "." kept, every other UTF-8 byte percent-encoded.</summary>
    public static string Escape(string id)
    {
        var lower = id.ToLowerInvariant();
        var builder = new StringBuilder();
        var bytes = Encoding.UTF8.GetBytes(lower);
        for (var i = 0; i < bytes.Length; i++)
        {
            var b = bytes[i];
            var keep = b is >= (byte)'a' and <= (byte)'z' or >= (byte)'0' and <= (byte)'9' or (byte)'-'
                || (b == (byte)'.' && i > 0 && i < bytes.Length - 1);
            if (keep)
            {
                builder.Append((char)b);
            }
            else
            {
                builder.Append('%').Append(b.ToString("X2", System.Globalization.CultureInfo.InvariantCulture));
            }
        }
        var escaped = builder.ToString();
        if (escaped.Length == 0)
        {
            return "%";
        }
        return escaped.Length > MaxEscapedLength ? "h-" + Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(lower))) : escaped;
    }

    /// <summary>The cache file for one icon: id, icon version, pixel size and theme.</summary>
    public static string File(string id, string iconVersion, int pixels, bool dark) =>
        $"{Escape(id)}@{Escape(iconVersion)}@{pixels}@{(dark ? "dark" : "light")}.png";

    /// <summary>The file-name prefix every version of one id shares; "@" never occurs inside an escaped part.</summary>
    public static string Prefix(string id) => Escape(id) + "@";

    /// <summary>
    /// The pixel size to ask the shell for: the raster token, raised to cover the row icon at the largest
    /// monitor scale so no row icon is ever upscaled.
    /// </summary>
    public static int RequestPixels(double largestScale) =>
        (int)Math.Max(FlashTokens.Icon.RasterSize, Math.Ceiling(FlashTokens.Launcher.RowIconSize * largestScale));
}

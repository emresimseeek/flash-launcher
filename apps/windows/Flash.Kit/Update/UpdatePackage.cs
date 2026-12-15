using System.IO.Compression;
using System.Security.Cryptography;
using System.Xml;

namespace Flash.Kit.Update;

/// <summary>An MSIX package identity: what Windows keys an in-place update on.</summary>
/// <param name="Name">The Identity Name (<c>FlashLauncher.Flash</c>).</param>
/// <param name="Publisher">The Identity Publisher, which Windows requires to equal the signing certificate's subject.</param>
/// <param name="Version">The four-part package version.</param>
/// <param name="Architecture">The processor architecture (<c>x64</c>).</param>
public readonly record struct PackageIdentity(string Name, string Publisher, Version Version, string Architecture);

/// <summary>
/// The checks on a downloaded package that need no Windows API: its SHA-256 against the release's
/// <c>SHA256SUMS.txt</c>, and the identity in its <c>AppxManifest.xml</c> against the running package. Windows
/// only updates a package in place within the same family (Identity Name and Publisher) and, by default, to a
/// higher version, and it refuses a package whose Publisher differs from its signer, so a package that passes
/// here and the signature check can only be Flash from the same publisher.
/// </summary>
public static class UpdatePackage
{
    private const string FoundationNamespace = "http://schemas.microsoft.com/appx/manifest/foundation/windows10";

    /// <summary>The lower-case hex SHA-256 of <paramref name="path"/>.</summary>
    public static string Sha256Hex(string path)
    {
        using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, 81920, FileOptions.SequentialScan);
        return Convert.ToHexStringLower(SHA256.HashData(stream));
    }

    /// <summary>Whether <paramref name="path"/> hashes to <paramref name="expected"/> (case-insensitive hex),
    /// compared in fixed time.</summary>
    public static bool MatchesSha256(string path, string expected)
    {
        ArgumentNullException.ThrowIfNull(expected);
        var actual = Sha256Hex(path);
        return expected.Length == actual.Length
            && CryptographicOperations.FixedTimeEquals(
                System.Text.Encoding.ASCII.GetBytes(actual), System.Text.Encoding.ASCII.GetBytes(expected.ToLowerInvariant()));
    }

    /// <summary>The identity in the package's manifest, or null when it is not a readable MSIX.</summary>
    public static PackageIdentity? ReadIdentity(string msixPath)
    {
        try
        {
            using var zip = ZipFile.OpenRead(msixPath);
            var entry = zip.GetEntry("AppxManifest.xml");
            if (entry is null)
            {
                return null;
            }
            using var stream = entry.Open();
            return ReadIdentity(stream);
        }
        catch (Exception e) when (e is InvalidDataException or IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    /// <summary>The Identity element of an <c>AppxManifest.xml</c> stream, or null.</summary>
    public static PackageIdentity? ReadIdentity(Stream manifest)
    {
        var settings = new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null, IgnoreComments = true };
        try
        {
            using var reader = XmlReader.Create(manifest, settings);
            while (reader.Read())
            {
                if (reader.NodeType != XmlNodeType.Element || reader.LocalName != "Identity" || reader.NamespaceURI != FoundationNamespace)
                {
                    continue;
                }
                var name = reader.GetAttribute("Name");
                var publisher = reader.GetAttribute("Publisher");
                var arch = reader.GetAttribute("ProcessorArchitecture") ?? "neutral";
                return name is { Length: > 0 } && publisher is { Length: > 0 } && Version.TryParse(reader.GetAttribute("Version"), out var version)
                    ? new PackageIdentity(name, publisher, version, arch)
                    : null;
            }
        }
        catch (XmlException)
        {
            return null;
        }
        return null;
    }

    /// <summary>Null when <paramref name="found"/> may replace <paramref name="running"/> on <paramref name="channel"/>,
    /// else the failure line. Stable needs a higher version; Nightly keeps its version between builds, so it
    /// needs one that is not lower. When <paramref name="allowChannelSwitch"/> is true, version downgrades
    /// (such as switching Nightly back to Stable) are allowed while family, publisher, and architecture remain enforced.</summary>
    public static string? CheckIdentity(PackageIdentity found, PackageIdentity running, ReleaseChannel channel, bool allowChannelSwitch = false)
    {
        if (!string.Equals(found.Name, running.Name, StringComparison.Ordinal)
            || !string.Equals(found.Publisher, running.Publisher, StringComparison.Ordinal)
            || !string.Equals(found.Architecture, running.Architecture, StringComparison.OrdinalIgnoreCase))
        {
            return UpdateText.IdentityMismatch;
        }
        if (allowChannelSwitch)
        {
            return null;
        }
        var newer = channel == ReleaseChannel.Nightly ? found.Version >= running.Version : found.Version > running.Version;
        return newer ? null : UpdateText.NotNewer;
    }
}

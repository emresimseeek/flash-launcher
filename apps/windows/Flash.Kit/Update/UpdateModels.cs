using System.Globalization;
using System.Text.Json.Serialization;
using Flash.Kit.Support;

namespace Flash.Kit.Update;

/// <summary>The release feed a build follows. Users can switch between Stable and Nightly in-place.</summary>
public enum ReleaseChannel
{
    /// <summary>Versioned releases (<c>vX.Y.Z</c>, not pre-release).</summary>
    Stable,
    /// <summary>Dated SemVer pre-releases (or legacy rolling <c>nightly</c>).</summary>
    Nightly,
}

/// <summary>Where each channel's release lives, as on the Mac (AppReleaseChannel.swift).</summary>
public static class ReleaseChannels
{
    /// <summary>The repository releases come from.</summary>
    public const string Repository = "emresimseeek/flash-launcher";

    /// <summary>The key storing the user-selected update track in <see cref="IKeyValueStore"/>.</summary>
    public const string TrackStoreKey = "flash.updateTrack";

    /// <summary>The channel a build was stamped with; anything but "nightly" is Stable.</summary>
    public static ReleaseChannel Parse(string? raw) =>
        string.Equals(raw?.Trim(), "nightly", StringComparison.OrdinalIgnoreCase) ? ReleaseChannel.Nightly : ReleaseChannel.Stable;

    /// <summary>Parses a stored track name, returning null when unset or invalid.</summary>
    public static ReleaseChannel? TryParse(string? raw)
    {
        var trimmed = raw?.Trim();
        if (string.Equals(trimmed, "nightly", StringComparison.OrdinalIgnoreCase))
        {
            return ReleaseChannel.Nightly;
        }
        if (string.Equals(trimmed, "stable", StringComparison.OrdinalIgnoreCase))
        {
            return ReleaseChannel.Stable;
        }
        return null;
    }

    /// <summary>Resolves the persisted user-selected track, defaulting to the installed build's channel when unset.</summary>
    public static ReleaseChannel SelectedTrack(IKeyValueStore store, ReleaseChannel installed)
    {
        ArgumentNullException.ThrowIfNull(store);
        return TryParse(store.Get(TrackStoreKey)) ?? installed;
    }

    /// <summary>Persists the user's chosen update track.</summary>
    public static void SetSelectedTrack(IKeyValueStore store, ReleaseChannel track)
    {
        ArgumentNullException.ThrowIfNull(store);
        store.Set(TrackStoreKey, Name(track));
    }

    /// <summary>The channel's name as the User-Agent and the stored keys spell it.</summary>
    public static string Name(ReleaseChannel channel) => channel == ReleaseChannel.Nightly ? "nightly" : "stable";

    /// <summary>The display label for the track picker ("Stable" or "Nightly").</summary>
    public static string TrackTitle(ReleaseChannel channel) => channel == ReleaseChannel.Nightly ? "Nightly" : "Stable";

    /// <summary>The segmented-control options for the Settings update track picker.</summary>
    public static IReadOnlyList<(string Value, string Label)> TrackOptions { get; } =
        new (string, string)[] { ("stable", "Stable"), ("nightly", "Nightly") };

    /// <summary>The GitHub API address of the channel's release feed.</summary>
    public static Uri Endpoint(ReleaseChannel channel) => new(channel == ReleaseChannel.Nightly
        ? $"https://api.github.com/repos/{Repository}/releases?per_page=20"
        : $"https://api.github.com/repos/{Repository}/releases/latest");

    /// <summary>The release page the settings link opens.</summary>
    public static Uri ReleasesPage(ReleaseChannel channel) => new(channel == ReleaseChannel.Nightly
        ? $"https://github.com/{Repository}/releases"
        : $"https://github.com/{Repository}/releases/latest");
}

/// <summary>A plain <c>major.minor.patch</c> version, with or without a leading "v"; pre-release and build
/// suffixes are refused, so Stable never takes a pre-release.</summary>
public readonly record struct SemVer(int Major, int Minor, int Patch) : IComparable<SemVer>
{
    /// <summary>Parses <paramref name="raw"/>, or returns null.</summary>
    public static SemVer? Parse(string? raw)
    {
        var text = raw?.Trim() ?? "";
        if (text.StartsWith('v') || text.StartsWith('V'))
        {
            text = text[1..];
        }
        if (text.Contains('-', StringComparison.Ordinal) || text.Contains('+', StringComparison.Ordinal))
        {
            return null;
        }
        var parts = text.Split('.');
        return parts.Length == 3
            && int.TryParse(parts[0], NumberStyles.None, CultureInfo.InvariantCulture, out var major)
            && int.TryParse(parts[1], NumberStyles.None, CultureInfo.InvariantCulture, out var minor)
            && int.TryParse(parts[2], NumberStyles.None, CultureInfo.InvariantCulture, out var patch)
            ? new SemVer(major, minor, patch)
            : null;
    }

    /// <inheritdoc />
    public int CompareTo(SemVer other) =>
        Major != other.Major ? Major.CompareTo(other.Major)
        : Minor != other.Minor ? Minor.CompareTo(other.Minor)
        : Patch.CompareTo(other.Patch);

    /// <summary>Whether <paramref name="a"/> is newer than <paramref name="b"/>.</summary>
    public static bool operator >(SemVer a, SemVer b) => a.CompareTo(b) > 0;

    /// <summary>Whether <paramref name="a"/> is older than <paramref name="b"/>.</summary>
    public static bool operator <(SemVer a, SemVer b) => a.CompareTo(b) < 0;

    /// <summary>Whether <paramref name="a"/> is the same as or newer than <paramref name="b"/>.</summary>
    public static bool operator >=(SemVer a, SemVer b) => a.CompareTo(b) >= 0;

    /// <summary>Whether <paramref name="a"/> is the same as or older than <paramref name="b"/>.</summary>
    public static bool operator <=(SemVer a, SemVer b) => a.CompareTo(b) <= 0;

    /// <inheritdoc />
    public override string ToString() => string.Create(CultureInfo.InvariantCulture, $"{Major}.{Minor}.{Patch}");
}

/// <summary>A SemVer 2.0.0 version supporting optional dot-separated pre-release identifiers
/// (e.g. <c>v0.3.3-nightly.20261215.42</c>, <c>v0.3.3</c>), used to order nightly pre-releases.</summary>
public sealed class ReleaseVersion : IComparable<ReleaseVersion>, IEquatable<ReleaseVersion>
{
    private readonly string[] _prerelease;

    /// <summary>Major version number.</summary>
    public int Major { get; }

    /// <summary>Minor version number.</summary>
    public int Minor { get; }

    /// <summary>Patch version number.</summary>
    public int Patch { get; }

    /// <summary>Whether the version carries a pre-release suffix.</summary>
    public bool IsPrerelease => _prerelease.Length > 0;

    /// <summary>Creates a release version from its core components and optional pre-release identifiers.</summary>
    public ReleaseVersion(int major, int minor, int patch, IReadOnlyList<string>? prerelease = null)
    {
        Major = major;
        Minor = minor;
        Patch = patch;
        _prerelease = prerelease is { Count: > 0 } ? [.. prerelease] : [];
    }

    /// <summary>Parses <paramref name="raw"/> (with optional leading <c>v</c> and pre-release suffix), or returns null.</summary>
    public static ReleaseVersion? Parse(string? raw)
    {
        var text = raw?.Trim() ?? "";
        if (text.StartsWith('v') || text.StartsWith('V'))
        {
            text = text[1..];
        }
        if (text.Length == 0 || text.Contains('+', StringComparison.Ordinal))
        {
            return null;
        }
        var dash = text.IndexOf('-', StringComparison.Ordinal);
        var coreText = dash >= 0 ? text[..dash] : text;
        var coreParts = coreText.Split('.');
        if (coreParts.Length != 3
            || !int.TryParse(coreParts[0], NumberStyles.None, CultureInfo.InvariantCulture, out var major)
            || !int.TryParse(coreParts[1], NumberStyles.None, CultureInfo.InvariantCulture, out var minor)
            || !int.TryParse(coreParts[2], NumberStyles.None, CultureInfo.InvariantCulture, out var patch))
        {
            return null;
        }
        if (dash < 0)
        {
            return new ReleaseVersion(major, minor, patch);
        }
        var preText = text[(dash + 1)..];
        if (preText.Length == 0)
        {
            return null;
        }
        var preParts = preText.Split('.');
        foreach (var part in preParts)
        {
            if (part.Length == 0 || !part.All(c => char.IsAsciiLetterOrDigit(c) || c == '-'))
            {
                return null;
            }
        }
        return new ReleaseVersion(major, minor, patch, preParts);
    }

    /// <inheritdoc />
    public int CompareTo(ReleaseVersion? other)
    {
        if (other is null)
        {
            return 1;
        }
        if (Major != other.Major)
        {
            return Major.CompareTo(other.Major);
        }
        if (Minor != other.Minor)
        {
            return Minor.CompareTo(other.Minor);
        }
        if (Patch != other.Patch)
        {
            return Patch.CompareTo(other.Patch);
        }
        // SemVer 2.0.0 rule 11.3: a pre-release version has lower precedence than a normal version.
        if (_prerelease.Length == 0 && other._prerelease.Length == 0)
        {
            return 0;
        }
        if (_prerelease.Length == 0)
        {
            return 1;
        }
        if (other._prerelease.Length == 0)
        {
            return -1;
        }
        var shared = Math.Min(_prerelease.Length, other._prerelease.Length);
        for (var i = 0; i < shared; i++)
        {
            var cmp = CompareIdentifier(_prerelease[i], other._prerelease[i]);
            if (cmp != 0)
            {
                return cmp;
            }
        }
        return _prerelease.Length.CompareTo(other._prerelease.Length);
    }

    /// <inheritdoc />
    public bool Equals(ReleaseVersion? other) => other is not null && CompareTo(other) == 0 && string.Equals(ToString(), other.ToString(), StringComparison.Ordinal);

    /// <inheritdoc />
    public override bool Equals(object? obj) => obj is ReleaseVersion other && Equals(other);

    /// <inheritdoc />
    public override int GetHashCode() => StringComparer.Ordinal.GetHashCode(ToString());

    /// <summary>Whether <paramref name="a"/> is newer than <paramref name="b"/>.</summary>
    public static bool operator >(ReleaseVersion a, ReleaseVersion b) => a.CompareTo(b) > 0;

    /// <summary>Whether <paramref name="a"/> is older than <paramref name="b"/>.</summary>
    public static bool operator <(ReleaseVersion a, ReleaseVersion b) => a.CompareTo(b) < 0;

    /// <summary>Whether <paramref name="a"/> is the same as or newer than <paramref name="b"/>.</summary>
    public static bool operator >=(ReleaseVersion a, ReleaseVersion b) => a.CompareTo(b) >= 0;

    /// <summary>Whether <paramref name="a"/> is the same as or older than <paramref name="b"/>.</summary>
    public static bool operator <=(ReleaseVersion a, ReleaseVersion b) => a.CompareTo(b) <= 0;

    /// <inheritdoc />
    public override string ToString()
    {
        var core = string.Create(CultureInfo.InvariantCulture, $"{Major}.{Minor}.{Patch}");
        return _prerelease.Length == 0 ? core : $"{core}-{string.Join('.', _prerelease)}";
    }

    private static int CompareIdentifier(string a, string b)
    {
        var aNum = int.TryParse(a, NumberStyles.None, CultureInfo.InvariantCulture, out var aVal);
        var bNum = int.TryParse(b, NumberStyles.None, CultureInfo.InvariantCulture, out var bVal);
        if (aNum && bNum)
        {
            return aVal.CompareTo(bVal);
        }
        if (aNum != bNum)
        {
            return aNum ? -1 : 1;
        }
        return string.CompareOrdinal(a, b);
    }
}

/// <summary>Reads <c>SHA256SUMS.txt</c> (<c>&lt;64 hex&gt;  [*]&lt;file name&gt;</c> per line) into file name to lower-case digest.</summary>
public static class ChecksumsParser
{
    /// <summary>The digests by file name; malformed lines are skipped.</summary>
    public static IReadOnlyDictionary<string, string> Parse(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        var result = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var raw in text.Split('\n'))
        {
            var line = raw.Trim();
            var space = line.IndexOfAny([' ', '\t']);
            if (space < 0)
            {
                continue;
            }
            var digest = line[..space].ToLowerInvariant();
            var name = line[(space + 1)..].Trim();
            if (name.StartsWith('*'))
            {
                name = name[1..];
            }
            if (digest.Length == 64 && digest.All(char.IsAsciiHexDigit) && name.Length > 0)
            {
                result[name] = digest;
            }
        }
        return result;
    }
}

/// <summary>
/// The only addresses the updater talks to: HTTPS on the default port, the API and release pages of
/// <see cref="ReleaseChannels.Repository"/>, and the two GitHub hosts release downloads redirect to
/// (<c>release-assets.githubusercontent.com</c> today, <c>objects.githubusercontent.com</c> before). Every
/// redirect hop is checked against the same list.
/// </summary>
public static class UpdateUrlGuard
{
    private static readonly string[] _cdnHosts = ["objects.githubusercontent.com", "release-assets.githubusercontent.com"];

    /// <summary>Whether the updater may fetch <paramref name="url"/>.</summary>
    public static bool IsAllowed(Uri? url)
    {
        if (url is null || !url.IsAbsoluteUri || url.Scheme != Uri.UriSchemeHttps || !url.IsDefaultPort
            || url.UserInfo.Length > 0)
        {
            return false;
        }
        var host = url.IdnHost.ToLowerInvariant();
        var path = url.AbsolutePath;
        return host switch
        {
            "api.github.com" => path.StartsWith($"/repos/{ReleaseChannels.Repository}/", StringComparison.OrdinalIgnoreCase),
            "github.com" => path.StartsWith($"/{ReleaseChannels.Repository}/", StringComparison.OrdinalIgnoreCase),
            _ => _cdnHosts.Contains(host, StringComparer.Ordinal),
        };
    }
}

/// <summary>The part of a GitHub release the updater reads.</summary>
public sealed class GitHubRelease
{
    /// <summary>The tag, e.g. <c>v0.3.2</c> or <c>nightly</c>.</summary>
    [JsonPropertyName("tag_name")]
    public string TagName { get; set; } = "";

    /// <summary>The release notes (Markdown).</summary>
    [JsonPropertyName("body")]
    public string? Body { get; set; }

    /// <summary>Whether GitHub marks it as a pre-release.</summary>
    [JsonPropertyName("prerelease")]
    public bool Prerelease { get; set; }

    /// <summary>Whether it is still a draft (never installed).</summary>
    [JsonPropertyName("draft")]
    public bool Draft { get; set; }

    /// <summary>The commit the tag points at (nightly).</summary>
    [JsonPropertyName("target_commitish")]
    public string? TargetCommitish { get; set; }

    /// <summary>The uploaded files.</summary>
    [JsonPropertyName("assets")]
    public List<GitHubAsset> Assets { get; set; } = [];
}

/// <summary>One uploaded file of a release.</summary>
public sealed class GitHubAsset
{
    /// <summary>The file name.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>Where it downloads from.</summary>
    [JsonPropertyName("browser_download_url")]
    public string BrowserDownloadUrl { get; set; } = "";

    /// <summary>Its size in bytes.</summary>
    [JsonPropertyName("size")]
    public long Size { get; set; }
}

/// <summary>The source-generated serializer for the release feed (no reflection under NativeAOT).</summary>
[JsonSerializable(typeof(GitHubRelease))]
[JsonSerializable(typeof(List<GitHubRelease>))]
internal sealed partial class UpdateJsonContext : JsonSerializerContext;

/// <summary>What kind of file a Windows release ships.</summary>
public enum UpdateAssetKind
{
    /// <summary>A signed MSIX package, installed in place over the running package.</summary>
    Msix,
    /// <summary>A zip archive; it has no install path for a packaged app, so it is only shown in File Explorer.</summary>
    Zip,
}

/// <summary>Outcome of an optional pre-install hook (such as database downgrade confirmation and backup).</summary>
/// <param name="Kind">Whether installation should proceed, cancel, or fail.</param>
/// <param name="Error">User-facing failure message when <paramref name="Kind"/> is <see cref="BeforeInstallKind.Failed"/>.</param>
public readonly record struct BeforeInstallOutcome(BeforeInstallKind Kind, string? Error = null)
{
    /// <summary>Continue installing the staged update.</summary>
    public static BeforeInstallOutcome Proceed { get; } = new(BeforeInstallKind.Proceed);

    /// <summary>Abort installation and keep the update ready.</summary>
    public static BeforeInstallOutcome Cancelled { get; } = new(BeforeInstallKind.Cancelled);

    /// <summary>Abort installation and show <paramref name="error"/>.</summary>
    public static BeforeInstallOutcome Failed(string error) => new(BeforeInstallKind.Failed, error);
}

/// <summary>Result kind of <see cref="BeforeInstallOutcome"/>.</summary>
public enum BeforeInstallKind
{
    /// <summary>Proceed with installation.</summary>
    Proceed,
    /// <summary>User cancelled installation.</summary>
    Cancelled,
    /// <summary>Pre-install preparation failed.</summary>
    Failed,
}

/// <summary>A downloaded, verified update waiting for the user.</summary>
/// <param name="Version">The version it brings (Stable) or the version/tag (Nightly).</param>
/// <param name="Tag">The release tag.</param>
/// <param name="Channel">The channel it came from.</param>
/// <param name="Sha256">Its verified SHA-256.</param>
/// <param name="Notes">The release notes.</param>
/// <param name="FilePath">The staged file.</param>
/// <param name="Kind">What the staged file is.</param>
/// <param name="IsChannelSwitch">Whether installing this update switches between Stable and Nightly tracks.</param>
/// <param name="TargetSchemaVersion">Expected <c>flash.db</c> schema version for the staged build, if known.</param>
public sealed record ReadyUpdate(string Version, string Tag, ReleaseChannel Channel, string Sha256, string Notes, string FilePath, UpdateAssetKind Kind, bool IsChannelSwitch = false, uint? TargetSchemaVersion = null)
{
    /// <summary>Display version string, falling back to the short digest for legacy unversioned nightly tags.</summary>
    public string VersionLabel => Channel == ReleaseChannel.Nightly && string.Equals(Version, "nightly", StringComparison.OrdinalIgnoreCase)
        ? Sha256[..Math.Min(7, Sha256.Length)]
        : Version;

    /// <summary>How the update is named in a line: "v0.3.2", "Nightly 0.3.3-nightly...", or "Nightly (abc1234)".</summary>
    public string Label => Channel == ReleaseChannel.Nightly
        ? (string.Equals(Version, "nightly", StringComparison.OrdinalIgnoreCase)
            ? $"Nightly ({Sha256[..Math.Min(7, Sha256.Length)]})"
            : $"Nightly {Version}")
        : $"v{Version}";

    /// <summary>The action label when switching tracks ("Switch to Nightly …" / "Switch to Stable …"), or null for same-track updates.</summary>
    public string? SwitchLabel => IsChannelSwitch
        ? (Channel == ReleaseChannel.Nightly ? $"Switch to Nightly {VersionLabel}" : $"Switch to Stable {Version}")
        : null;
}

/// <summary>The phases of the updater.</summary>
public enum UpdatePhase
{
    /// <summary>Nothing checked in this run, or a quiet check found nothing.</summary>
    Idle,
    /// <summary>Asking the release feed.</summary>
    Checking,
    /// <summary>Downloading and verifying an update.</summary>
    Downloading,
    /// <summary>An update is staged and verified.</summary>
    Ready,
    /// <summary>The update is being handed to Windows.</summary>
    Installing,
    /// <summary>A check the user asked for found nothing newer.</summary>
    UpToDate,
    /// <summary>A check or install the user asked for failed.</summary>
    Failed,
}

/// <summary>The updater's state: the phase, and what goes with it.</summary>
/// <param name="Phase">The phase.</param>
/// <param name="Version">The version being downloaded (Downloading).</param>
/// <param name="Progress">The fraction downloaded, when the size is known (Downloading).</param>
/// <param name="Ready">The staged update (Ready, Installing).</param>
/// <param name="Error">The failure line (Failed).</param>
public sealed record UpdateState(UpdatePhase Phase, string Version = "", double? Progress = null, ReadyUpdate? Ready = null, string? Error = null)
{
    /// <summary>The idle state.</summary>
    public static UpdateState Idle { get; } = new(UpdatePhase.Idle);

    /// <summary>The line the settings row shows under its title.</summary>
    public string Line => Phase switch
    {
        UpdatePhase.Checking => "Checking for updates…",
        UpdatePhase.Downloading when Progress is { } p => string.Create(CultureInfo.InvariantCulture, $"Downloading v{Version}… {Math.Round(p * 100):0}%"),
        UpdatePhase.Downloading => $"Downloading v{Version}…",
        UpdatePhase.Ready when Ready is { SwitchLabel: { } switchLabel } => Ready.Kind == UpdateAssetKind.Zip
            ? $"{switchLabel} is downloaded and verified"
            : $"{switchLabel} is ready to install",
        UpdatePhase.Ready when Ready?.Kind == UpdateAssetKind.Zip => $"{Ready.Label} is downloaded and verified",
        UpdatePhase.Ready => $"{Ready?.Label} is ready to install",
        UpdatePhase.Installing => "Installing the update…",
        UpdatePhase.UpToDate => "Flash is up to date",
        UpdatePhase.Failed => Error ?? UpdateText.CheckFailed,
        _ => "",
    };

    /// <summary>The quiet line the launcher's empty home shows while an update waits, or null.</summary>
    public string? Notice => Phase == UpdatePhase.Ready && Ready is { } r
        ? r.Kind == UpdateAssetKind.Msix ? $"Update ready: {r.Label}. Install it from Settings, General" : $"Update downloaded: {r.Label}. See Settings, General"
        : null;
}

/// <summary>The updater's failure lines, as the Mac words them.</summary>
public static class UpdateText
{
    /// <summary>The feed could not be read.</summary>
    public const string CheckFailed = "Could not check for updates.";

    /// <summary>The checksums file could not be read.</summary>
    public const string ChecksumsFailed = "Could not download release checksums.";

    /// <summary>The release lists no checksum for the Windows file.</summary>
    public const string ChecksumMissing = "Missing checksum for the Windows package.";

    /// <summary>The download's digest differs from the release's.</summary>
    public const string ChecksumMismatch = "Update checksum verification failed.";

    /// <summary>The download failed.</summary>
    public const string DownloadFailed = "Update download failed.";

    /// <summary>The package's signature is missing or not trusted.</summary>
    public const string SignatureFailed = "Update code signature verification failed.";

    /// <summary>The package is not this app, publisher or architecture.</summary>
    public const string IdentityMismatch = "Update package identity does not match Flash.";

    /// <summary>The package is not newer than the installed one.</summary>
    public const string NotNewer = "Update package is not newer than this installation.";

    /// <summary>Windows refused the install.</summary>
    public const string InstallFailed = "Could not install update.";

    /// <summary>The release feed answered with HTTP <paramref name="status"/>.</summary>
    public static string HttpFailed(int status) => string.Create(CultureInfo.InvariantCulture, $"Release server returned HTTP {status}.");
}

/// <summary>What the update row's button does.</summary>
public enum UpdateRowAction
{
    /// <summary>Ask the release feed now.</summary>
    Check,
    /// <summary>Install the staged MSIX (Flash closes and starts again).</summary>
    Install,
    /// <summary>Show the staged zip in File Explorer.</summary>
    Show,
}

/// <summary>The update row of Settings, General, as a pure function of the state.</summary>
public static class UpdateRow
{
    /// <summary>Whether Settings shows the self-updater and update track selector. Packaged Microsoft Store
    /// builds delegate updates exclusively to the Store (Store Policy 10.2.7).</summary>
    public static bool ShowsSelfUpdater(bool isStoreManaged) => !isStoreManaged;

    /// <summary>Whether Settings shows the Stable/Nightly track selector.</summary>
    public static bool ShowsTrackSelector(bool isStoreManaged) => !isStoreManaged;

    /// <summary>The row's title: the running version and channel.</summary>
    public static string Title(SemVer running, ReleaseChannel channel) =>
        channel == ReleaseChannel.Nightly ? $"Flash Nightly {running}" : $"Flash {running}";

    /// <summary>The button's label, what it does, and whether it can be pressed now.</summary>
    public static (string Label, UpdateRowAction Action, bool Enabled) Button(UpdateState state)
    {
        ArgumentNullException.ThrowIfNull(state);
        return state.Phase switch
        {
            UpdatePhase.Ready when state.Ready?.Kind == UpdateAssetKind.Zip => ("Show Update", UpdateRowAction.Show, true),
            UpdatePhase.Ready when state.Ready?.SwitchLabel is { } switchLabel => (switchLabel, UpdateRowAction.Install, true),
            UpdatePhase.Ready => ("Restart to Update", UpdateRowAction.Install, true),
            UpdatePhase.Checking or UpdatePhase.Downloading or UpdatePhase.Installing => ("Check for Updates", UpdateRowAction.Check, false),
            _ => ("Check for Updates", UpdateRowAction.Check, true),
        };
    }

    /// <summary>The line under the title: the state's line, or the channel when nothing happened yet.</summary>
    public static string Line(UpdateState state, ReleaseChannel channel)
    {
        ArgumentNullException.ThrowIfNull(state);
        return state.Line is { Length: > 0 } line ? line
            : channel == ReleaseChannel.Nightly ? "Follows the nightly builds" : "Follows the stable releases";
    }
}

using System.Text.Json;
using Flash.Kit.Apps;
using Flash.Kit.Support;

namespace Flash.Kit.Update;

/// <summary>The signature check of a downloaded package (WinVerifyTrust in the app, a fake in the tests).</summary>
public interface IUpdateTrust
{
    /// <summary>Null when <paramref name="packagePath"/> carries a valid signature that chains to a trusted root, else
    /// the reason in a few words (for the log; the user sees <see cref="UpdateText.SignatureFailed"/>).</summary>
    string? Check(string packagePath);
}

/// <summary>Hands a verified update to Windows (PackageManager in the app, a fake in the tests).</summary>
public interface IUpdateInstaller
{
    /// <summary>Installs or shows <paramref name="update"/>; null once handed over, else the failure line.</summary>
    Task<string?> InstallAsync(ReadyUpdate update);
}

/// <summary>What the updater knows about the running build.</summary>
/// <param name="Channel">The channel the build was stamped with.</param>
/// <param name="Running">The running package's identity.</param>
/// <param name="RequireSignature">True when the running package is signed (any signature kind but none): then
/// every update must be signed too. Only an unsigned developer registration takes unsigned packages, as a Mac
/// dev build does.</param>
/// <param name="StagingRoot">The folder downloads are staged under.</param>
/// <param name="RunningTag">Optional full release version or tag (e.g. <c>0.3.3-nightly.20261215.41</c> or <c>nightly</c>) when running a pre-release build.</param>
public sealed record UpdateEnvironment(ReleaseChannel Channel, PackageIdentity Running, bool RequireSignature, string StagingRoot, string? RunningTag = null)
{
    /// <summary>The running version as a release tag compares it.</summary>
    public SemVer RunningVersion => new(Running.Version.Major, Running.Version.Minor, Math.Max(0, Running.Version.Build));

    /// <summary>The User-Agent GitHub asks API clients to send.</summary>
    public string UserAgent => $"Flash/{RunningVersion} (windows; {ReleaseChannels.Name(Channel)})";
}

/// <summary>
/// The Windows auto-updater, the Mac's UpdateService in Windows terms: a quiet check 15 s after start and every
/// 6 hours (with the stored ETag, so an unchanged feed costs nothing), a channel gate before any asset is read,
/// then the Windows asset and <c>SHA256SUMS.txt</c> from the same release, all on allow-listed HTTPS addresses.
/// The download is staged in its own folder, its SHA-256 must match, an MSIX must carry the running package's
/// Name, Publisher and architecture and a higher version, and when the running package is signed it must pass
/// WinVerifyTrust. Only then is it offered; nothing installs without the user. Quiet checks never show a failure.
/// Runs on the UI thread; the heavy steps run on the pool and come back to it.
/// </summary>
public sealed class UpdateService
{
    /// <summary>Between quiet checks.</summary>
    public static readonly TimeSpan PollInterval = TimeSpan.FromHours(6);

    /// <summary>The first quiet check after start.</summary>
    public static readonly TimeSpan InitialDelay = TimeSpan.FromSeconds(15);

    /// <summary>The stored ETag of a channel's feed (key prefix).</summary>
    public const string ETagKeyPrefix = "updater.etag.";

    /// <summary>The SHA-256 of the last nightly handed to Windows (key prefix).</summary>
    public const string DigestKeyPrefix = "updater.digest.";

    /// <summary>The Windows release files, preferred first.</summary>
    public const string MsixSuffix = "-windows-x64.msix", ZipSuffix = "-windows-x64.zip", ChecksumsName = "SHA256SUMS.txt";

    /// <summary>The staging folders' name prefix.</summary>
    public const string StagingPrefix = "flash-update-";

    private readonly UpdateEnvironment _env;
    private readonly IUpdateTransport _transport;
    private readonly IUpdateTrust _trust;
    private readonly IUpdateInstaller _installer;
    private readonly IKeyValueStore _store;
    private readonly IUiTimers _timers;
    private IDisposable? _poll;
    private bool _busy;

    /// <summary>An updater for the build <paramref name="env"/> describes.</summary>
    public UpdateService(UpdateEnvironment env, IUpdateTransport transport, IUpdateTrust trust, IUpdateInstaller installer, IKeyValueStore store, IUiTimers timers)
    {
        ArgumentNullException.ThrowIfNull(env);
        _env = env;
        _transport = transport;
        _trust = trust;
        _installer = installer;
        _store = store;
        _timers = timers;
    }

    /// <summary>The state now.</summary>
    public UpdateState State { get; private set; } = UpdateState.Idle;

    /// <summary>The channel followed.</summary>
    public ReleaseChannel Channel => _env.Channel;

    /// <summary>The running version.</summary>
    public SemVer RunningVersion => _env.RunningVersion;

    /// <summary>Raised on the UI thread after every state change.</summary>
    public event Action<UpdateState>? Changed;

    /// <summary>Whether the quiet checks are scheduled.</summary>
    public bool IsScheduled => _poll is not null;

    private string ETagKey => ETagKeyPrefix + ReleaseChannels.Name(_env.Channel);

    private string DigestKey => DigestKeyPrefix + ReleaseChannels.Name(_env.Channel);

    /// <summary>Clears staging folders left by an earlier run and schedules the quiet checks.</summary>
    public void Start()
    {
        if (_poll is not null)
        {
            return;
        }
        CleanStaging(keep: null);
        _poll = _timers.Once(InitialDelay, Tick);
    }

    /// <summary>Stops the quiet checks.</summary>
    public void Stop()
    {
        _poll?.Dispose();
        _poll = null;
    }

    /// <summary>A check the user asked for (Settings): it skips the ETag and always ends in a visible state.</summary>
    public void CheckNow() => _ = CheckAsync(userInitiated: true);

    /// <summary>One check: feed, channel gate, assets, download and verification.</summary>
    public async Task CheckAsync(bool userInitiated)
    {
        if (_busy || State.Phase is UpdatePhase.Installing)
        {
            return;
        }
        if (State.Phase == UpdatePhase.Ready)
        {
            if (userInitiated)
            {
                Set(State);
            }
            return;
        }
        _busy = true;
        try
        {
            if (userInitiated)
            {
                Set(new UpdateState(UpdatePhase.Checking));
            }
            var outcome = await RunCheckAsync(userInitiated);
            if (outcome is not null)
            {
                Set(outcome);
            }
        }
        finally
        {
            _busy = false;
        }
    }

    /// <summary>Hands the staged update to Windows. An MSIX update closes Flash and Windows starts it again.</summary>
    public async Task InstallAsync()
    {
        if (State.Ready is not { } ready || State.Phase != UpdatePhase.Ready)
        {
            return;
        }
        if (ready.Kind == UpdateAssetKind.Zip)
        {
            if (await _installer.InstallAsync(ready) is { } shown)
            {
                AppLog.Warn("update file not shown");
                Set(new UpdateState(UpdatePhase.Failed, Error: shown));
            }
            return;
        }
        Set(new UpdateState(UpdatePhase.Installing, ready.Version, Ready: ready));
        // Windows may close Flash before the install call returns, so the digest is stored first and put
        // back when Windows refuses.
        var previous = _store.Get(DigestKey);
        _store.Set(DigestKey, ready.Sha256);
        if (await _installer.InstallAsync(ready) is { } failed)
        {
            _store.Set(DigestKey, previous ?? "");
            AppLog.Warn("update install refused");
            Set(new UpdateState(UpdatePhase.Failed, Error: failed));
        }
    }

    private void Tick()
    {
        _poll = _timers.Once(PollInterval, Tick);
        _ = CheckAsync(userInitiated: false);
    }

    private void Set(UpdateState state)
    {
        State = state;
        Changed?.Invoke(state);
    }

    // The outcome to show, or null to leave the state as it is (a quiet check that found nothing).
    private async Task<UpdateState?> RunCheckAsync(bool userInitiated)
    {
        UpdateState? Quiet(UpdateState shown) => userInitiated ? shown : null;
        GitHubRelease? release;
        try
        {
            var response = await _transport.GetAsync(ReleaseChannels.Endpoint(_env.Channel), userInitiated ? null : _store.Get(ETagKey), CancellationToken.None);
            if (response.Status == 304)
            {
                return Quiet(new UpdateState(UpdatePhase.UpToDate));
            }
            if (response.Status is < 200 or > 299)
            {
                AppLog.Info($"update feed status={response.Status}");
                return Quiet(new UpdateState(UpdatePhase.Failed, Error: UpdateText.HttpFailed(response.Status)));
            }
            if (_env.Channel == ReleaseChannel.Nightly)
            {
                var releases = JsonSerializer.Deserialize(response.Body, UpdateJsonContext.Default.ListGitHubRelease);
                if (releases is null)
                {
                    return Quiet(new UpdateState(UpdatePhase.Failed, Error: UpdateText.CheckFailed));
                }
                if (response.ETag is { Length: > 0 } listEtag)
                {
                    _store.Set(ETagKey, listEtag);
                }
                release = SelectNightlyRelease(releases);
                if (release is null)
                {
                    return Quiet(new UpdateState(UpdatePhase.UpToDate));
                }
            }
            else
            {
                release = JsonSerializer.Deserialize(response.Body, UpdateJsonContext.Default.GitHubRelease);
                if (release is null)
                {
                    return Quiet(new UpdateState(UpdatePhase.Failed, Error: UpdateText.CheckFailed));
                }
                if (response.ETag is { Length: > 0 } etag)
                {
                    _store.Set(ETagKey, etag);
                }
            }
        }
        catch (Exception e) when (e is HttpRequestException or IOException or JsonException or UpdateUrlRefusedException or TaskCanceledException)
        {
            AppLog.Info($"update check failed type={e.GetType().Name}");
            return Quiet(new UpdateState(UpdatePhase.Failed, Error: UpdateText.CheckFailed));
        }
        return await HandleReleaseAsync(release, userInitiated);
    }

    private async Task<UpdateState?> HandleReleaseAsync(GitHubRelease release, bool userInitiated)
    {
        UpdateState? Quiet(UpdateState shown) => userInitiated ? shown : null;
        var upToDate = new UpdateState(UpdatePhase.UpToDate);
        if (TargetVersion(release) is not { } version)
        {
            return Quiet(upToDate);
        }
        var asset = release.Assets.FirstOrDefault(a => a.Name.EndsWith(MsixSuffix, StringComparison.OrdinalIgnoreCase))
            ?? release.Assets.FirstOrDefault(a => a.Name.EndsWith(ZipSuffix, StringComparison.OrdinalIgnoreCase));
        var sums = release.Assets.FirstOrDefault(a => a.Name == ChecksumsName);
        if (asset is null || sums is null || !SafeName(asset.Name)
            || !Uri.TryCreate(asset.BrowserDownloadUrl, UriKind.Absolute, out var assetUrl) || !UpdateUrlGuard.IsAllowed(assetUrl)
            || !Uri.TryCreate(sums.BrowserDownloadUrl, UriKind.Absolute, out var sumsUrl) || !UpdateUrlGuard.IsAllowed(sumsUrl))
        {
            return Quiet(upToDate);
        }
        string expected;
        try
        {
            var sumsResponse = await _transport.GetAsync(sumsUrl, null, CancellationToken.None);
            if (sumsResponse.Status is < 200 or > 299)
            {
                return Quiet(new UpdateState(UpdatePhase.Failed, Error: UpdateText.ChecksumsFailed));
            }
            if (!ChecksumsParser.Parse(System.Text.Encoding.UTF8.GetString(sumsResponse.Body)).TryGetValue(asset.Name, out var digest))
            {
                return Quiet(new UpdateState(UpdatePhase.Failed, Error: UpdateText.ChecksumMissing));
            }
            expected = digest;
        }
        catch (Exception e) when (e is HttpRequestException or IOException or UpdateUrlRefusedException or TaskCanceledException)
        {
            AppLog.Info($"update checksums failed type={e.GetType().Name}");
            return Quiet(new UpdateState(UpdatePhase.Failed, Error: UpdateText.ChecksumsFailed));
        }
        // A nightly keeps its version between builds: the digest last handed to Windows tells them apart.
        if (_env.Channel == ReleaseChannel.Nightly && string.Equals(_store.Get(DigestKey), expected, StringComparison.OrdinalIgnoreCase))
        {
            return Quiet(upToDate);
        }
        var kind = asset.Name.EndsWith(MsixSuffix, StringComparison.OrdinalIgnoreCase) ? UpdateAssetKind.Msix : UpdateAssetKind.Zip;
        return await DownloadAsync(release, version, asset.Name, assetUrl, expected, kind, userInitiated);
    }

    // Picks the newest eligible nightly pre-release carrying Windows assets (preferring the highest SemVer pre-release,
    // falling back to a legacy "nightly" tag when no SemVer pre-releases exist).
    internal static GitHubRelease? SelectNightlyRelease(IReadOnlyList<GitHubRelease> releases)
    {
        GitHubRelease? bestSemVer = null;
        ReleaseVersion? bestVersion = null;
        GitHubRelease? legacyNightly = null;
        GitHubRelease? fallback = null;
        foreach (var candidate in releases)
        {
            if (candidate.Draft || (!candidate.Prerelease && candidate.TagName != "nightly"))
            {
                continue;
            }
            var hasPackage = candidate.Assets.Any(a =>
                a.Name.EndsWith(MsixSuffix, StringComparison.OrdinalIgnoreCase)
                || a.Name.EndsWith(ZipSuffix, StringComparison.OrdinalIgnoreCase));
            var hasSums = candidate.Assets.Any(a => a.Name == ChecksumsName);
            if (!hasPackage || !hasSums)
            {
                continue;
            }
            if (ReleaseVersion.Parse(candidate.TagName) is { IsPrerelease: true } parsed)
            {
                if (bestVersion is null || parsed > bestVersion)
                {
                    bestVersion = parsed;
                    bestSemVer = candidate;
                }
                continue;
            }
            if (candidate.TagName == "nightly" && legacyNightly is null)
            {
                legacyNightly = candidate;
            }
            fallback ??= candidate;
        }
        return bestSemVer ?? legacyNightly ?? fallback;
    }

    // Stable takes only a newer plain vX.Y.Z that is not a pre-release; Nightly only takes pre-releases.
    private string? TargetVersion(GitHubRelease release)
    {
        if (release.Draft)
        {
            return null;
        }
        if (_env.Channel == ReleaseChannel.Stable)
        {
            return !release.Prerelease && SemVer.Parse(release.TagName) is { } remote && remote > _env.RunningVersion ? remote.ToString() : null;
        }
        if (release.TagName != "nightly" && !release.Prerelease)
        {
            return null;
        }
        if (ReleaseVersion.Parse(release.TagName) is { } remoteRelease)
        {
            var localRelease = _env.RunningTag is not null
                ? ReleaseVersion.Parse(_env.RunningTag)
                : new ReleaseVersion(_env.RunningVersion.Major, _env.RunningVersion.Minor, _env.RunningVersion.Patch);
            if (localRelease is not null && remoteRelease <= localRelease)
            {
                return null;
            }
            return remoteRelease.ToString();
        }
        return release.TagName;
    }

    private async Task<UpdateState?> DownloadAsync(GitHubRelease release, string version, string name, Uri url, string expected, UpdateAssetKind kind, bool userInitiated)
    {
        Set(new UpdateState(UpdatePhase.Downloading, version));
        var folder = Path.Combine(_env.StagingRoot, StagingPrefix + Guid.NewGuid().ToString("N"));
        var file = Path.Combine(folder, name);
        string? failure;
        try
        {
            Directory.CreateDirectory(folder);
            var progress = new Progress<double>(p =>
            {
                if (State.Phase == UpdatePhase.Downloading)
                {
                    Set(State with { Progress = p });
                }
            });
            await _transport.DownloadAsync(url, file, progress, CancellationToken.None);
            failure = await Task.Run(() => Verify(file, expected, kind));
        }
        catch (Exception e) when (e is HttpRequestException or IOException or UnauthorizedAccessException or UpdateUrlRefusedException or TaskCanceledException)
        {
            AppLog.Info($"update download failed type={e.GetType().Name}");
            failure = UpdateText.DownloadFailed;
        }
        if (failure is not null)
        {
            TryDelete(folder);
            AppLog.Warn("update not verified");
            return userInitiated ? new UpdateState(UpdatePhase.Failed, Error: failure) : UpdateState.Idle;
        }
        CleanStaging(keep: folder);
        var ready = new ReadyUpdate(version, release.TagName, _env.Channel, expected, (release.Body ?? "").Trim(), file, kind);
        AppLog.Info($"update ready kind={kind}");
        return new UpdateState(UpdatePhase.Ready, version, Ready: ready);
    }

    // Off the UI thread: hashing, the manifest and WinVerifyTrust read the whole package.
    private string? Verify(string file, string expected, UpdateAssetKind kind)
    {
        if (!UpdatePackage.MatchesSha256(file, expected))
        {
            return UpdateText.ChecksumMismatch;
        }
        if (kind == UpdateAssetKind.Zip)
        {
            return null;
        }
        if (UpdatePackage.ReadIdentity(file) is not { } identity)
        {
            return UpdateText.IdentityMismatch;
        }
        if (UpdatePackage.CheckIdentity(identity, _env.Running, _env.Channel) is { } refused)
        {
            return refused;
        }
        if (_env.RequireSignature && _trust.Check(file) is { } reason)
        {
            AppLog.Warn($"update signature refused reason={reason}");
            return UpdateText.SignatureFailed;
        }
        return null;
    }

    // An asset name becomes a file name in the staging folder: no folders, no drive, nothing to climb out with.
    private static bool SafeName(string name) =>
        name.Length is > 0 and < 200 && Path.GetFileName(name) == name && name.IndexOfAny(Path.GetInvalidFileNameChars()) < 0 && name[0] != '.';

    private void CleanStaging(string? keep)
    {
        try
        {
            if (!Directory.Exists(_env.StagingRoot))
            {
                return;
            }
            foreach (var dir in Directory.EnumerateDirectories(_env.StagingRoot, StagingPrefix + "*"))
            {
                if (keep is null || !string.Equals(Path.GetFullPath(dir), Path.GetFullPath(keep), StringComparison.OrdinalIgnoreCase))
                {
                    TryDelete(dir);
                }
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Info("update staging not cleaned");
        }
    }

    private static void TryDelete(string dir)
    {
        try
        {
            Directory.Delete(dir, recursive: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Info("update staging folder not removed");
        }
    }
}

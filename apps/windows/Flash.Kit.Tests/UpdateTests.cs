using System.IO.Compression;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using Flash.Kit.Support;
using Flash.Kit.Update;

namespace Flash.Kit.Tests;

/// <summary>The Windows auto-updater: SemVer and channel gates, the address allow-list and redirects, the
/// checksum and identity checks, the signature rule and the state transitions.</summary>
public sealed class UpdateTests : IDisposable
{
    private const string Publisher = "CN=Flash Launcher";
    private const string AssetBase = "https://github.com/emresimseeek/flash-launcher/releases/download/";
    private static readonly PackageIdentity _running = new("FlashLauncher.Flash", Publisher, new Version(0, 3, 1, 0), "x64");

    private readonly Scratch _scratch = new("updater");

    public void Dispose() => _scratch.Dispose();

    // ---- SemVer ----

    [Theory]
    [InlineData("v0.3.2", 0, 3, 2)]
    [InlineData("0.10.0", 0, 10, 0)]
    [InlineData(" V1.2.3 ", 1, 2, 3)]
    public void SemVerParsesPlainVersions(string raw, int major, int minor, int patch) =>
        Assert.Equal(new SemVer(major, minor, patch), SemVer.Parse(raw));

    [Theory]
    [InlineData("v0.3.2-nightly.1")]
    [InlineData("0.3.2+build5")]
    [InlineData("nightly")]
    [InlineData("1.2")]
    [InlineData("1.2.3.4")]
    [InlineData("v1.-2.3")]
    [InlineData("")]
    [InlineData(null)]
    public void SemVerRefusesPrereleasesAndJunk(string? raw) => Assert.Null(SemVer.Parse(raw));

    [Fact]
    public void SemVerComparesNumericallyNotAsText()
    {
        Assert.True(SemVer.Parse("0.10.0")!.Value > SemVer.Parse("0.9.9")!.Value);
        Assert.True(SemVer.Parse("1.0.0")!.Value > SemVer.Parse("0.99.99")!.Value);
        Assert.True(SemVer.Parse("0.3.1")!.Value <= SemVer.Parse("v0.3.1")!.Value);
        Assert.False(SemVer.Parse("0.3.1")!.Value > SemVer.Parse("0.3.1")!.Value);
    }

    // ---- Channel and checksums ----

    [Fact]
    public void ChannelsReadSeparateFeedsAndDefaultToStable()
    {
        Assert.Equal(ReleaseChannel.Stable, ReleaseChannels.Parse(null));
        Assert.Equal(ReleaseChannel.Stable, ReleaseChannels.Parse("beta"));
        Assert.Equal(ReleaseChannel.Nightly, ReleaseChannels.Parse(" Nightly "));
        Assert.EndsWith("/releases/latest", ReleaseChannels.Endpoint(ReleaseChannel.Stable).AbsoluteUri, StringComparison.Ordinal);
        Assert.EndsWith("/releases?per_page=20", ReleaseChannels.Endpoint(ReleaseChannel.Nightly).AbsoluteUri, StringComparison.Ordinal);
        Assert.True(UpdateUrlGuard.IsAllowed(ReleaseChannels.Endpoint(ReleaseChannel.Stable)));
        Assert.True(UpdateUrlGuard.IsAllowed(ReleaseChannels.Endpoint(ReleaseChannel.Nightly)));
    }

    [Fact]
    public void ReleaseVersionOrdersDatedNightliesAndStableReleases()
    {
        var stable032 = ReleaseVersion.Parse("0.3.2")!;
        var nightly41 = ReleaseVersion.Parse("0.3.3-nightly.20261215.41")!;
        var nightly42 = ReleaseVersion.Parse("v0.3.3-nightly.20261215.42")!;
        var stable033 = ReleaseVersion.Parse("v0.3.3")!;

        Assert.True(stable032 < nightly41);
        Assert.True(nightly41 < nightly42);
        Assert.True(nightly41 < stable033);
        Assert.True(nightly42 < stable033);
        Assert.Equal("0.3.3-nightly.20261215.42", nightly42.ToString());
        Assert.True(nightly42.IsPrerelease);
        Assert.False(stable033.IsPrerelease);

        Assert.True(ReleaseVersion.Parse("v0.3.3-nightly.20261215.9")! < ReleaseVersion.Parse("v0.3.3-nightly.20261215.10")!);
        Assert.Null(ReleaseVersion.Parse("nightly"));
        Assert.Null(ReleaseVersion.Parse("v0.3.3-"));
        Assert.Null(ReleaseVersion.Parse("v0.3.3+build"));
    }

    [Fact]
    public void ChecksumsParserReadsBothFormsAndSkipsJunk()
    {
        var a = new string('a', 64);
        var b = new string('B', 64);
        var sums = ChecksumsParser.Parse($"{a}  Flash-v0.3.2-windows-x64.msix\r\n{b} *SHA-bin.zip\nnot a line\n{new string('c', 63)}  short.txt\n\n");
        Assert.Equal(2, sums.Count);
        Assert.Equal(a, sums["Flash-v0.3.2-windows-x64.msix"]);
        Assert.Equal(b.ToLowerInvariant(), sums["SHA-bin.zip"]);
    }

    // ---- Allow-list ----

    [Theory]
    [InlineData("https://api.github.com/repos/emresimseeek/flash-launcher/releases/latest")]
    [InlineData("https://github.com/emresimseeek/flash-launcher/releases/download/v0.3.2/SHA256SUMS.txt")]
    [InlineData("https://objects.githubusercontent.com/github-production-release-asset-2e65be/1/2")]
    [InlineData("https://release-assets.githubusercontent.com/github-production-release-asset/1/2?sig=x")]
    public void TheReleaseAddressesAreAllowed(string url) => Assert.True(UpdateUrlGuard.IsAllowed(new Uri(url)));

    [Theory]
    [InlineData("http://github.com/emresimseeek/flash-launcher/releases/download/v1/a.msix")]
    [InlineData("https://github.com/someone-else/flash-launcher/releases/download/v1/a.msix")]
    [InlineData("https://api.github.com/repos/someone-else/repo/releases/latest")]
    [InlineData("https://github.com:8443/emresimseeek/flash-launcher/releases/download/v1/a.msix")]
    [InlineData("https://user:pw@github.com/emresimseeek/flash-launcher/x")]
    [InlineData("https://evil.example/emresimseeek/flash-launcher/releases/download/v1/a.msix")]
    [InlineData("https://objects.githubusercontent.com.evil.example/a")]
    [InlineData("https://raw.githubusercontent.com/emresimseeek/flash-launcher/main/a")]
    [InlineData("file:///C:/Windows/notepad.exe")]
    public void EverythingElseIsRefused(string url) => Assert.False(UpdateUrlGuard.IsAllowed(new Uri(url)));

    // ---- Transport redirects ----

    private sealed class ScriptedHandler(Func<HttpRequestMessage, HttpResponseMessage> answer) : HttpMessageHandler
    {
        public List<Uri> Requested { get; } = [];

        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            Requested.Add(request.RequestUri!);
            return Task.FromResult(answer(request));
        }
    }

    private static HttpResponseMessage Redirect(string to) => new(HttpStatusCode.Found) { Headers = { Location = new Uri(to) } };

    [Fact]
    public async Task TheTransportFollowsRedirectsOnlyToAllowedHosts()
    {
        const string cdn = "https://release-assets.githubusercontent.com/github-production-release-asset/1/2";
        var handler = new ScriptedHandler(r => r.RequestUri!.Host == "github.com"
            ? Redirect(cdn)
            : new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent([1, 2, 3]) });
        using var transport = new HttpUpdateTransport("Flash/test", handler);
        var path = Path.Combine(_scratch.Path, "ok.bin");
        await transport.DownloadAsync(new Uri(AssetBase + "v0.3.2/a.msix"), path, null, TestContext.Current.CancellationToken);

        Assert.Equal([1, 2, 3], await File.ReadAllBytesAsync(path, TestContext.Current.CancellationToken));
        Assert.Equal(["github.com", "release-assets.githubusercontent.com"], handler.Requested.Select(u => u.Host));
    }

    [Fact]
    public async Task ARedirectToAnUntrustedHostStopsBeforeItIsFetched()
    {
        var handler = new ScriptedHandler(r => r.RequestUri!.Host == "github.com"
            ? Redirect("https://evil.example/payload.msix")
            : new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent([6, 6, 6]) });
        using var transport = new HttpUpdateTransport("Flash/test", handler);
        var refused = await Assert.ThrowsAsync<UpdateUrlRefusedException>(() =>
            transport.DownloadAsync(new Uri(AssetBase + "v0.3.2/a.msix"), Path.Combine(_scratch.Path, "bad.bin"), null, TestContext.Current.CancellationToken));

        Assert.Equal("evil.example", refused.Url.Host);
        Assert.Single(handler.Requested);
        Assert.False(File.Exists(Path.Combine(_scratch.Path, "bad.bin")));
    }

    [Fact]
    public async Task ADowngradeToHttpOrARedirectLoopIsRefused()
    {
        var toHttp = new ScriptedHandler(_ => Redirect("http://release-assets.githubusercontent.com/a"));
        using (var transport = new HttpUpdateTransport("Flash/test", toHttp))
        {
            await Assert.ThrowsAsync<UpdateUrlRefusedException>(() => transport.GetAsync(new Uri(AssetBase + "v1/SHA256SUMS.txt"), null, TestContext.Current.CancellationToken));
        }
        var loop = new ScriptedHandler(r => Redirect(r.RequestUri!.AbsoluteUri));
        using var looping = new HttpUpdateTransport("Flash/test", loop);
        await Assert.ThrowsAsync<HttpRequestException>(() => looping.GetAsync(new Uri(AssetBase + "v1/SHA256SUMS.txt"), null, TestContext.Current.CancellationToken));
        Assert.Equal(HttpUpdateTransport.MaxRedirects + 1, loop.Requested.Count);
    }

    [Fact]
    public async Task TheFeedRequestCarriesTheETagAndUserAgent()
    {
        HttpRequestMessage? seen = null;
        var handler = new ScriptedHandler(r =>
        {
            seen = r;
            return new HttpResponseMessage(HttpStatusCode.NotModified);
        });
        using var transport = new HttpUpdateTransport("Flash/0.3.1 (windows; stable)", handler);
        var response = await transport.GetAsync(ReleaseChannels.Endpoint(ReleaseChannel.Stable), "\"abc\"", TestContext.Current.CancellationToken);

        Assert.Equal(304, response.Status);
        Assert.Equal("\"abc\"", Assert.Single(seen!.Headers.IfNoneMatch).ToString());
        Assert.Contains("Flash/0.3.1", seen.Headers.UserAgent.ToString(), StringComparison.Ordinal);
    }

    // ---- Package checks ----

    private string Msix(string name = "FlashLauncher.Flash", string publisher = Publisher, string version = "0.3.2.0", string arch = "x64", string file = "pkg.msix")
    {
        var path = Path.Combine(_scratch.Path, file);
        using var zip = ZipFile.Open(path, ZipArchiveMode.Create);
        using var writer = new StreamWriter(zip.CreateEntry("AppxManifest.xml").Open());
        writer.Write($"""
            <?xml version="1.0" encoding="utf-8"?>
            <Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
              <Identity Name="{name}" Publisher="{publisher}" Version="{version}" ProcessorArchitecture="{arch}" />
            </Package>
            """);
        return path;
    }

    private static string Sha(string path) => Convert.ToHexStringLower(SHA256.HashData(File.ReadAllBytes(path)));

    [Fact]
    public void TheManifestIdentityIsReadFromThePackage()
    {
        var identity = UpdatePackage.ReadIdentity(Msix());
        Assert.Equal(new PackageIdentity("FlashLauncher.Flash", Publisher, new Version(0, 3, 2, 0), "x64"), identity);
        var notZip = Path.Combine(_scratch.Path, "plain.msix");
        File.WriteAllText(notZip, "not a package");
        Assert.Null(UpdatePackage.ReadIdentity(notZip));
    }

    [Fact]
    public void AManifestWithADtdIsRefused()
    {
        using var stream = new MemoryStream(Encoding.UTF8.GetBytes(
            "<?xml version=\"1.0\"?><!DOCTYPE x [<!ENTITY e SYSTEM \"file:///C:/Windows/win.ini\">]>"
            + "<Package xmlns=\"http://schemas.microsoft.com/appx/manifest/foundation/windows10\"><Identity Name=\"&e;\" Publisher=\"p\" Version=\"1.0.0.0\"/></Package>"));
        Assert.Null(UpdatePackage.ReadIdentity(stream));
    }

    [Fact]
    public void OnlyTheSameFamilyAndArchitectureAtAHigherVersionMayReplaceTheRunningPackage()
    {
        PackageIdentity With(string? name = null, string? publisher = null, Version? version = null, string? arch = null) =>
            new(name ?? _running.Name, publisher ?? _running.Publisher, version ?? new Version(0, 3, 2, 0), arch ?? "x64");

        Assert.Null(UpdatePackage.CheckIdentity(With(), _running, ReleaseChannel.Stable));
        Assert.Null(UpdatePackage.CheckIdentity(With(arch: "X64"), _running, ReleaseChannel.Stable));
        Assert.Equal(UpdateText.IdentityMismatch, UpdatePackage.CheckIdentity(With(name: "Other.App"), _running, ReleaseChannel.Stable));
        Assert.Equal(UpdateText.IdentityMismatch, UpdatePackage.CheckIdentity(With(publisher: "CN=Someone Else"), _running, ReleaseChannel.Stable));
        Assert.Equal(UpdateText.IdentityMismatch, UpdatePackage.CheckIdentity(With(arch: "arm64"), _running, ReleaseChannel.Stable));
        Assert.Equal(UpdateText.NotNewer, UpdatePackage.CheckIdentity(With(version: _running.Version), _running, ReleaseChannel.Stable));
        Assert.Equal(UpdateText.NotNewer, UpdatePackage.CheckIdentity(With(version: new Version(0, 3, 0, 9)), _running, ReleaseChannel.Stable));
        Assert.Null(UpdatePackage.CheckIdentity(With(version: _running.Version), _running, ReleaseChannel.Nightly));
    }

    [Fact]
    public void Sha256MatchIsCaseInsensitiveAndDetectsTampering()
    {
        var path = Msix();
        var digest = Sha(path);
        Assert.True(UpdatePackage.MatchesSha256(path, digest.ToUpperInvariant()));
        File.AppendAllText(path, "x");
        Assert.False(UpdatePackage.MatchesSha256(path, digest));
        Assert.False(UpdatePackage.MatchesSha256(path, "abc"));
    }

    // ---- The service ----

    private sealed class FakeTransport : IUpdateTransport
    {
        public Dictionary<string, UpdateHttpResponse> Pages { get; } = new(StringComparer.Ordinal);
        public Dictionary<string, string> Files { get; } = new(StringComparer.Ordinal);
        public List<(Uri Url, string? ETag)> Gets { get; } = [];
        public List<Uri> Downloads { get; } = [];
        public Exception? Throw { get; set; }

        public Task<UpdateHttpResponse> GetAsync(Uri url, string? etag, CancellationToken cancel)
        {
            Gets.Add((url, etag));
            if (Throw is { } e)
            {
                throw e;
            }
            return Task.FromResult(Pages.TryGetValue(url.AbsoluteUri, out var page) ? page : new UpdateHttpResponse(404, null, []));
        }

        public Task DownloadAsync(Uri url, string path, IProgress<double>? progress, CancellationToken cancel)
        {
            Downloads.Add(url);
            if (!Files.TryGetValue(url.AbsoluteUri, out var source))
            {
                throw new HttpRequestException("404");
            }
            File.Copy(source, path, overwrite: true);
            return Task.CompletedTask;
        }
    }

    private sealed class FakeTrust(string? answer = null) : IUpdateTrust
    {
        public List<string> Checked { get; } = [];

        public string? Check(string packagePath)
        {
            Checked.Add(packagePath);
            return answer;
        }
    }

    private sealed class FakeInstaller(string? answer = null) : IUpdateInstaller
    {
        public List<ReadyUpdate> Installed { get; } = [];

        public Task<string?> InstallAsync(ReadyUpdate update)
        {
            Installed.Add(update);
            return Task.FromResult(answer);
        }
    }

    private sealed record Rig(UpdateService Service, FakeTransport Transport, FakeTrust Trust, FakeInstaller Installer, MemoryStore Store, FakeTimers Timers);

    private static string Json(string tag, bool prerelease = false, string? msix = null, string? zip = null, bool sums = true, string? msixUrl = null, bool draft = false)
    {
        var assets = new List<string>();
        if (msix is not null)
        {
            assets.Add($$"""{"name":"{{msix}}","browser_download_url":"{{msixUrl ?? AssetBase + tag + "/" + msix}}","size":3}""");
        }
        if (zip is not null)
        {
            assets.Add($$"""{"name":"{{zip}}","browser_download_url":"{{AssetBase + tag + "/" + zip}}","size":3}""");
        }
        if (sums)
        {
            assets.Add($$"""{"name":"SHA256SUMS.txt","browser_download_url":"{{AssetBase + tag}}/SHA256SUMS.txt","size":200}""");
        }
        return $$"""{"tag_name":"{{tag}}","prerelease":{{(prerelease ? "true" : "false")}},"draft":{{(draft ? "true" : "false")}},"body":" Notes ","assets":[{{string.Join(",", assets)}}],"unknown":{"x":1} }""";
    }

    private Rig Make(ReleaseChannel channel = ReleaseChannel.Stable, bool signed = true, string? trust = null, string? install = null, PackageIdentity? running = null, string? runningTag = null)
    {
        var transport = new FakeTransport();
        var fakeTrust = new FakeTrust(trust);
        var installer = new FakeInstaller(install);
        var store = new MemoryStore();
        var timers = new FakeTimers();
        var env = new UpdateEnvironment(channel, running ?? _running, signed, Path.Combine(_scratch.Path, "staging"), runningTag);
        return new Rig(new UpdateService(env, transport, fakeTrust, installer, store, timers), transport, fakeTrust, installer, store, timers);
    }

    // Publishes a release whose Windows file is <paramref name="file"/> with its real (or a given) digest.
    private static void Publish(Rig rig, ReleaseChannel channel, string json, string tag, string assetName, string file, string? digest = null, string? etag = null)
    {
        rig.Transport.Pages[ReleaseChannels.Endpoint(channel).AbsoluteUri] = new UpdateHttpResponse(200, etag, Encoding.UTF8.GetBytes(json));
        rig.Transport.Pages[AssetBase + tag + "/SHA256SUMS.txt"] = new UpdateHttpResponse(200, null,
            Encoding.UTF8.GetBytes($"{digest ?? Sha(file)}  {assetName}\n{new string('0', 64)}  Flash-{tag}-macos-arm64.dmg\n"));
        rig.Transport.Files[AssetBase + tag + "/" + assetName] = file;
    }

    [Fact]
    public async Task ANewerSignedStableReleaseIsDownloadedVerifiedAndOffered()
    {
        var rig = Make();
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix(), etag: "\"e1\"");

        await rig.Service.CheckAsync(userInitiated: true);

        var state = rig.Service.State;
        Assert.Equal(UpdatePhase.Ready, state.Phase);
        Assert.Equal("0.3.2", state.Ready!.Version);
        Assert.Equal(UpdateAssetKind.Msix, state.Ready.Kind);
        Assert.Equal("Notes", state.Ready.Notes);
        Assert.True(File.Exists(state.Ready.FilePath));
        Assert.StartsWith(Path.Combine(_scratch.Path, "staging", UpdateService.StagingPrefix), state.Ready.FilePath, StringComparison.OrdinalIgnoreCase);
        Assert.Single(rig.Trust.Checked);
        Assert.Equal("v0.3.2 is ready to install", state.Line);
        Assert.Equal("Update ready: v0.3.2. Install it from Settings, General", state.Notice);
        Assert.Equal("\"e1\"", rig.Store.Get(UpdateService.ETagKeyPrefix + "stable"));
    }

    [Fact]
    public async Task StateTransitionsRunCheckingDownloadingReady()
    {
        var rig = Make();
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix());
        var phases = new List<UpdatePhase>();
        rig.Service.Changed += s => phases.Add(s.Phase);

        await rig.Service.CheckAsync(userInitiated: true);

        Assert.Equal([UpdatePhase.Checking, UpdatePhase.Downloading, UpdatePhase.Ready], phases.Distinct());
    }

    [Theory]
    [InlineData("v0.3.1", false)]
    [InlineData("v0.3.0", false)]
    [InlineData("v0.4.0-beta.1", false)]
    [InlineData("v0.3.3-nightly.20261215.42", true)]
    [InlineData("v0.3.3-nightly.20261215.42", false)]
    [InlineData("v0.4.0", true)]
    [InlineData("nightly", false)]
    public async Task StableOnlyTakesANewerPlainRelease(string tag, bool prerelease)
    {
        var rig = Make();
        var name = $"Flash-{tag}-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json(tag, prerelease, msix: name), tag, name, Msix(version: "9.0.0.0"));

        await rig.Service.CheckAsync(userInitiated: true);

        Assert.Equal(UpdatePhase.UpToDate, rig.Service.State.Phase);
        Assert.Empty(rig.Transport.Downloads);
        Assert.Equal("Flash is up to date", rig.Service.State.Line);
    }

    [Fact]
    public async Task ADraftIsNeverTaken()
    {
        var rig = Make();
        const string name = "Flash-v0.4.0-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.4.0", msix: name, draft: true), "v0.4.0", name, Msix());
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.UpToDate, rig.Service.State.Phase);
    }

    [Fact]
    public async Task NightlyIgnoresAStableReleaseAndTracksTheNightlyDigest()
    {
        var stableOnNightly = Make(ReleaseChannel.Nightly);
        stableOnNightly.Transport.Pages[ReleaseChannels.Endpoint(ReleaseChannel.Nightly).AbsoluteUri] =
            new UpdateHttpResponse(200, null, Encoding.UTF8.GetBytes($"[{Json("v9.9.9", msix: "Flash-v9.9.9-windows-x64.msix")}]"));
        await stableOnNightly.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.UpToDate, stableOnNightly.Service.State.Phase);

        var rig = Make(ReleaseChannel.Nightly);
        const string name = "Flash-nightly-windows-x64.msix";
        var file = Msix(version: "0.3.1.0");
        Publish(rig, ReleaseChannel.Nightly, $"[{Json("nightly", prerelease: true, msix: name)}]", "nightly", name, file);
        // The nightly already handed to Windows has this digest: nothing to do.
        rig.Store.Set(UpdateService.DigestKeyPrefix + "nightly", Sha(file).ToUpperInvariant());
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.UpToDate, rig.Service.State.Phase);
        Assert.Empty(rig.Transport.Downloads);

        rig.Store.Set(UpdateService.DigestKeyPrefix + "nightly", new string('f', 64));
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.Ready, rig.Service.State.Phase);
        Assert.StartsWith("Nightly (", rig.Service.State.Ready!.Label, StringComparison.Ordinal);
    }

    [Fact]
    public async Task NightlyPicksNewestDatedPrereleaseAndUpgradesLegacyInstalls()
    {
        const string tag42 = "v0.3.3-nightly.20261215.42";
        const string name42 = $"Flash-{tag42}-windows-x64.msix";
        var file42 = Msix(version: "0.3.3.0", file: "nightly42.msix");
        var feedJson = "[" + string.Join(",",
            Json("v0.3.4-nightly.20261216.99", prerelease: true, msix: "Flash-draft-windows-x64.msix", draft: true),
            Json("v0.3.3", prerelease: false, msix: "Flash-v0.3.3-windows-x64.msix"),
            Json(tag42, prerelease: true, msix: name42),
            Json("v0.3.3-nightly.20261215.41", prerelease: true, msix: "Flash-v0.3.3-nightly.20261215.41-windows-x64.msix"),
            Json("nightly", prerelease: true, msix: "Flash-nightly-windows-x64.msix")) + "]";

        // Dated nightly 0.3.3-nightly.20261215.41 upgrades to v0.3.3-nightly.20261215.42.
        var running41 = new PackageIdentity("FlashLauncher.Flash", Publisher, new Version(0, 3, 3, 0), "x64");
        var rig41 = Make(ReleaseChannel.Nightly, running: running41, runningTag: "0.3.3-nightly.20261215.41");
        Publish(rig41, ReleaseChannel.Nightly, feedJson, tag42, name42, file42);
        await rig41.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.Ready, rig41.Service.State.Phase);
        Assert.Equal(tag42, rig41.Service.State.Ready!.Tag);
        Assert.Equal("0.3.3-nightly.20261215.42", rig41.Service.State.Ready.Version);

        // Already on 0.3.3-nightly.20261215.42 stays up to date.
        var rig42 = Make(ReleaseChannel.Nightly, running: running41, runningTag: "0.3.3-nightly.20261215.42");
        Publish(rig42, ReleaseChannel.Nightly, feedJson, tag42, name42, file42);
        await rig42.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.UpToDate, rig42.Service.State.Phase);
        Assert.Empty(rig42.Transport.Downloads);

        // Legacy nightly installs (stamped 0.3.2 or literal "nightly") upgrade cleanly to v0.3.3-nightly.20261215.42.
        var running032 = new PackageIdentity("FlashLauncher.Flash", Publisher, new Version(0, 3, 2, 0), "x64");
        foreach (var legacyTag in new string?[] { null, "nightly" })
        {
            var legacyRig = Make(ReleaseChannel.Nightly, running: running032, runningTag: legacyTag);
            Publish(legacyRig, ReleaseChannel.Nightly, feedJson, tag42, name42, file42);
            await legacyRig.Service.CheckAsync(userInitiated: true);
            Assert.Equal(UpdatePhase.Ready, legacyRig.Service.State.Phase);
            Assert.Equal(tag42, legacyRig.Service.State.Ready!.Tag);
        }
    }

    [Fact]
    public async Task TheStableFeedIsNeverAskedOnNightlyAndTheReverse()
    {
        var nightly = Make(ReleaseChannel.Nightly);
        await nightly.Service.CheckAsync(userInitiated: true);
        Assert.Equal(ReleaseChannels.Endpoint(ReleaseChannel.Nightly), Assert.Single(nightly.Transport.Gets).Url);

        var stable = Make();
        await stable.Service.CheckAsync(userInitiated: true);
        Assert.Equal(ReleaseChannels.Endpoint(ReleaseChannel.Stable), Assert.Single(stable.Transport.Gets).Url);
    }

    [Fact]
    public async Task ATamperedDownloadIsRejectedAndRemoved()
    {
        var rig = Make();
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix(), digest: new string('a', 64));

        await rig.Service.CheckAsync(userInitiated: true);

        Assert.Equal(UpdatePhase.Failed, rig.Service.State.Phase);
        Assert.Equal(UpdateText.ChecksumMismatch, rig.Service.State.Line);
        Assert.Empty(rig.Trust.Checked);
        Assert.Empty(Directory.EnumerateFileSystemEntries(Path.Combine(_scratch.Path, "staging")));
    }

    [Fact]
    public async Task AMissingChecksumOrChecksumsFileIsAFailure()
    {
        var rig = Make();
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix());
        rig.Transport.Pages[AssetBase + "v0.3.2/SHA256SUMS.txt"] = new UpdateHttpResponse(200, null, Encoding.UTF8.GetBytes($"{new string('0', 64)}  other.dmg\n"));
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdateText.ChecksumMissing, rig.Service.State.Error);

        rig.Transport.Pages[AssetBase + "v0.3.2/SHA256SUMS.txt"] = new UpdateHttpResponse(500, null, []);
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdateText.ChecksumsFailed, rig.Service.State.Error);
        Assert.Empty(rig.Transport.Downloads);
    }

    [Fact]
    public async Task AnAssetOffTheAllowListIsNeverFetched()
    {
        var rig = Make();
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name, msixUrl: "https://evil.example/Flash-v0.3.2-windows-x64.msix"), "v0.3.2", name, Msix());
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.UpToDate, rig.Service.State.Phase);
        Assert.Empty(rig.Transport.Downloads);
        Assert.Single(rig.Transport.Gets);
    }

    [Fact]
    public async Task AnAssetNameThatClimbsOutOfStagingIsIgnored()
    {
        var rig = Make();
        const string name = "..\\..\\Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name.Replace("\\", "\\\\", StringComparison.Ordinal)), "v0.3.2", name, Msix());
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.UpToDate, rig.Service.State.Phase);
        Assert.Empty(rig.Transport.Downloads);
    }

    [Fact]
    public async Task APackageFromAnotherPublisherOrNotNewerIsRejected()
    {
        var rig = Make();
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix(publisher: "CN=Mallory", file: "a.msix"));
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdateText.IdentityMismatch, rig.Service.State.Error);

        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix(version: "0.3.1.0", file: "b.msix"));
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdateText.NotNewer, rig.Service.State.Error);
        Assert.Empty(rig.Trust.Checked);
    }

    [Fact]
    public async Task ASignedInstallRequiresATrustedSignature()
    {
        var rig = Make(signed: true, trust: "TRUST_E_NOSIGNATURE");
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix());

        await rig.Service.CheckAsync(userInitiated: true);

        Assert.Equal(UpdateText.SignatureFailed, rig.Service.State.Error);
        Assert.Empty(Directory.EnumerateFileSystemEntries(Path.Combine(_scratch.Path, "staging")));
    }

    [Fact]
    public async Task AnUnsignedDevBuildTakesAnUnsignedPackageButStillChecksEverythingElse()
    {
        var rig = Make(signed: false, trust: "TRUST_E_NOSIGNATURE");
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix());
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.Ready, rig.Service.State.Phase);
        Assert.Empty(rig.Trust.Checked);

        var tampered = Make(signed: false);
        Publish(tampered, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix(file: "t.msix"), digest: new string('b', 64));
        await tampered.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdateText.ChecksumMismatch, tampered.Service.State.Error);
    }

    [Fact]
    public async Task AZipIsUsedOnlyWithoutAnMsixAndIsShownNotInstalled()
    {
        var rig = Make();
        const string zipName = "Flash-v0.3.2-windows-x64.zip";
        var zip = Path.Combine(_scratch.Path, "flash.zip");
        await File.WriteAllBytesAsync(zip, [1, 2, 3, 4], TestContext.Current.CancellationToken);
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", zip: zipName), "v0.3.2", zipName, zip);

        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdateAssetKind.Zip, rig.Service.State.Ready!.Kind);
        Assert.Equal("v0.3.2 is downloaded and verified", rig.Service.State.Line);
        Assert.Empty(rig.Trust.Checked);

        await rig.Service.InstallAsync();
        Assert.Equal(UpdatePhase.Ready, rig.Service.State.Phase);
        Assert.Single(rig.Installer.Installed);
        Assert.Null(rig.Store.Get(UpdateService.DigestKeyPrefix + "stable"));

        var both = Make();
        const string msixName = "Flash-v0.3.2-windows-x64.msix";
        Publish(both, ReleaseChannel.Stable, Json("v0.3.2", msix: msixName, zip: zipName), "v0.3.2", msixName, Msix());
        await both.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdateAssetKind.Msix, both.Service.State.Ready!.Kind);
    }

    [Fact]
    public async Task InstallHandsTheMsixToWindowsAndRemembersItsDigest()
    {
        var rig = Make();
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix());
        await rig.Service.CheckAsync(userInitiated: true);
        var ready = rig.Service.State.Ready!;

        await rig.Service.InstallAsync();

        Assert.Equal(UpdatePhase.Installing, rig.Service.State.Phase);
        Assert.Equal(ready, Assert.Single(rig.Installer.Installed));
        Assert.Equal(ready.Sha256, rig.Store.Get(UpdateService.DigestKeyPrefix + "stable"));
    }

    [Fact]
    public async Task ARefusedInstallFailsAndForgetsTheDigest()
    {
        var rig = Make(install: UpdateText.InstallFailed);
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix());
        await rig.Service.CheckAsync(userInitiated: true);

        await rig.Service.InstallAsync();

        Assert.Equal(UpdatePhase.Failed, rig.Service.State.Phase);
        Assert.Equal(UpdateText.InstallFailed, rig.Service.State.Line);
        Assert.Equal("", rig.Store.Get(UpdateService.DigestKeyPrefix + "stable"));
    }

    [Fact]
    public async Task QuietChecksShowNoFailureAndUseTheStoredETag()
    {
        var rig = Make();
        rig.Store.Set(UpdateService.ETagKeyPrefix + "stable", "\"old\"");
        rig.Transport.Throw = new HttpRequestException("offline");
        var phases = new List<UpdatePhase>();
        rig.Service.Changed += s => phases.Add(s.Phase);

        await rig.Service.CheckAsync(userInitiated: false);

        Assert.Equal(UpdatePhase.Idle, rig.Service.State.Phase);
        Assert.Empty(phases);
        Assert.Equal("\"old\"", Assert.Single(rig.Transport.Gets).ETag);

        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Null(rig.Transport.Gets[1].ETag);
        Assert.Equal(UpdateText.CheckFailed, rig.Service.State.Error);
    }

    [Fact]
    public async Task NotModifiedAndServerErrorsAreReportedOnlyWhenAsked()
    {
        var rig = Make();
        rig.Transport.Pages[ReleaseChannels.Endpoint(ReleaseChannel.Stable).AbsoluteUri] = new UpdateHttpResponse(304, null, []);
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.UpToDate, rig.Service.State.Phase);

        rig.Transport.Pages[ReleaseChannels.Endpoint(ReleaseChannel.Stable).AbsoluteUri] = new UpdateHttpResponse(503, null, []);
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal("Release server returned HTTP 503.", rig.Service.State.Line);

        rig.Transport.Pages[ReleaseChannels.Endpoint(ReleaseChannel.Stable).AbsoluteUri] = new UpdateHttpResponse(200, null, Encoding.UTF8.GetBytes("{not json"));
        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdateText.CheckFailed, rig.Service.State.Error);
    }

    [Fact]
    public async Task AReadyUpdateIsNotDownloadedAgain()
    {
        var rig = Make();
        const string name = "Flash-v0.3.2-windows-x64.msix";
        Publish(rig, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, Msix());
        await rig.Service.CheckAsync(userInitiated: false);
        Assert.Equal(UpdatePhase.Ready, rig.Service.State.Phase);

        var raised = 0;
        rig.Service.Changed += _ => raised++;
        await rig.Service.CheckAsync(userInitiated: false);
        await rig.Service.CheckAsync(userInitiated: true);

        Assert.Single(rig.Transport.Downloads);
        Assert.Equal(1, raised);
        Assert.Equal(UpdatePhase.Ready, rig.Service.State.Phase);
    }

    [Fact]
    public void StartSchedulesAQuietCheckAndCleansOldStaging()
    {
        var rig = Make();
        var old = Path.Combine(_scratch.Path, "staging", UpdateService.StagingPrefix + "old");
        Directory.CreateDirectory(old);
        var keep = Path.Combine(_scratch.Path, "staging", "not-ours");
        Directory.CreateDirectory(keep);

        rig.Service.Start();
        rig.Service.Start();

        Assert.True(rig.Service.IsScheduled);
        Assert.Equal(UpdateService.InitialDelay, Assert.Single(rig.Timers.Live).Delay);
        Assert.False(Directory.Exists(old));
        Assert.True(Directory.Exists(keep));

        rig.Timers.FireAll();
        Assert.Equal(UpdateService.PollInterval, Assert.Single(rig.Timers.Live).Delay);
        Assert.Single(rig.Transport.Gets);

        rig.Service.Stop();
        Assert.False(rig.Service.IsScheduled);
        Assert.Empty(rig.Timers.Live);
    }

    [Fact]
    public void TheLinesReadAsOnTheMac()
    {
        Assert.Equal("Downloading v0.3.2… 42%", new UpdateState(UpdatePhase.Downloading, "0.3.2", 0.421).Line);
        Assert.Equal("Downloading v0.3.2…", new UpdateState(UpdatePhase.Downloading, "0.3.2").Line);
        Assert.Equal("Checking for updates…", new UpdateState(UpdatePhase.Checking).Line);
        Assert.Equal("Installing the update…", new UpdateState(UpdatePhase.Installing).Line);
        Assert.Null(new UpdateState(UpdatePhase.UpToDate).Notice);
        Assert.Equal("", UpdateState.Idle.Line);
    }

    [Fact]
    public void TheUserAgentNamesTheVersionAndChannel()
    {
        var env = new UpdateEnvironment(ReleaseChannel.Nightly, _running, false, _scratch.Path);
        Assert.Equal("Flash/0.3.1 (windows; nightly)", env.UserAgent);
        Assert.Equal(new SemVer(0, 3, 1), env.RunningVersion);
    }
    // ---- Settings row and launcher notice ----

    [Fact]
    public void TheSettingsRowFollowsTheState()
    {
        var msix = new ReadyUpdate("0.3.2", "v0.3.2", ReleaseChannel.Stable, new string('a', 64), "", "x.msix", UpdateAssetKind.Msix);
        var zip = msix with { Kind = UpdateAssetKind.Zip, FilePath = "x.zip" };
        Assert.Equal(("Check for Updates", UpdateRowAction.Check, true), UpdateRow.Button(UpdateState.Idle));
        Assert.Equal(("Check for Updates", UpdateRowAction.Check, false), UpdateRow.Button(new UpdateState(UpdatePhase.Downloading, "0.3.2")));
        Assert.Equal(("Check for Updates", UpdateRowAction.Check, false), UpdateRow.Button(new UpdateState(UpdatePhase.Installing, Ready: msix)));
        Assert.Equal(("Restart to Update", UpdateRowAction.Install, true), UpdateRow.Button(new UpdateState(UpdatePhase.Ready, Ready: msix)));
        Assert.Equal(("Show Update", UpdateRowAction.Show, true), UpdateRow.Button(new UpdateState(UpdatePhase.Ready, Ready: zip)));
        Assert.Equal(("Check for Updates", UpdateRowAction.Check, true), UpdateRow.Button(new UpdateState(UpdatePhase.Failed, Error: "x")));
        Assert.Equal("Flash 0.3.1", UpdateRow.Title(new SemVer(0, 3, 1), ReleaseChannel.Stable));
        Assert.Equal("Flash Nightly 0.3.1", UpdateRow.Title(new SemVer(0, 3, 1), ReleaseChannel.Nightly));
        Assert.Equal("Follows the stable releases", UpdateRow.Line(UpdateState.Idle, ReleaseChannel.Stable));
        Assert.Equal("Flash is up to date", UpdateRow.Line(new UpdateState(UpdatePhase.UpToDate), ReleaseChannel.Stable));

        var switchToNightly = new ReadyUpdate("0.3.3-nightly.20261215.42", "v0.3.3-nightly.20261215.42", ReleaseChannel.Nightly, new string('a', 64), "", "n.msix", UpdateAssetKind.Msix, IsChannelSwitch: true);
        Assert.Equal(("Switch to Nightly 0.3.3-nightly.20261215.42", UpdateRowAction.Install, true), UpdateRow.Button(new UpdateState(UpdatePhase.Ready, Ready: switchToNightly)));
        Assert.Equal("Switch to Nightly 0.3.3-nightly.20261215.42 is ready to install", new UpdateState(UpdatePhase.Ready, Ready: switchToNightly).Line);

        var switchToStable = new ReadyUpdate("0.3.2", "v0.3.2", ReleaseChannel.Stable, new string('b', 64), "", "s.msix", UpdateAssetKind.Msix, IsChannelSwitch: true);
        Assert.Equal(("Switch to Stable 0.3.2", UpdateRowAction.Install, true), UpdateRow.Button(new UpdateState(UpdatePhase.Ready, Ready: switchToStable)));
        Assert.Equal("Switch to Stable 0.3.2 is ready to install", new UpdateState(UpdatePhase.Ready, Ready: switchToStable).Line);
    }

    [Fact]
    public void SelectedTrackDefaultsToInstalledAndPersistsInStore()
    {
        var store = new MemoryStore();
        Assert.Equal(ReleaseChannel.Stable, ReleaseChannels.SelectedTrack(store, ReleaseChannel.Stable));
        Assert.Equal(ReleaseChannel.Nightly, ReleaseChannels.SelectedTrack(store, ReleaseChannel.Nightly));

        ReleaseChannels.SetSelectedTrack(store, ReleaseChannel.Nightly);
        Assert.Equal("nightly", store.Get(ReleaseChannels.TrackStoreKey));
        Assert.Equal(ReleaseChannel.Nightly, ReleaseChannels.SelectedTrack(store, ReleaseChannel.Stable));

        ReleaseChannels.SetSelectedTrack(store, ReleaseChannel.Stable);
        Assert.Equal("stable", store.Get(ReleaseChannels.TrackStoreKey));
        Assert.Equal(ReleaseChannel.Stable, ReleaseChannels.SelectedTrack(store, ReleaseChannel.Nightly));
    }

    [Fact]
    public async Task SwitchingStableToNightlyStagesLatestDatedNightly()
    {
        const string tag = "v0.3.3-nightly.20261215.42";
        const string name = $"Flash-{tag}-windows-x64.msix";
        var rig = Make(ReleaseChannel.Stable, running: new PackageIdentity("FlashLauncher.Flash", Publisher, new Version(0, 3, 2, 0), "x64"));
        var file = Msix(version: "0.3.3.0", file: "switch-nightly.msix");
        Publish(rig, ReleaseChannel.Nightly, $"[{Json(tag, prerelease: true, msix: name)}]", tag, name, file);

        rig.Service.SetSelectedTrack(ReleaseChannel.Nightly, triggerCheck: false);
        Assert.Equal(ReleaseChannel.Nightly, rig.Service.SelectedTrack);
        Assert.True(rig.Service.IsChannelSwitch);

        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.Ready, rig.Service.State.Phase);
        var ready = Assert.IsType<ReadyUpdate>(rig.Service.State.Ready);
        Assert.Equal(ReleaseChannel.Nightly, ready.Channel);
        Assert.Equal("0.3.3-nightly.20261215.42", ready.Version);
        Assert.True(ready.IsChannelSwitch);
        Assert.Equal("Switch to Nightly 0.3.3-nightly.20261215.42", ready.SwitchLabel);
    }

    [Fact]
    public async Task SwitchingNightlyToStableAllowsCleanDowngradeWhileEnforcingIdentity()
    {
        const string tag = "v0.3.2";
        const string name = "Flash-v0.3.2-windows-x64.msix";
        var runningNightly = new PackageIdentity("FlashLauncher.Flash", Publisher, new Version(0, 3, 3, 0), "x64");
        var rig = Make(ReleaseChannel.Nightly, running: runningNightly, runningTag: "0.3.3-nightly.20261215.42");
        var file = Msix(version: "0.3.2.0", file: "switch-stable.msix");
        Publish(rig, ReleaseChannel.Stable, Json(tag, prerelease: false, msix: name), tag, name, file);

        rig.Service.SetSelectedTrack(ReleaseChannel.Stable, triggerCheck: false);
        Assert.Equal(ReleaseChannel.Stable, rig.Service.SelectedTrack);
        Assert.True(rig.Service.IsChannelSwitch);

        await rig.Service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.Ready, rig.Service.State.Phase);
        var ready = Assert.IsType<ReadyUpdate>(rig.Service.State.Ready);
        Assert.Equal(ReleaseChannel.Stable, ready.Channel);
        Assert.Equal("0.3.2", ready.Version);
        Assert.True(ready.IsChannelSwitch);
        Assert.Equal("Switch to Stable 0.3.2", ready.SwitchLabel);

        // Identity checks still reject mismatched family/publisher/architecture during a channel switch.
        Assert.Equal(
            UpdateText.IdentityMismatch,
            UpdatePackage.CheckIdentity(runningNightly with { Name = "Other.App", Version = new Version(0, 3, 2, 0) }, runningNightly, ReleaseChannel.Stable, allowChannelSwitch: true));
        Assert.Equal(
            UpdateText.IdentityMismatch,
            UpdatePackage.CheckIdentity(runningNightly with { Publisher = "CN=Other", Version = new Version(0, 3, 2, 0) }, runningNightly, ReleaseChannel.Stable, allowChannelSwitch: true));
        Assert.Equal(
            UpdateText.IdentityMismatch,
            UpdatePackage.CheckIdentity(runningNightly with { Architecture = "arm64", Version = new Version(0, 3, 2, 0) }, runningNightly, ReleaseChannel.Stable, allowChannelSwitch: true));
    }

    [Fact]
    public async Task StoreManagedBuildsDisableSelfUpdaterAndTrackSwitching()
    {
        Assert.True(UpdateRow.ShowsSelfUpdater(isStoreManaged: false));
        Assert.True(UpdateRow.ShowsTrackSelector(isStoreManaged: false));
        Assert.False(UpdateRow.ShowsSelfUpdater(isStoreManaged: true));
        Assert.False(UpdateRow.ShowsTrackSelector(isStoreManaged: true));

        var store = new MemoryStore();
        var timers = new FakeTimers();
        var transport = new FakeTransport();
        var env = new UpdateEnvironment(ReleaseChannel.Stable, _running, RequireSignature: true, _scratch.Path, IsStoreManaged: true);
        var service = new UpdateService(env, transport, new FakeTrust(), new FakeInstaller(), store, timers);

        Assert.True(service.IsStoreManaged);
        Assert.False(service.CanSwitchTrack);

        service.Start();
        Assert.False(service.IsScheduled);

        service.SetSelectedTrack(ReleaseChannel.Nightly, triggerCheck: true);
        Assert.Equal(ReleaseChannel.Stable, service.SelectedTrack);
        Assert.Null(store.Get(ReleaseChannels.TrackStoreKey));

        await service.CheckAsync(userInitiated: true);
        Assert.Equal(UpdatePhase.Idle, service.State.Phase);
        Assert.Empty(transport.Gets);
        Assert.Empty(transport.Downloads);
    }

    [Fact]
    public void TheLauncherNoticeIsTheQuietestStatusLine()
    {
        var model = new Flash.Kit.App.AppModel();
        Assert.Null(model.Current);
        model.UpdateNotice = "Update ready: v0.3.2. Install it from Settings, General";
        Assert.Equal(new Flash.Kit.App.StatusLine(model.UpdateNotice, Flash.Kit.App.StatusTone.Secondary), model.Current);
        model.Catalog = Flash.Kit.Apps.CatalogStatus.NoApps;
        Assert.Equal("No apps were found", model.Current!.Text);
        model.Catalog = Flash.Kit.Apps.CatalogStatus.Ok;
        model.ActionError = "That link could not be opened";
        Assert.Equal("That link could not be opened", model.Current!.Text);
    }

    [Fact]
    public async Task FallbackSchemaVersionAndBeforeInstallHookOutcomes()
    {
        Assert.Equal(30u, UpdateService.FallbackSchemaVersion("0.3.3"));
        Assert.Equal(30u, UpdateService.FallbackSchemaVersion("0.3.4"));
        Assert.Equal(30u, UpdateService.FallbackSchemaVersion("0.3.2"));
        Assert.Null(UpdateService.FallbackSchemaVersion("0.3.4-nightly.20261218.33"));
        Assert.Null(UpdateService.FallbackSchemaVersion("0.3.5"));
        Assert.Null(UpdateService.FallbackSchemaVersion("0.4.0"));

        const string name = "Flash-v0.3.2-windows-x64.msix";
        var pkg = Msix(file: "before-install.msix");

        var cancelled = Make();
        Publish(cancelled, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, pkg);
        await cancelled.Service.CheckAsync(userInitiated: true);
        Assert.Equal(30u, cancelled.Service.State.Ready!.TargetSchemaVersion);
        cancelled.Service.BeforeInstallAsync = _ => Task.FromResult(BeforeInstallOutcome.Cancelled);
        await cancelled.Service.InstallAsync();
        Assert.Equal(UpdatePhase.Ready, cancelled.Service.State.Phase);
        Assert.Empty(cancelled.Installer.Installed);

        var failed = Make();
        Publish(failed, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, pkg);
        await failed.Service.CheckAsync(userInitiated: true);
        failed.Service.BeforeInstallAsync = _ => Task.FromResult(BeforeInstallOutcome.Failed("Downgrade blocked"));
        await failed.Service.InstallAsync();
        Assert.Equal(UpdatePhase.Failed, failed.Service.State.Phase);
        Assert.Equal("Downgrade blocked", failed.Service.State.Error);
        Assert.Empty(failed.Installer.Installed);

        var proceeded = Make();
        Publish(proceeded, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, pkg);
        await proceeded.Service.CheckAsync(userInitiated: true);
        proceeded.Service.BeforeInstallAsync = _ => Task.FromResult(BeforeInstallOutcome.Proceed);
        await proceeded.Service.InstallAsync();
        Assert.Equal(UpdatePhase.Installing, proceeded.Service.State.Phase);
        Assert.Single(proceeded.Installer.Installed);

        var errResult = new Flash.Kit.App.CoreStartResult(null, "too new", Flash.Core.FlashErrorKind.DatabaseTooNew);
        Assert.Equal(Flash.Core.FlashErrorKind.DatabaseTooNew, errResult.ErrorKind);

        var reentrant = Make();
        Publish(reentrant, ReleaseChannel.Stable, Json("v0.3.2", msix: name), "v0.3.2", name, pkg);
        await reentrant.Service.CheckAsync(userInitiated: true);
        var gate = new TaskCompletionSource<BeforeInstallOutcome>(TaskCreationOptions.RunContinuationsAsynchronously);
        var beforeCalls = 0;
        reentrant.Service.BeforeInstallAsync = _ =>
        {
            beforeCalls++;
            return gate.Task;
        };
        var first = reentrant.Service.InstallAsync();
        var second = reentrant.Service.InstallAsync();
        gate.SetResult(BeforeInstallOutcome.Proceed);
        await Task.WhenAll(first, second);
        Assert.Equal(1, beforeCalls);
        Assert.Single(reentrant.Installer.Installed);
    }
}

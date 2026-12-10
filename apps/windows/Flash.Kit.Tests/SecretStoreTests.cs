using System.Security.Cryptography;
using System.Text;
using Flash.Core;
using Flash.Kit.App;
using Flash.Kit.Secrets;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>Credentials in a map that refuse the calls a test names, with the Win32 error it names.</summary>
internal sealed class FaultyCredentials : ICredentialApi
{
    public MemoryCredentialApi Held { get; } = new();

    public Func<string, bool> FailWrite { get; set; } = _ => false;

    public Func<string, bool> FailRead { get; set; } = _ => false;

    public Func<string, bool> FailDelete { get; set; } = _ => false;

    public int Error { get; set; } = 1783;

    public StoredCredential? Read(string target) =>
        FailRead(target) ? throw CredentialErrors.From(Error) : Held.Read(target);

    public void Write(string target, ReadOnlySpan<byte> blob, ReadOnlySpan<byte> tag)
    {
        if (FailWrite(target))
        {
            throw CredentialErrors.From(Error);
        }
        Held.Write(target, blob, tag);
    }

    public void Delete(string target)
    {
        if (FailDelete(target))
        {
            throw CredentialErrors.From(Error);
        }
        Held.Delete(target);
    }

    public IReadOnlyList<string> Enumerate(string prefix) => Held.Enumerate(prefix);
}

public sealed class SecretStoreTests
{
    private const string Root = "flashlauncher.flash.tests/";

    private static byte[] Value(int length, byte seed = 7)
    {
        var bytes = new byte[length];
        for (var i = 0; i < length; i++)
        {
            bytes[i] = (byte)(seed + (i * 31));
        }
        return bytes;
    }

    [Theory]
    [InlineData(0, 1)]
    [InlineData(1, 1)]
    [InlineData(2560, 1)]
    [InlineData(2561, 2)]
    [InlineData(10 * 1024 + 3, 5)]
    public void ValueRoundTripsInAsFewCredentialsAsItNeeds(int length, int credentials)
    {
        var api = new FaultyCredentials();
        var store = new CredentialSecretStore(api, Root);
        var value = Value(length);

        store.Write("oauth-grant demo#2", value);

        Assert.Equal(value, store.Read("oauth-grant demo#2"));
        Assert.Equal(credentials, api.Held.Targets.Count);
    }

    [Fact]
    public void ShrinkingAValueDeletesItsSurplusChunks()
    {
        var api = new FaultyCredentials();
        var store = new CredentialSecretStore(api, Root);

        store.Write("key", Value(10 * 1024));
        Assert.Equal(4, api.Held.Targets.Count);
        store.Write("key", Value(3000, 9));
        Assert.Equal(Value(3000, 9), store.Read("key"));
        Assert.Equal(2, api.Held.Targets.Count);
        store.Write("key", Value(100, 11));
        Assert.Equal(Value(100, 11), store.Read("key"));
        Assert.Single(api.Held.Targets);
    }

    [Fact]
    public void RewritingAChunkedValueLeavesOnlyTheNewChunks()
    {
        var api = new FaultyCredentials();
        var store = new CredentialSecretStore(api, Root);

        store.Write("key", Value(6000, 1));
        store.Write("key", Value(6000, 2));

        Assert.Equal(Value(6000, 2), store.Read("key"));
        Assert.Equal(3, api.Held.Targets.Count);
    }

    [Fact]
    public void AFailedChunkWriteKeepsTheOldValueAndLeavesNoNewChunk()
    {
        var api = new FaultyCredentials();
        var store = new CredentialSecretStore(api, Root);
        store.Write("key", Value(3000, 1));
        var before = api.Held.Targets.Order(StringComparer.Ordinal).ToList();
        api.FailWrite = target => target.EndsWith("/2.2", StringComparison.Ordinal);

        var e = Assert.Throws<HostServicesException>(() => store.Write("key", Value(6000, 2)));

        Assert.Equal(HostStatus.Failed, e.Status);
        Assert.Equal(1783, e.OsStatus);
        Assert.Equal(before, api.Held.Targets.Order(StringComparer.Ordinal).ToList());
        Assert.Equal(Value(3000, 1), store.Read("key"));
    }

    [Fact]
    public void AFailedHeaderWriteKeepsTheOldValueAndLeavesNoNewChunk()
    {
        var api = new FaultyCredentials();
        var store = new CredentialSecretStore(api, Root);
        store.Write("key", Value(10, 1));
        api.FailWrite = target => target == Root + "key";

        _ = Assert.Throws<HostServicesException>(() => store.Write("key", Value(6000, 2)));

        Assert.Single(api.Held.Targets);
        Assert.Equal(Value(10, 1), store.Read("key"));
    }

    [Fact]
    public void AMissingKeyReadsAsNothing()
    {
        var store = new CredentialSecretStore(new FaultyCredentials(), Root);

        Assert.Null(store.Read("never written"));
    }

    [Fact]
    public void DeleteRemovesEveryChunkAndCanRepeat()
    {
        var api = new FaultyCredentials();
        var store = new CredentialSecretStore(api, Root);
        store.Write("key", Value(10 * 1024));

        store.Delete("key");
        store.Delete("key");
        store.Delete("never written");

        Assert.Empty(api.Held.Targets);
        Assert.Null(store.Read("key"));
    }

    [Fact]
    public void AChunkMissingUnderItsHeaderIsAFailureNotAShorterValue()
    {
        var api = new FaultyCredentials();
        var store = new CredentialSecretStore(api, Root);
        store.Write("key", Value(6000));
        api.Held.Delete(api.Held.Targets.Single(t => t.EndsWith("/1.2", StringComparison.Ordinal)));

        var e = Assert.Throws<HostServicesException>(() => store.Read("key"));

        Assert.Equal(HostStatus.Failed, e.Status);
        Assert.Equal(13, e.OsStatus);
    }

    [Fact]
    public void KeysThatDifferOnlyInCaseStaySeparate()
    {
        var store = new CredentialSecretStore(new FaultyCredentials(), Root);

        store.Write("Session", [1]);
        store.Write("session", [2]);

        Assert.Equal(new byte[] { 1 }, store.Read("Session"));
        Assert.Equal(new byte[] { 2 }, store.Read("session"));
    }

    [Fact]
    public void ATargetNameHoldsOnlyCharactersThatCompareTheSameInAnyCase()
    {
        var name = CredentialSecretStore.Encode("demo/a#API Key:é*");

        Assert.Equal("demo%2fa%23%41%50%49%20%4bey%3a%c3%a9%2a", name);
    }

    [Theory]
    [InlineData(5, HostStatus.Denied)]
    [InlineData(1312, HostStatus.Denied)]
    [InlineData(1783, HostStatus.Failed)]
    public void Win32ErrorsMapToHostStatuses(int error, HostStatus status)
    {
        var api = new FaultyCredentials { Error = error, FailDelete = _ => true };
        var store = new CredentialSecretStore(api, Root);

        var e = Assert.Throws<HostServicesException>(() => store.Delete("key"));

        Assert.Equal(status, e.Status);
        Assert.Equal(error, e.OsStatus);
    }

    [Fact]
    public void TheCoreReadsWhatItWroteAndAlwaysGoesDirect()
    {
        var vault = SecretVault.InMemory();

        vault.Host.WriteSecret("cloud session", Encoding.UTF8.GetBytes("token"));
        vault.Host.DeleteSecret("missing");

        Assert.Equal("token", Encoding.UTF8.GetString(vault.Host.ReadSecret("cloud session")!));
        Assert.Null(vault.Host.ReadSecret("missing"));
        Assert.Equal("", vault.Host.ReadProxySettings());
    }

    [Fact]
    public void RealCredentialManagerRoundTripsAChunkedValueAndDeletesIt()
    {
        var root = $"flashlauncher.flash.test-{Guid.NewGuid():n}/";
        var api = new WindowsCredentialApi();
        var store = new CredentialSecretStore(api, root);
        var value = RandomNumberGenerator.GetBytes(6000);
        try
        {
            store.Write("Plugin#Key", value);
            Assert.Equal(value, store.Read("Plugin#Key"));
            Assert.Equal(3, api.Enumerate(root).Count);

            store.Write("Plugin#Key", []);
            Assert.Empty(store.Read("Plugin#Key")!);
            Assert.Single(api.Enumerate(root));

            store.Delete("Plugin#Key");
            store.Delete("Plugin#Key");
            Assert.Null(store.Read("Plugin#Key"));
            Assert.Empty(api.Enumerate(root));
        }
        finally
        {
            foreach (var target in api.Enumerate(root))
            {
                api.Delete(target);
            }
        }
    }
}

public sealed class PluginSecretsTests
{
    private static PluginSetting Setting(string key, PluginSettingKind kind) =>
        new(kind, false, false, false, false, false, key, key, "", "", "", "", []);

    private static (SettingsCore Core, PluginSecrets Secrets, FaultyCredentials Api) Make()
    {
        var api = new FaultyCredentials();
        var vault = new SecretVault(api, SecretVault.Root);
        var core = new SettingsCore();
        core.DeclaredSettings["demo/a"] =
        [
            Setting("token", PluginSettingKind.Secret),
            Setting("region", PluginSettingKind.Text),
            Setting("other", PluginSettingKind.Secret),
        ];
        return (core, vault.Plugins, api);
    }

    [Fact]
    public void SecretsWantedIsAnsweredFromTheStoreWithAnEmptyValueForAMissingOne()
    {
        var (core, secrets, _) = Make();
        secrets.Save(core, "demo/a", "token", "s3cret");
        core.Provided.Clear();

        secrets.Answer(core, "demo/a");

        Assert.Equal(new[] { ("demo/a", "token", "s3cret"), ("demo/a", "other", "") }, core.Provided);
    }

    [Fact]
    public void AnAnswerTheStoreCannotReadStillReachesTheCoreEmpty()
    {
        var (core, secrets, api) = Make();
        secrets.Save(core, "demo/a", "token", "s3cret");
        core.Provided.Clear();
        api.FailRead = _ => true;

        secrets.Answer(core, "demo/a");

        Assert.Equal(new[] { ("demo/a", "token", ""), ("demo/a", "other", "") }, core.Provided);
    }

    [Fact]
    public void AWantedEventBeforeTheCoreIsKnownIsAnsweredOnceItIs()
    {
        var (core, secrets, _) = Make();
        var answers = new SecretAnswers(secrets);

        answers.Want("demo/a");
        answers.Attach(core);

        Assert.True(SpinWait.SpinUntil(() =>
        {
            lock (core.Provided)
            {
                return core.Provided.Count == 2;
            }
        }, TimeSpan.FromSeconds(10)));
    }

    [Fact]
    public void ForgetDeletesOnlyThatPluginsSecrets()
    {
        var (core, secrets, api) = Make();
        core.DeclaredSettings["demo/ab"] = [Setting("token", PluginSettingKind.Secret)];
        secrets.Save(core, "demo/a", "token", new string('x', 6000));
        secrets.Save(core, "demo/ab", "token", "kept");

        secrets.Forget("demo/a");
        secrets.Forget("demo/a");

        Assert.Null(secrets.Read("demo/a", "token"));
        Assert.Equal("kept", secrets.Read("demo/ab", "token"));
        Assert.Single(api.Held.Targets);
    }

    [Fact]
    public void SavingASecretStoresItBeforeTheCoreHearsOfIt()
    {
        var (core, secrets, _) = Make();
        var model = new PluginsPageModel(core, secrets: secrets);

        Assert.True(model.SaveSetting("demo/a", "token", PluginSettingKind.Secret, "s3cret"));

        Assert.Equal("Setting saved", model.StatusLine);
        Assert.Null(model.ErrorLine);
        Assert.Equal("s3cret", secrets.Read("demo/a", "token"));
        Assert.Equal(new[] { ("demo/a", "token", "s3cret") }, core.Provided);
    }

    [Fact]
    public void AStoreFailureIsNotReportedAsSavedAndNeverReachesTheCore()
    {
        var (core, secrets, api) = Make();
        var model = new PluginsPageModel(core, secrets: secrets);
        Assert.True(model.SaveSetting("demo/a", "token", PluginSettingKind.Secret, "first"));
        core.Provided.Clear();
        api.FailWrite = _ => true;

        Assert.False(model.SaveSetting("demo/a", "token", PluginSettingKind.Secret, "second"));

        Assert.Null(model.StatusLine);
        Assert.Equal(PluginsPageModel.SecretStoreText, model.ErrorLine);
        Assert.Empty(core.Provided);
        Assert.Equal("first", secrets.Read("demo/a", "token"));
    }

    [Fact]
    public void ACoreRefusalAfterAnEarlierSaveDoesNotLeaveSettingSavedShowing()
    {
        var (core, secrets, _) = Make();
        var model = new PluginsPageModel(core, secrets: secrets);
        Assert.True(model.SaveSetting("demo/a", "token", PluginSettingKind.Secret, "first"));
        core.Fail = new FlashException(FlashErrorKind.InvalidArgument, "secret", "");

        Assert.False(model.SaveSetting("demo/a", "token", PluginSettingKind.Secret, "second"));

        Assert.Null(model.StatusLine);
        Assert.NotNull(model.ErrorLine);
    }

    [Fact]
    public void WithoutAStoreASecretIsNeverReportedAsSaved()
    {
        var core = new SettingsCore();
        var model = new PluginsPageModel(core);

        Assert.False(model.SaveSetting("demo/a", "token", PluginSettingKind.Secret, "s3cret"));

        Assert.Null(model.StatusLine);
        Assert.Equal(PluginsPageModel.SecretStoreText, model.ErrorLine);
        Assert.Empty(core.Provided);
    }

    [Fact]
    public void RemovingAPluginDeletesItsSecrets()
    {
        var (core, secrets, api) = Make();
        secrets.Save(core, "demo/a", "token", "s3cret");
        var model = new PluginsPageModel(core, secrets: secrets);

        Assert.True(model.RemovePlugin("demo/a"));

        Assert.Equal("Plugin removed", model.StatusLine);
        Assert.Null(model.ErrorLine);
        Assert.Empty(api.Held.Targets);
    }

    [Fact]
    public void ARemovalThatKeepsTheSecretsSaysSo()
    {
        var (core, secrets, api) = Make();
        secrets.Save(core, "demo/a", "token", "s3cret");
        var model = new PluginsPageModel(core, secrets: secrets);
        api.FailDelete = _ => true;

        Assert.True(model.RemovePlugin("demo/a"));

        Assert.Equal(PluginsPageModel.SecretsKeptText, model.ErrorLine);
        Assert.Single(api.Held.Targets);
    }

    [Fact]
    public void TheRealCoreTakesASavedSecretAndRemovalForgetsIt()
    {
        using var data = new Scratch("plugin-secrets-data");
        using var source = new Scratch("plugin-secrets-src");
        File.WriteAllText(Path.Combine(source.Path, "main.mjs"), "export default {};\n");
        File.WriteAllText(
            Path.Combine(source.Path, "plugin.json"),
            """
            {
              "api": "1.0",
              "id": "acme/secret-win",
              "name": "Secret Windows",
              "version": "1.0.0",
              "author": "Acme",
              "description": "Test plugin with a secret setting",
              "keyword": "sw",
              "runtime": "node",
              "main": "main.mjs",
              "settings": [
                { "key": "token", "title": "Token", "type": "secret", "required": true }
              ]
            }
            """);
        var api = new FaultyCredentials();
        var vault = new SecretVault(api, SecretVault.Root);
        var started = CoreStart.Open(data.Path, _ => { }, null, vault);
        using var core = started.Core!;
        var model = new PluginsPageModel(new CoreClient(core), secrets: vault.Plugins);
        Assert.True(model.ReviewFolder(source.Path));
        Assert.True(model.ApproveReviewed());

        Assert.True(model.SaveSetting("acme/secret-win", "token", PluginSettingKind.Secret, "s3cret"));

        Assert.True(Assert.Single(model.SelectedSettings, s => s.Key == "token").IsSecretProvided);
        Assert.Equal("s3cret", vault.Plugins.Read("acme/secret-win", "token"));

        Assert.True(model.RemovePlugin("acme/secret-win"));

        Assert.Empty(api.Held.Targets);
    }

}

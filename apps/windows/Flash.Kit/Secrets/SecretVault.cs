using System.Security.Cryptography;
using System.Text;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Secrets;

/// <summary>Where Flash keeps secrets: the core's own (session, tokens, keys) and the plugins' secret settings.</summary>
public sealed class SecretVault
{
    /// <summary>The one target prefix of every credential Flash writes.</summary>
    public const string Root = "flashlauncher.flash/";

    internal SecretVault(ICredentialApi api, string root)
    {
        Host = new CredentialHostServices(new CredentialSecretStore(api, root + "core/"));
        Plugins = new PluginSecrets(new CredentialSecretStore(api, root + "plugin/"));
    }

    /// <summary>The secret store and proxy callbacks the core calls.</summary>
    public ICoreHostServices Host { get; }

    /// <summary>The plugins' secret settings.</summary>
    public PluginSecrets Plugins { get; }

    /// <summary>The vault in Windows Credential Manager.</summary>
    public static SecretVault Windows() => new(new WindowsCredentialApi(), Root);

    /// <summary>A vault that lives as long as the process, for test runs that must leave the user's vault alone.</summary>
    public static SecretVault InMemory() => new(new MemoryCredentialApi(), Root);
}

/// <summary>The core's secret store in Credential Manager.</summary>
internal sealed class CredentialHostServices(CredentialSecretStore store) : ICoreHostServices
{
    /// <inheritdoc />
    public byte[]? ReadSecret(string key) => store.Read(key);

    /// <inheritdoc />
    public void WriteSecret(string key, ReadOnlySpan<byte> value) => store.Write(key, value);

    /// <inheritdoc />
    public void DeleteSecret(string key) => store.Delete(key);

    /// <summary>
    /// Always the direct form: Windows has no reader for the system proxy yet, and the core takes an
    /// empty text as "no proxy" rather than as an error.
    /// </summary>
    public string ReadProxySettings() => "";
}

/// <summary>
/// The plugins' secret settings, one value per plugin id and setting key, kept across restarts and handed
/// to the core whenever a plugin that declares them starts.
/// </summary>
public sealed class PluginSecrets
{
    private readonly CredentialSecretStore _store;

    // An answer reads the store and then hands the value over; a save landing in between would be
    // overwritten in the core by the value it replaced.
    private readonly Lock _gate = new();

    internal PluginSecrets(CredentialSecretStore store) => _store = store;

    /// <summary>The stored value, or null when there is none.</summary>
    /// <exception cref="HostServicesException">Credential Manager refused or failed.</exception>
    public string? Read(string pluginId, string key)
    {
        var bytes = _store.Read(Key(pluginId, key));
        if (bytes is null)
        {
            return null;
        }
        try
        {
            return Encoding.UTF8.GetString(bytes);
        }
        finally
        {
            CryptographicOperations.ZeroMemory(bytes);
        }
    }

    /// <summary>
    /// Stores <paramref name="value"/> (an empty one deletes it) and only then hands it to the core, so a
    /// setting that reads as saved survives a restart.
    /// </summary>
    /// <exception cref="HostServicesException">Credential Manager refused or failed; the core was not told.</exception>
    /// <exception cref="FlashException">The core refused the value after it was stored.</exception>
    public void Save(ICoreClient core, string pluginId, string key, string value)
    {
        lock (_gate)
        {
            if (value.Length == 0)
            {
                _store.Delete(Key(pluginId, key));
            }
            else
            {
                var bytes = Encoding.UTF8.GetBytes(value);
                try
                {
                    _store.Write(Key(pluginId, key), bytes);
                }
                finally
                {
                    CryptographicOperations.ZeroMemory(bytes);
                }
            }
            core.ProvidePluginSecret(pluginId, key, value);
        }
    }

    /// <summary>
    /// Hands every secret setting <paramref name="pluginId"/> declares to the core, an empty one when
    /// nothing is stored or the store cannot be read, so the plugin is never left without an answer.
    /// </summary>
    public void Answer(ICoreClient core, string pluginId)
    {
        lock (_gate)
        {
            IReadOnlyList<PluginSetting> settings;
            try
            {
                settings = core.PluginSettings(pluginId);
            }
            catch (Exception e) when (e is FlashException or ObjectDisposedException)
            {
                AppLog.Warn($"plugin secrets not answered: {e.GetType().Name}");
                return;
            }
            var failed = 0;
            foreach (var setting in settings)
            {
                if (setting.Kind != PluginSettingKind.Secret)
                {
                    continue;
                }
                string value;
                try
                {
                    value = Read(pluginId, setting.Key) ?? "";
                }
                catch (HostServicesException)
                {
                    failed++;
                    value = "";
                }
                try
                {
                    core.ProvidePluginSecret(pluginId, setting.Key, value);
                }
                catch (Exception e) when (e is FlashException or ObjectDisposedException)
                {
                    failed++;
                }
            }
            if (failed > 0)
            {
                AppLog.Warn($"plugin secrets not answered count={failed}");
            }
        }
    }

    /// <summary>Deletes every secret of <paramref name="pluginId"/>; only an explicit removal calls it.</summary>
    /// <exception cref="HostServicesException">Credential Manager refused or failed.</exception>
    public void Forget(string pluginId)
    {
        lock (_gate)
        {
            _store.DeleteAll(pluginId + KeySeparator);
        }
    }

    // The Mac app's account form, so both apps name one secret the same way; plugin ids never hold '#'.
    private const string KeySeparator = "#";

    private static string Key(string pluginId, string key) => pluginId + KeySeparator + key;
}

/// <summary>
/// Answers the core's secrets-wanted events on the thread pool. An event that arrives before the core is
/// known waits for it instead of being dropped, because the plugin waits for that answer to start.
/// </summary>
internal sealed class SecretAnswers(PluginSecrets secrets)
{
    private readonly Lock _gate = new();
    private readonly List<string> _waiting = [];
    private ICoreClient? _core;

    /// <summary>Answers for <paramref name="pluginId"/> now, or once the core is attached.</summary>
    public void Want(string pluginId)
    {
        ICoreClient? core;
        lock (_gate)
        {
            core = _core;
            if (core is null)
            {
                _waiting.Add(pluginId);
                return;
            }
        }
        Queue(core, pluginId);
    }

    /// <summary>Sets the core and answers everything that waited for it.</summary>
    public void Attach(ICoreClient core)
    {
        string[] waiting;
        lock (_gate)
        {
            _core = core;
            waiting = [.. _waiting];
            _waiting.Clear();
        }
        foreach (var pluginId in waiting)
        {
            Queue(core, pluginId);
        }
    }

    // Off the UI thread: Credential Manager reads and the core's settings call may block.
    private void Queue(ICoreClient core, string pluginId) =>
        ThreadPool.QueueUserWorkItem(_ =>
        {
            try
            {
                secrets.Answer(core, pluginId);
            }
            catch (Exception e)
            {
                // An exception on a pool thread ends the process; a missed answer only leaves one plugin
                // asking for setup.
                AppLog.Error($"plugin secrets answer failed type={e.GetType().Name}");
            }
        });
}

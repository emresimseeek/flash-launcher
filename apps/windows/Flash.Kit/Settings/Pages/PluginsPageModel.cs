using System.Text;
using Flash.Core;
using Flash.Kit.Plugins;
using Flash.Kit.Secrets;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Headless model for the Settings -> Plugins page: installed plugin list, enable/disable,
/// dynamic manifest settings (text, number, toggle, choice, secret), trust/permission review,
/// and removal.
/// </summary>
public sealed partial class PluginsPageModel(
    ICoreClient core,
    Action<Uri>? openUrl = null,
    Action<string>? copyTransient = null,
    PluginSecrets? secrets = null,
    SettingsServices? services = null) : PageModel(core), ISettingsTargetPage
{
    /// <summary>The secrets-store error line.</summary>
    public const string SecretStoreText = "Windows Credential Manager could not store this secret.";

    /// <summary>The line after a removal that left the plugin's secrets behind.</summary>
    public const string SecretsKeptText = "Plugin removed, but Windows Credential Manager kept its secrets.";

    // Hotkey checks and titles; a model built without the app's services checks the core's claims only.
    private readonly SettingsServices _services = services ?? new SettingsServices();

    /// <summary>OAuth sign-in model synced to <see cref="SelectedPlugin"/>.</summary>
    public PluginOAuthModel OAuth { get; } = new(core, openUrl, copyTransient);
    /// <summary>Focuses a specific plugin when opened from a launcher action.</summary>
    public void Focus(SettingsTarget target)
    {
        if (!string.IsNullOrWhiteSpace(target.ItemKey))
        {
            SelectPlugin(target.ItemKey);
        }
    }
    /// <summary>All installed plugins in core order.</summary>
    public IReadOnlyList<InstalledPlugin> Plugins { get; private set; } = [];

    /// <summary>Currently selected plugin id, or null when none is selected.</summary>
    public string? SelectedPluginId { get; private set; }

    /// <summary>The currently selected installed plugin, or null.</summary>
    public InstalledPlugin? SelectedPlugin =>
        SelectedPluginId is null
            ? null
            : Plugins.FirstOrDefault(p => string.Equals(p.Id, SelectedPluginId, StringComparison.Ordinal));

    /// <summary>Declared settings for <see cref="SelectedPlugin"/> in manifest order.</summary>
    public IReadOnlyList<PluginSetting> SelectedSettings { get; private set; } = [];

    /// <summary>Compiled help document runs for <see cref="SelectedPlugin"/>.</summary>
    public IReadOnlyList<DocRun> SelectedHelp { get; private set; } = [];

    /// <summary>Folder path currently under trust/permission review, or null.</summary>
    public string? ReviewFolderPath { get; private set; }

    /// <summary>Trust review rows returned by <see cref="ICoreClient.ReviewPlugin"/>.</summary>
    public IReadOnlyList<PluginReviewItem> ReviewItems { get; private set; } = [];

    /// <summary>Tree hash extracted from <see cref="ReviewItems"/> (<see cref="ReviewPart.Hash"/>).</summary>
    public string ReviewHash { get; private set; } = "";

    /// <summary>Confirm button label extracted from <see cref="ReviewItems"/> (<see cref="ReviewPart.Confirm"/>).</summary>
    public string ReviewConfirmLabel { get; private set; } = "Approve and Install";

    /// <summary>Whether a plugin folder review sheet is currently active.</summary>
    public bool IsReviewOpen => ReviewFolderPath is not null && ReviewItems.Count > 0;

    /// <summary>General status message for the page (e.g. saved, installed, removed).</summary>
    public string? StatusLine { get; private set; }

    /// <summary>Last error line for the page.</summary>
    public string? ErrorLine { get; private set; }

    /// <inheritdoc />
    public override void Reload()
    {
        try
        {
            Plugins = Core.Plugins();
            List.SetPlugins(Plugins);
            IsDeveloperMode = Read("core.developer_mode") is { } mode && Toml.Bool(mode) == true;
            ErrorLine = null;
            if (SelectedPluginId is null && Plugins.Count > 0)
            {
                SelectedPluginId = Plugins[0].Id;
            }
            else if (SelectedPluginId is not null
                && !Plugins.Any(p => string.Equals(p.Id, SelectedPluginId, StringComparison.Ordinal)))
            {
                SelectedPluginId = Plugins.Count > 0 ? Plugins[0].Id : null;
            }
            LoadSelectedDetails();
        }
        catch (FlashException e)
        {
            ErrorLine = SettingErrors.Text(e);
            Plugins = [];
            List.SetPlugins(Plugins);
            SelectedSettings = [];
            SelectedHelp = [];
            Entries = [];
        }
        RaiseChanged();
    }

    /// <summary>Selects a plugin by id and loads its manifest settings and help text.</summary>
    public void SelectPlugin(string? pluginId)
    {
        SelectedPluginId = string.IsNullOrWhiteSpace(pluginId) ? null : pluginId;
        StatusLine = null;
        ErrorLine = null;
        LoadSelectedDetails();
        RaiseChanged();
    }

    /// <summary>Enables or disables an installed plugin.</summary>
    public bool SetEnabled(string pluginId, bool enabled)
    {
        try
        {
            Core.SetPluginEnabled(pluginId, enabled);
            StatusLine = enabled ? "Plugin enabled" : "Plugin disabled";
            ErrorLine = null;
            Reload();
            return true;
        }
        catch (FlashException e)
        {
            ErrorLine = SettingErrors.Text(e);
            RaiseChanged();
            return false;
        }
    }

    /// <summary>Saves one declared setting for <paramref name="pluginId"/>.</summary>
    public bool SaveSetting(string pluginId, string key, PluginSettingKind kind, string rawValue)
    {
        try
        {
            if (kind == PluginSettingKind.Secret)
            {
                // Without a store the core would hold the value only until it quits, so "saved" would
                // be untrue after a restart.
                if (secrets is null)
                {
                    return SaveFailed(SecretStoreText);
                }
                secrets.Save(Core, pluginId, key, rawValue);
            }
            else
            {
                var encoded = EncodeTomlFragment(kind, rawValue);
                Core.SetPluginSetting(pluginId, key, encoded);
            }
            StatusLine = "Setting saved";
            ErrorLine = null;
            Reload();
            return true;
        }
        catch (FlashException e)
        {
            return SaveFailed(SettingErrors.Text(e));
        }
        catch (HostServicesException e)
        {
            AppLog.Warn($"plugin secret not stored status={e.Status} os={e.OsStatus}");
            return SaveFailed(SecretStoreText);
        }
    }

    // An earlier save's "Setting saved" must not stand beside this failure.
    private bool SaveFailed(string line)
    {
        StatusLine = null;
        ErrorLine = line;
        RaiseChanged();
        return false;
    }

    /// <summary>Removes an installed plugin.</summary>
    public bool RemovePlugin(string pluginId)
    {
        try
        {
            Core.RemovePlugin(pluginId);
            ForgetFetchOf(pluginId);
            if (string.Equals(SelectedPluginId, pluginId, StringComparison.Ordinal))
            {
                SelectedPluginId = null;
            }
            StatusLine = "Plugin removed";
            ErrorLine = null;
            var secretsKept = !ForgetSecrets(pluginId);
            Reload();
            if (secretsKept)
            {
                ErrorLine = SecretsKeptText;
                RaiseChanged();
            }
            return true;
        }
        catch (FlashException e)
        {
            ErrorLine = SettingErrors.Text(e);
            RaiseChanged();
            return false;
        }
    }

    // Only an explicit removal deletes a plugin's secrets: a plugin missing from a list for a moment
    // (still arriving, broken, too new) must not lose them.
    private bool ForgetSecrets(string pluginId)
    {
        try
        {
            secrets?.Forget(pluginId);
            return true;
        }
        catch (HostServicesException e)
        {
            AppLog.Warn($"plugin secrets not deleted status={e.Status} os={e.OsStatus}");
            return false;
        }
    }

    /// <summary>Inspects <paramref name="folder"/> and opens the trust and permission review state.</summary>
    public bool ReviewFolder(string folder)
    {
        if (string.IsNullOrWhiteSpace(folder))
        {
            return false;
        }
        try
        {
            var items = Core.ReviewPlugin(folder);
            ReviewFolderPath = folder;
            ReviewItems = items;
            ReviewHash = items.FirstOrDefault(i => i.Part == ReviewPart.Hash)?.Text ?? "";
            var confirm = items.FirstOrDefault(i => i.Part == ReviewPart.Confirm)?.Text;
            ReviewConfirmLabel = string.IsNullOrWhiteSpace(confirm) ? "Approve and Install" : confirm;
            StatusLine = null;
            ErrorLine = null;
            RaiseChanged();
            return true;
        }
        catch (FlashException e)
        {
            ErrorLine = SettingErrors.Text(e);
            RaiseChanged();
            return false;
        }
    }

    /// <summary>Approves and installs or updates the folder currently under review.</summary>
    public bool ApproveReviewed()
    {
        if (!IsReviewOpen || ReviewFolderPath is null || ReviewHash.Length == 0)
        {
            return false;
        }
        var folder = ReviewFolderPath;
        var hash = ReviewHash;
        var reviewedId = ReviewItems.FirstOrDefault(i => i.Part == ReviewPart.Id)?.Text;
        try
        {
            Core.ApprovePlugin(folder, hash);
            ClearReviewState();
            if (!string.IsNullOrWhiteSpace(reviewedId))
            {
                SelectedPluginId = reviewedId;
            }
            StatusLine = "Plugin approved";
            ErrorLine = null;
            Reload();
            return true;
        }
        catch (FlashException e)
        {
            ErrorLine = SettingErrors.Text(e);
            RaiseChanged();
            return false;
        }
    }

    /// <summary>Dismisses the active trust/permission review without approving.</summary>
    public void CancelReview()
    {
        ClearReviewState();
        RaiseChanged();
    }

    /// <summary>Human-readable status badge text for a <see cref="PluginState"/>.</summary>
    public static string StateLabel(PluginState state) => state switch
    {
        PluginState.Ready => "Ready",
        PluginState.Off => "Disabled",
        PluginState.Crashed => "Stopped",
        PluginState.Changed => "Needs review",
        PluginState.Invalid => "Invalid",
        PluginState.NoNode => "Node.js required",
        PluginState.OldNode => "Node.js too old",
        PluginState.NeedsNewerFlash => "Needs newer Flash",
        PluginState.NoBuildForOs => "Not built for Windows",
        PluginState.Duplicate => "Duplicate id",
        PluginState.Loading => "Loading",
        PluginState.Preparing => "Preparing",
        PluginState.NoBox => "Helper unavailable",
        PluginState.NeedsSetup => "Setup needed",
        PluginState.OtherOs => "Other OS",
        PluginState.Downloading => "Downloading",
        PluginState.Revoked => "Revoked",
        PluginState.StartFailed => "Start failed",
        _ => state.ToString(),
    };

    /// <summary>Encodes a UI setting value into the TOML fragment expected by <see cref="ICoreClient.SetPluginSetting"/>.</summary>
    public static string EncodeTomlFragment(PluginSettingKind kind, string rawValue)
    {
        if (rawValue.Length == 0 && kind != PluginSettingKind.Toggle)
        {
            return "";
        }
        return kind switch
        {
            PluginSettingKind.Toggle => string.Equals(rawValue, "true", StringComparison.OrdinalIgnoreCase) ? "true" : "false",
            PluginSettingKind.Number => rawValue.Trim(),
            PluginSettingKind.Text or PluginSettingKind.Choice => EscapeTomlString(rawValue),
            _ => rawValue,
        };
    }

    /// <summary>Decodes a stored TOML fragment from <see cref="PluginSetting.Value"/> into a UI display value.</summary>
    public static string DecodeTomlFragment(PluginSettingKind kind, string storedValue)
    {
        if (storedValue.Length < 2 || kind is not (PluginSettingKind.Text or PluginSettingKind.Choice))
        {
            return storedValue;
        }
        if (storedValue[0] != '"' || storedValue[^1] != '"')
        {
            return storedValue;
        }
        var sb = new StringBuilder(storedValue.Length - 2);
        for (var i = 1; i < storedValue.Length - 1; i++)
        {
            var ch = storedValue[i];
            if (ch == '\\' && i + 1 < storedValue.Length - 1)
            {
                i++;
                _ = sb.Append(storedValue[i] switch
                {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    '"' => '"',
                    '\\' => '\\',
                    var other => other,
                });
            }
            else
            {
                _ = sb.Append(ch);
            }
        }
        return sb.ToString();
    }

    private static string EscapeTomlString(string value)
    {
        var sb = new StringBuilder(value.Length + 2);
        _ = sb.Append('"');
        foreach (var ch in value)
        {
            switch (ch)
            {
                case '\\': _ = sb.Append(@"\\"); break;
                case '"': _ = sb.Append("\\\""); break;
                case '\n': _ = sb.Append(@"\n"); break;
                case '\r': _ = sb.Append(@"\r"); break;
                case '\t': _ = sb.Append(@"\t"); break;
                default:
                    if (ch < 0x20)
                    {
                        _ = sb.Append($"\\u{(int)ch:X4}");
                    }
                    else
                    {
                        _ = sb.Append(ch);
                    }
                    break;
            }
        }
        _ = sb.Append('"');
        return sb.ToString();
    }

    private void ClearReviewState()
    {
        ReviewFolderPath = null;
        ReviewItems = [];
        ReviewHash = "";
        ReviewConfirmLabel = "Approve and Install";
    }

    /// <summary>Refreshes OAuth grant state when an <see cref="OAuthChangedEvent"/> arrives.</summary>
    public void OnOAuthChanged(string pluginId)
    {
        OAuth.HandleOAuthChanged(pluginId);
        RaiseChanged();
    }

    /// <summary>Enables or disables a plugin's tray / menu item.</summary>
    public bool SetMenuBarEnabled(string pluginId, bool enabled)
    {
        try
        {
            Core.SetPluginMenuEnabled(pluginId, enabled);
            StatusLine = enabled ? "Tray menu enabled." : "Tray menu disabled.";
            ErrorLine = null;
            Reload();
            return true;
        }
        catch (FlashException e)
        {
            ErrorLine = SettingErrors.Text(e);
            RaiseChanged();
            return false;
        }
    }

    /// <summary>Creates a new developer plugin from a template id and name.</summary>
    public bool CreatePlugin(string templateId, string name, out FlashAction? action)
    {
        action = null;
        if (string.IsNullOrWhiteSpace(templateId) || string.IsNullOrWhiteSpace(name))
        {
            ErrorLine = "Enter a plugin name to create.";
            RaiseChanged();
            return false;
        }
        try
        {
            action = Core.CreatePlugin(templateId.Trim(), name.Trim());
            StatusLine = $"Created plugin '{name.Trim()}'.";
            ErrorLine = null;
            Reload();
            return true;
        }
        catch (FlashException e)
        {
            ErrorLine = SettingErrors.Text(e);
            RaiseChanged();
            return false;
        }
    }

    private void LoadSelectedDetails()
    {
        if (SelectedPlugin is not { Id.Length: > 0 } plugin)
        {
            SelectedSettings = [];
            SelectedHelp = [];
            Entries = [];
            OAuth.Select("", hasSignIn: false);
            return;
        }
        LoadEntries(plugin.Id);
        OAuth.Select(plugin.Id, plugin.HasSignIn);
        try
        {
            SelectedSettings = Core.PluginSettings(plugin.Id);
        }
        catch (FlashException)
        {
            SelectedSettings = [];
        }
        try
        {
            SelectedHelp = Core.PluginHelp(plugin.Id);
        }
        catch (FlashException)
        {
            SelectedHelp = [];
        }
    }
}

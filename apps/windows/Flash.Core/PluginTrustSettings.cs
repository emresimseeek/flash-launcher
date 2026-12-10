using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>One section or item kind of a plugin trust review sheet; same numbers as <c>FlashReviewPart</c>.</summary>
public enum ReviewPart : uint
{
    /// <summary>Dialog title.</summary>
    Title = 1,
    /// <summary>Plugin or script folder identifier.</summary>
    Id = 2,
    /// <summary>Plugin version.</summary>
    Version = 3,
    /// <summary>Plugin author.</summary>
    Author = 4,
    /// <summary>Plugin description.</summary>
    Description = 5,
    /// <summary>Plugin keyword.</summary>
    Keyword = 6,
    /// <summary>Plugin kind description.</summary>
    Kind = 7,
    /// <summary>Source folder path or git URL and commit.</summary>
    Source = 8,
    /// <summary>File count and size summary.</summary>
    Size = 9,
    /// <summary>Plain-language statement of what this kind of plugin can do.</summary>
    RunsAs = 10,
    /// <summary>One declared network host.</summary>
    Network = 11,
    /// <summary>One declared folder.</summary>
    Folder = 12,
    /// <summary>One declared setting summary.</summary>
    Setting = 13,
    /// <summary>One script command summary.</summary>
    Script = 14,
    /// <summary>Supported OSes summary.</summary>
    Platforms = 15,
    /// <summary>Warning or informational note.</summary>
    Note = 16,
    /// <summary>Folder fingerprint passed back to <see cref="Core.ApprovePlugin"/>.</summary>
    Hash = 17,
    /// <summary>Confirm button label.</summary>
    Confirm = 18,
    /// <summary>Menu-bar / tray item declaration.</summary>
    MenuBar = 19,
    /// <summary>Invoke-time selected text or clipboard input permission.</summary>
    Input = 20,
    /// <summary>OAuth sign-in declaration.</summary>
    SignIn = 21,
    /// <summary>Measured network transfer permission.</summary>
    Measure = 22,
}

/// <summary>One row of a plugin review sheet returned by <see cref="Core.ReviewPlugin"/>.</summary>
public sealed record PluginReviewItem(
    ReviewPart Part,
    bool IsAdded,
    bool IsRemoved,
    bool IsChanged,
    bool IsWarning,
    string Label,
    string Text);

/// <summary>Kind of a declared external plugin setting; same numbers as <c>FlashPluginSettingKind</c>.</summary>
public enum PluginSettingKind : uint
{
    /// <summary>UTF-8 string up to 4 096 bytes.</summary>
    Text = 1,
    /// <summary>Secret string kept in the OS keychain.</summary>
    Secret = 2,
    /// <summary>Finite JSON number.</summary>
    Number = 3,
    /// <summary>Boolean toggle.</summary>
    Toggle = 4,
    /// <summary>String selected from a fixed choice list.</summary>
    Choice = 5,
}

/// <summary>One declared setting of an installed external plugin, in manifest order.</summary>
public sealed record PluginSetting(
    PluginSettingKind Kind,
    bool IsRequired,
    bool IsStored,
    bool IsMissing,
    bool IsStoredInvalid,
    bool IsSecretProvided,
    string Key,
    string Title,
    string Description,
    string Placeholder,
    string Value,
    string DefaultValue,
    IReadOnlyList<string> Choices)
{
    /// <summary>True when a valid stored value or provided secret is active.</summary>
    public bool IsSet => IsStored || IsSecretProvided;
}

/// <summary>One root entry exposed by an installed plugin or script folder.</summary>
public sealed record PluginEntry(string ItemKey, string Title, string Keyword, string Subtitle);

public sealed partial class Core
{
    /// <summary>Inspects <paramref name="folder"/>, hashes its tree, and returns review sheet rows.</summary>
    public unsafe IReadOnlyList<PluginReviewItem> ReviewPlugin(string folder)
    {
        ArgumentNullException.ThrowIfNull(folder);
        var bytes = Encoding.UTF8.GetBytes(folder);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_review(lease.Raw, ptr, (nuint)bytes.Length, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.PluginReview,
            sizeof(FlashPluginReviewRecord),
            static (record, data, textOffset) =>
            {
                var flags = MemoryMarshal.Read<uint>(record[4..]);
                return new PluginReviewItem(
                    (ReviewPart)MemoryMarshal.Read<uint>(record),
                    (flags & NativeMethods.FLASH_REVIEW_FLAG_ADDED) != 0,
                    (flags & NativeMethods.FLASH_REVIEW_FLAG_REMOVED) != 0,
                    (flags & NativeMethods.FLASH_REVIEW_FLAG_CHANGED) != 0,
                    (flags & NativeMethods.FLASH_REVIEW_FLAG_WARNING) != 0,
                    ListBlock.Text(record, 8, data, textOffset),
                    ListBlock.Text(record, 16, data, textOffset));
            });
    }

    /// <summary>Approves and installs or updates <paramref name="folder"/> only if its hash matches <paramref name="hash"/>.</summary>
    public unsafe void ApprovePlugin(string folder, string hash) =>
        Call(folder, hash, static (c, a, al, b, bl, e) => NativeMethods.flash_plugin_approve((Native.FlashCore*)c, a, al, b, bl, e));

    /// <summary>Clones <paramref name="url"/> (<c>https://</c> only) into a staging folder and returns its path,
    /// or empty string when already at the remote's current commit.</summary>
    public unsafe string GitFetchPlugin(string url)
    {
        ArgumentNullException.ThrowIfNull(url);
        var bytes = Encoding.UTF8.GetBytes(url);
        FlashStr folder = default;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_git_fetch(lease.Raw, ptr, (nuint)bytes.Length, &folder, &error);
        }
        FlashException.Check(status, error);
        try
        {
            return Strings.Read(folder);
        }
        finally
        {
            NativeMethods.flash_string_free(folder);
        }
    }

    /// <summary>Declared settings of installed plugin <paramref name="id"/> in manifest order.</summary>
    public unsafe IReadOnlyList<PluginSetting> PluginSettings(string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        var bytes = Encoding.UTF8.GetBytes(id);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_settings(lease.Raw, ptr, (nuint)bytes.Length, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.PluginSettings,
            sizeof(FlashPluginSettingRecord),
            static (record, data, textOffset) =>
            {
                var flags = MemoryMarshal.Read<uint>(record[4..]);
                var choicesRaw = ListBlock.Text(record, 56, data, textOffset);
                IReadOnlyList<string> choices = choicesRaw.Length == 0
                    ? Array.Empty<string>()
                    : choicesRaw.Split('\n');
                return new PluginSetting(
                    (PluginSettingKind)MemoryMarshal.Read<uint>(record),
                    (flags & NativeMethods.FLASH_PLUGIN_SETTING_FLAG_REQUIRED) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_SETTING_FLAG_STORED) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_SETTING_FLAG_MISSING) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_SETTING_FLAG_STORED_INVALID) != 0,
                    (flags & NativeMethods.FLASH_PLUGIN_SETTING_FLAG_SECRET_PROVIDED) != 0,
                    ListBlock.Text(record, 8, data, textOffset),
                    ListBlock.Text(record, 16, data, textOffset),
                    ListBlock.Text(record, 24, data, textOffset),
                    ListBlock.Text(record, 32, data, textOffset),
                    ListBlock.Text(record, 40, data, textOffset),
                    ListBlock.Text(record, 48, data, textOffset),
                    choices);
            });
    }

    /// <summary>Writes a non-secret plugin setting (<paramref name="value"/> is a TOML fragment, or empty to reset).</summary>
    public unsafe void SetPluginSetting(string id, string key, string value)
    {
        ArgumentNullException.ThrowIfNull(id);
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(value);
        var idBytes = Encoding.UTF8.GetBytes(id);
        var keyBytes = Encoding.UTF8.GetBytes(key);
        var valBytes = Encoding.UTF8.GetBytes(value);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ip = idBytes)
        fixed (byte* kp = keyBytes)
        fixed (byte* vp = valBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_setting_set(
                lease.Raw, ip, (nuint)idBytes.Length, kp, (nuint)keyBytes.Length, vp, (nuint)valBytes.Length, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Hands a secret setting's plaintext value (or empty if absent/cleared) to the core in RAM only.</summary>
    public unsafe void ProvidePluginSecret(string id, string key, string value)
    {
        ArgumentNullException.ThrowIfNull(id);
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(value);
        var idBytes = Encoding.UTF8.GetBytes(id);
        var keyBytes = Encoding.UTF8.GetBytes(key);
        var valBytes = Encoding.UTF8.GetBytes(value);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ip = idBytes)
        fixed (byte* kp = keyBytes)
        fixed (byte* vp = valBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_secret_provide(
                lease.Raw, ip, (nuint)idBytes.Length, kp, (nuint)keyBytes.Length, vp, (nuint)valBytes.Length, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Root entries exposed by installed plugin or script folder <paramref name="id"/>.</summary>
    public unsafe IReadOnlyList<PluginEntry> PluginEntries(string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        var bytes = Encoding.UTF8.GetBytes(id);
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_plugin_entries(lease.Raw, ptr, (nuint)bytes.Length, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.PluginEntries,
            sizeof(FlashPluginEntryRecord),
            static (record, data, textOffset) => new PluginEntry(
                ListBlock.Text(record, 0, data, textOffset),
                ListBlock.Text(record, 8, data, textOffset),
                ListBlock.Text(record, 16, data, textOffset),
                ListBlock.Text(record, 24, data, textOffset)));
    }
}

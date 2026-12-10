using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>The value type of a setting; same numbers as the native <c>FlashSettingKind</c>.</summary>
public enum SettingKind : uint
{
    /// <summary><c>true</c> or <c>false</c>.</summary>
    Bool = 0,
    /// <summary>A 64-bit integer.</summary>
    Integer = 1,
    /// <summary>A 64-bit float; an integer value is accepted.</summary>
    Float = 2,
    /// <summary>A string.</summary>
    String = 3,
    /// <summary>An array of strings.</summary>
    StringList = 4,
    /// <summary>A table of string to string (item key = shortcut).</summary>
    StringMap = 5,
    /// <summary>A table of string to array of strings (item key = aliases).</summary>
    StringListMap = 6,
}

/// <summary>One setting as the settings form shows it.</summary>
/// <param name="Key"><c>section.key</c>, for example <c>core.developer_mode</c>.</param>
/// <param name="Kind">Its value type.</param>
/// <param name="DefaultValue">The default as a TOML value fragment, for example <c>false</c>.</param>
/// <param name="Doc">One sentence for the form.</param>
public sealed record SettingDescriptor(string Key, SettingKind Kind, string DefaultValue, string Doc);

public sealed partial class Core
{
    /// <summary>The effective value of <paramref name="key"/> (<c>section.key</c>) as a TOML value fragment.</summary>
    public unsafe string GetSetting(string key)
    {
        ArgumentNullException.ThrowIfNull(key);
        var bytes = Encoding.UTF8.GetBytes(key);
        FlashStr value = default;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* k = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_setting_get(lease.Raw, k, (nuint)bytes.Length, &value, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return Strings.Read(value);
        }
        finally
        {
            // The app owns the native string; it is copied above and freed here either way.
            NativeMethods.flash_string_free(value);
        }
    }

    /// <summary>Sets <paramref name="key"/> (<c>section.key</c>) to the TOML value fragment <paramref name="value"/> in
    /// config.toml, keeping the user's comments and order; a <see cref="SettingsChangedEvent"/> follows.</summary>
    public unsafe void SetSetting(string key, string value)
    {
        ArgumentNullException.ThrowIfNull(key);
        ArgumentNullException.ThrowIfNull(value);
        var keyBytes = Encoding.UTF8.GetBytes(key);
        var valueBytes = Encoding.UTF8.GetBytes(value);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* k = keyBytes)
        fixed (byte* v = valueBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_setting_set(lease.Raw, k, (nuint)keyBytes.Length, v, (nuint)valueBytes.Length, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Every setting in form order: <c>[core]</c> first, then each plugin's keys.</summary>
    public unsafe IReadOnlyList<SettingDescriptor> SettingDescriptors()
    {
        var all = new List<SettingDescriptor>();
        using var lease = Acquire();
        for (uint index = 0; ; index++)
        {
            FlashSettingInfo info = default;
            FlashError* error = null;
            var status = NativeMethods.flash_setting_describe(lease.Raw, index, &info, (nuint)sizeof(FlashSettingInfo), &error);
            if (status == FlashStatus.NotFound)
            {
                NativeMethods.flash_error_free(error);
                return all;
            }
            FlashException.Check(status, error);
            // The strings are core-owned: copied here, never freed.
            all.Add(new SettingDescriptor(Strings.Read(info.key), (SettingKind)info.kind, Strings.Read(info.default_value), Strings.Read(info.doc)));
        }
    }
}

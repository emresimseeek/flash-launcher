using System.Globalization;
using Flash.Design;

namespace Flash.Kit.Look;

/// <summary>
/// A complete 31-role custom <c>.flashtheme</c> palette resolved by the Rust core and consumed directly
/// by <see cref="ThemeResolution"/> and <see cref="ActiveTheme"/> for instant multi-window recoloring.
/// </summary>
public sealed class CustomThemePalette : IEquatable<CustomThemePalette>
{
    private readonly Dictionary<ColorRole, uint> _roles;

    /// <summary>All 31 snake_case core role keys mapped to their <see cref="ColorRole"/> values.</summary>
    public static IReadOnlyDictionary<string, ColorRole> RoleKeys { get; } = new Dictionary<string, ColorRole>(StringComparer.Ordinal)
    {
        ["accent_fill"] = ColorRole.AccentFill,
        ["accent_fill_pressed"] = ColorRole.AccentFillPressed,
        ["accent_on_fill"] = ColorRole.AccentOnFill,
        ["accent_text"] = ColorRole.AccentText,
        ["bg_window"] = ColorRole.BgWindow,
        ["bg_sidebar"] = ColorRole.BgSidebar,
        ["bg_card"] = ColorRole.BgCard,
        ["bg_elevated"] = ColorRole.BgElevated,
        ["fill_hover"] = ColorRole.FillHover,
        ["fill_selected"] = ColorRole.FillSelected,
        ["fill_selected_elevated"] = ColorRole.FillSelectedElevated,
        ["fill_field"] = ColorRole.FillField,
        ["fill_code"] = ColorRole.FillCode,
        ["fill_control"] = ColorRole.FillControl,
        ["fill_keycap"] = ColorRole.FillKeycap,
        ["fill_control_pressed"] = ColorRole.FillControlPressed,
        ["stroke_divider"] = ColorRole.StrokeDivider,
        ["stroke_control"] = ColorRole.StrokeControl,
        ["stroke_overlay"] = ColorRole.StrokeOverlay,
        ["stroke_focus"] = ColorRole.StrokeFocus,
        ["text_primary"] = ColorRole.TextPrimary,
        ["text_secondary"] = ColorRole.TextSecondary,
        ["text_tertiary"] = ColorRole.TextTertiary,
        ["text_on_selection"] = ColorRole.TextOnSelection,
        ["text_on_selection_secondary"] = ColorRole.TextOnSelectionSecondary,
        ["text_on_control"] = ColorRole.TextOnControl,
        ["text_on_control_secondary"] = ColorRole.TextOnControlSecondary,
        ["text_disabled"] = ColorRole.TextDisabled,
        ["status_danger"] = ColorRole.StatusDanger,
        ["status_success"] = ColorRole.StatusSuccess,
        ["status_warning"] = ColorRole.StatusWarning,
    };

    /// <summary>Creates a custom 31-role palette.</summary>
    public CustomThemePalette(
        string id,
        string name,
        bool isDark,
        double glassOpacity,
        double glassTintAlpha,
        string blurStyle,
        IReadOnlyDictionary<ColorRole, uint> roles,
        ulong revision = 0)
    {
        Id = id;
        Name = name;
        IsDark = isDark;
        GlassOpacity = Math.Clamp(glassOpacity, 0.20, 0.95);
        GlassTintAlpha = Math.Clamp(glassTintAlpha, 0.0, 0.40);
        BlurStyle = string.IsNullOrWhiteSpace(blurStyle) ? "regular" : blurStyle;
        Revision = revision;
        _roles = new Dictionary<ColorRole, uint>(Enum.GetValues<ColorRole>().Length);
        foreach (var role in Enum.GetValues<ColorRole>())
        {
            if (roles.TryGetValue(role, out var rgb))
            {
                _roles[role] = rgb & 0x00FFFFFFu;
            }
            else
            {
                var fallback = ThemePalettes.Base(role);
                _roles[role] = isDark ? fallback.Dark : fallback.Light;
            }
        }
    }

    /// <summary>Custom theme slug.</summary>
    public string Id { get; }

    /// <summary>Custom theme display name.</summary>
    public string Name { get; }

    /// <summary>Fixed polarity: true for dark themes, false for light themes.</summary>
    public bool IsDark { get; }

    /// <summary>Glass surface opacity (<c>0.20..=0.95</c>).</summary>
    public double GlassOpacity { get; }

    /// <summary>Glass tint overlay alpha (<c>0.0..=0.40</c>).</summary>
    public double GlassTintAlpha { get; }

    /// <summary>Blur style: <c>"regular"</c> or <c>"clear"</c>.</summary>
    public string BlurStyle { get; }

    /// <summary>Monotonic revision bumped on edits or live previews to force repaint detection.</summary>
    public ulong Revision { get; }

    /// <summary>All 31 resolved <see cref="ColorRole"/> values as <c>0xRRGGBB</c>.</summary>
    public IReadOnlyDictionary<ColorRole, uint> Roles => _roles;

    /// <summary>The <c>0xRRGGBB</c> colour value for <paramref name="role"/>.</summary>
    public uint Rgb(ColorRole role) => _roles.TryGetValue(role, out var rgb) ? rgb : ThemePalettes.Base(role).Dark;

    /// <summary>The fixed-polarity <see cref="ThemedColor"/> pair for <paramref name="role"/>.</summary>
    public ThemedColor Color(ColorRole role)
    {
        var rgb = Rgb(role);
        return new ThemedColor(rgb, rgb, ThemePalettes.Base(role).HighContrastResource);
    }

    /// <summary>Returns a copy of this palette stamped with <paramref name="revision"/>.</summary>
    public CustomThemePalette WithRevision(ulong revision) =>
        new(Id, Name, IsDark, GlassOpacity, GlassTintAlpha, BlurStyle, _roles, revision);

    /// <summary>Builds a <see cref="CustomThemePalette"/> from a core role map (<c>roles_rgb</c> and/or hex <c>roles</c>).</summary>
    public static CustomThemePalette FromRoleMaps(
        string id,
        string name,
        bool isDark,
        double glassOpacity,
        double glassTintAlpha,
        string blurStyle,
        IReadOnlyDictionary<string, uint>? rolesRgb,
        IReadOnlyDictionary<string, string>? rolesHex = null,
        ulong revision = 0)
    {
        var map = new Dictionary<ColorRole, uint>(RoleKeys.Count);
        if (rolesRgb is not null)
        {
            foreach (var (key, rgb) in rolesRgb)
            {
                if (RoleKeys.TryGetValue(key, out var role))
                {
                    map[role] = rgb & 0x00FFFFFFu;
                }
            }
        }
        if (rolesHex is not null)
        {
            foreach (var (key, hex) in rolesHex)
            {
                if (RoleKeys.TryGetValue(key, out var role) && !map.ContainsKey(role) && TryParseHex(hex, out var rgb))
                {
                    map[role] = rgb;
                }
            }
        }
        return new CustomThemePalette(id, name, isDark, glassOpacity, glassTintAlpha, blurStyle, map, revision);
    }

    /// <summary>Parses a <c>#RRGGBB</c> hex colour string into a <c>0xRRGGBB</c> value.</summary>
    public static bool TryParseHex(string? hex, out uint rgb)
    {
        rgb = 0;
        if (string.IsNullOrWhiteSpace(hex))
        {
            return false;
        }
        var span = hex.AsSpan().Trim();
        if (span.Length != 7 || span[0] != '#')
        {
            return false;
        }
        return uint.TryParse(span[1..], NumberStyles.HexNumber, CultureInfo.InvariantCulture, out rgb);
    }

    /// <inheritdoc />
    public bool Equals(CustomThemePalette? other)
    {
        if (ReferenceEquals(this, other))
        {
            return true;
        }
        if (other is null
            || !string.Equals(Id, other.Id, StringComparison.Ordinal)
            || IsDark != other.IsDark
            || Revision != other.Revision
            || !GlassOpacity.Equals(other.GlassOpacity)
            || !GlassTintAlpha.Equals(other.GlassTintAlpha)
            || !string.Equals(BlurStyle, other.BlurStyle, StringComparison.Ordinal))
        {
            return false;
        }
        foreach (var (role, rgb) in _roles)
        {
            if (other.Rgb(role) != rgb)
            {
                return false;
            }
        }
        return true;
    }

    /// <inheritdoc />
    public override bool Equals(object? obj) => obj is CustomThemePalette other && Equals(other);

    /// <inheritdoc />
    public override int GetHashCode()
    {
        var hash = new HashCode();
        hash.Add(Id, StringComparer.Ordinal);
        hash.Add(IsDark);
        hash.Add(Revision);
        hash.Add(GlassOpacity);
        hash.Add(GlassTintAlpha);
        hash.Add(BlurStyle, StringComparer.Ordinal);
        hash.Add(Rgb(ColorRole.BgWindow));
        hash.Add(Rgb(ColorRole.AccentFill));
        hash.Add(Rgb(ColorRole.TextPrimary));
        return hash.ToHashCode();
    }
}

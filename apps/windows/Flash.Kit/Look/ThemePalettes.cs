using Flash.Design;

namespace Flash.Kit.Look;

/// <summary>One colour role a theme or an accent may replace; each has a <c>Flash{Role}Brush</c> resource.</summary>
public enum ColorRole
{
    /// <summary>The <c>AccentFill</c> role.</summary>
    AccentFill,
    /// <summary>The <c>AccentFillPressed</c> role.</summary>
    AccentFillPressed,
    /// <summary>The <c>AccentOnFill</c> role.</summary>
    AccentOnFill,
    /// <summary>The <c>AccentText</c> role.</summary>
    AccentText,
    /// <summary>The <c>BgWindow</c> role.</summary>
    BgWindow,
    /// <summary>The <c>BgSidebar</c> role.</summary>
    BgSidebar,
    /// <summary>The <c>BgCard</c> role.</summary>
    BgCard,
    /// <summary>The <c>BgElevated</c> role.</summary>
    BgElevated,
    /// <summary>The <c>FillHover</c> role.</summary>
    FillHover,
    /// <summary>The <c>FillSelected</c> role.</summary>
    FillSelected,
    /// <summary>The <c>FillSelectedElevated</c> role.</summary>
    FillSelectedElevated,
    /// <summary>The <c>FillField</c> role.</summary>
    FillField,
    /// <summary>The <c>FillCode</c> role.</summary>
    FillCode,
    /// <summary>The <c>FillControl</c> role.</summary>
    FillControl,
    /// <summary>The <c>FillKeycap</c> role.</summary>
    FillKeycap,
    /// <summary>The <c>FillControlPressed</c> role.</summary>
    FillControlPressed,
    /// <summary>The <c>StrokeDivider</c> role.</summary>
    StrokeDivider,
    /// <summary>The <c>StrokeControl</c> role.</summary>
    StrokeControl,
    /// <summary>The <c>StrokeOverlay</c> role.</summary>
    StrokeOverlay,
    /// <summary>The <c>StrokeFocus</c> role.</summary>
    StrokeFocus,
    /// <summary>The <c>TextPrimary</c> role.</summary>
    TextPrimary,
    /// <summary>The <c>TextSecondary</c> role.</summary>
    TextSecondary,
    /// <summary>The <c>TextTertiary</c> role.</summary>
    TextTertiary,
    /// <summary>The <c>TextOnSelection</c> role.</summary>
    TextOnSelection,
    /// <summary>The <c>TextOnSelectionSecondary</c> role.</summary>
    TextOnSelectionSecondary,
    /// <summary>The <c>TextOnControl</c> role.</summary>
    TextOnControl,
    /// <summary>The <c>TextOnControlSecondary</c> role.</summary>
    TextOnControlSecondary,
    /// <summary>The <c>TextDisabled</c> role.</summary>
    TextDisabled,
    /// <summary>The <c>StatusDanger</c> role.</summary>
    StatusDanger,
    /// <summary>The <c>StatusSuccess</c> role.</summary>
    StatusSuccess,
    /// <summary>The <c>StatusWarning</c> role.</summary>
    StatusWarning,
}

/// <summary>The role-to-token tables, read only from the generated design tokens: the base (Flash Dark) roles
/// and each curated theme's <c>color.themePalette.*</c> table. A theme's focus stroke is its accent fill, as on the Mac.</summary>
internal static class ThemePalettes
{
    /// <summary>The base token of <paramref name="role"/>: Flash Dark's colour pair.</summary>
    public static ThemedColor Base(ColorRole role) => role switch
    {
        ColorRole.AccentFill => FlashTokens.Color.Accent.Fill,
        ColorRole.AccentFillPressed => FlashTokens.Color.Accent.FillPressed,
        ColorRole.AccentOnFill => FlashTokens.Color.Accent.OnFill,
        ColorRole.AccentText => FlashTokens.Color.Accent.Text,
        ColorRole.BgWindow => FlashTokens.Color.Bg.Window,
        ColorRole.BgSidebar => FlashTokens.Color.Bg.Sidebar,
        ColorRole.BgCard => FlashTokens.Color.Bg.Card,
        ColorRole.BgElevated => FlashTokens.Color.Bg.Elevated,
        ColorRole.FillHover => FlashTokens.Color.Fill.Hover,
        ColorRole.FillSelected => FlashTokens.Color.Fill.Selected,
        ColorRole.FillSelectedElevated => FlashTokens.Color.Fill.SelectedElevated,
        ColorRole.FillField => FlashTokens.Color.Fill.Field,
        ColorRole.FillCode => FlashTokens.Color.Fill.Code,
        ColorRole.FillControl => FlashTokens.Color.Fill.Control,
        ColorRole.FillKeycap => FlashTokens.Color.Fill.Keycap,
        ColorRole.FillControlPressed => FlashTokens.Color.Fill.ControlPressed,
        ColorRole.StrokeDivider => FlashTokens.Color.Stroke.Divider,
        ColorRole.StrokeControl => FlashTokens.Color.Stroke.Control,
        ColorRole.StrokeOverlay => FlashTokens.Color.Stroke.Overlay,
        ColorRole.StrokeFocus => FlashTokens.Color.Stroke.Focus,
        ColorRole.TextPrimary => FlashTokens.Color.Text.Primary,
        ColorRole.TextSecondary => FlashTokens.Color.Text.Secondary,
        ColorRole.TextTertiary => FlashTokens.Color.Text.Tertiary,
        ColorRole.TextOnSelection => FlashTokens.Color.Text.OnSelection,
        ColorRole.TextOnSelectionSecondary => FlashTokens.Color.Text.OnSelectionSecondary,
        ColorRole.TextOnControl => FlashTokens.Color.Text.OnControl,
        ColorRole.TextOnControlSecondary => FlashTokens.Color.Text.OnControlSecondary,
        ColorRole.TextDisabled => FlashTokens.Color.Text.Disabled,
        ColorRole.StatusDanger => FlashTokens.Color.Status.Danger,
        ColorRole.StatusSuccess => FlashTokens.Color.Status.Success,
        ColorRole.StatusWarning => FlashTokens.Color.Status.Warning,
        _ => throw new ArgumentOutOfRangeException(nameof(role)),
    };

    /// <summary>The FlashClassic theme's token of <paramref name="role"/>.</summary>
    public static ThemedColor FlashClassic(ColorRole role) => role switch
    {
        ColorRole.AccentFill => FlashTokens.Color.ThemePalette.FlashClassic.AccentFill,
        ColorRole.AccentFillPressed => FlashTokens.Color.ThemePalette.FlashClassic.AccentFillPressed,
        ColorRole.AccentOnFill => FlashTokens.Color.ThemePalette.FlashClassic.AccentOnFill,
        ColorRole.AccentText => FlashTokens.Color.ThemePalette.FlashClassic.AccentText,
        ColorRole.BgWindow => FlashTokens.Color.ThemePalette.FlashClassic.BgWindow,
        ColorRole.BgSidebar => FlashTokens.Color.ThemePalette.FlashClassic.BgSidebar,
        ColorRole.BgCard => FlashTokens.Color.ThemePalette.FlashClassic.BgCard,
        ColorRole.BgElevated => FlashTokens.Color.ThemePalette.FlashClassic.BgElevated,
        ColorRole.FillHover => FlashTokens.Color.ThemePalette.FlashClassic.FillHover,
        ColorRole.FillSelected => FlashTokens.Color.ThemePalette.FlashClassic.FillSelected,
        ColorRole.FillSelectedElevated => FlashTokens.Color.ThemePalette.FlashClassic.FillSelectedElevated,
        ColorRole.FillField => FlashTokens.Color.ThemePalette.FlashClassic.FillField,
        ColorRole.FillCode => FlashTokens.Color.ThemePalette.FlashClassic.FillCode,
        ColorRole.FillControl => FlashTokens.Color.ThemePalette.FlashClassic.FillControl,
        ColorRole.FillKeycap => FlashTokens.Color.ThemePalette.FlashClassic.FillKeycap,
        ColorRole.FillControlPressed => FlashTokens.Color.ThemePalette.FlashClassic.FillControlPressed,
        ColorRole.StrokeDivider => FlashTokens.Color.ThemePalette.FlashClassic.StrokeDivider,
        ColorRole.StrokeControl => FlashTokens.Color.ThemePalette.FlashClassic.StrokeControl,
        ColorRole.StrokeOverlay => FlashTokens.Color.ThemePalette.FlashClassic.StrokeOverlay,
        ColorRole.StrokeFocus => FlashTokens.Color.ThemePalette.FlashClassic.AccentFill,
        ColorRole.TextPrimary => FlashTokens.Color.ThemePalette.FlashClassic.TextPrimary,
        ColorRole.TextSecondary => FlashTokens.Color.ThemePalette.FlashClassic.TextSecondary,
        ColorRole.TextTertiary => FlashTokens.Color.ThemePalette.FlashClassic.TextTertiary,
        ColorRole.TextOnSelection => FlashTokens.Color.ThemePalette.FlashClassic.TextOnSelection,
        ColorRole.TextOnSelectionSecondary => FlashTokens.Color.ThemePalette.FlashClassic.TextOnSelectionSecondary,
        ColorRole.TextOnControl => FlashTokens.Color.ThemePalette.FlashClassic.TextOnControl,
        ColorRole.TextOnControlSecondary => FlashTokens.Color.ThemePalette.FlashClassic.TextOnControlSecondary,
        ColorRole.TextDisabled => FlashTokens.Color.ThemePalette.FlashClassic.TextDisabled,
        ColorRole.StatusDanger => FlashTokens.Color.ThemePalette.FlashClassic.StatusDanger,
        ColorRole.StatusSuccess => FlashTokens.Color.ThemePalette.FlashClassic.StatusSuccess,
        ColorRole.StatusWarning => FlashTokens.Color.ThemePalette.FlashClassic.StatusWarning,
        _ => throw new ArgumentOutOfRangeException(nameof(role)),
    };

    /// <summary>The Midnight theme's token of <paramref name="role"/>.</summary>
    public static ThemedColor Midnight(ColorRole role) => role switch
    {
        ColorRole.AccentFill => FlashTokens.Color.ThemePalette.Midnight.AccentFill,
        ColorRole.AccentFillPressed => FlashTokens.Color.ThemePalette.Midnight.AccentFillPressed,
        ColorRole.AccentOnFill => FlashTokens.Color.ThemePalette.Midnight.AccentOnFill,
        ColorRole.AccentText => FlashTokens.Color.ThemePalette.Midnight.AccentText,
        ColorRole.BgWindow => FlashTokens.Color.ThemePalette.Midnight.BgWindow,
        ColorRole.BgSidebar => FlashTokens.Color.ThemePalette.Midnight.BgSidebar,
        ColorRole.BgCard => FlashTokens.Color.ThemePalette.Midnight.BgCard,
        ColorRole.BgElevated => FlashTokens.Color.ThemePalette.Midnight.BgElevated,
        ColorRole.FillHover => FlashTokens.Color.ThemePalette.Midnight.FillHover,
        ColorRole.FillSelected => FlashTokens.Color.ThemePalette.Midnight.FillSelected,
        ColorRole.FillSelectedElevated => FlashTokens.Color.ThemePalette.Midnight.FillSelectedElevated,
        ColorRole.FillField => FlashTokens.Color.ThemePalette.Midnight.FillField,
        ColorRole.FillCode => FlashTokens.Color.ThemePalette.Midnight.FillCode,
        ColorRole.FillControl => FlashTokens.Color.ThemePalette.Midnight.FillControl,
        ColorRole.FillKeycap => FlashTokens.Color.ThemePalette.Midnight.FillKeycap,
        ColorRole.FillControlPressed => FlashTokens.Color.ThemePalette.Midnight.FillControlPressed,
        ColorRole.StrokeDivider => FlashTokens.Color.ThemePalette.Midnight.StrokeDivider,
        ColorRole.StrokeControl => FlashTokens.Color.ThemePalette.Midnight.StrokeControl,
        ColorRole.StrokeOverlay => FlashTokens.Color.ThemePalette.Midnight.StrokeOverlay,
        ColorRole.StrokeFocus => FlashTokens.Color.ThemePalette.Midnight.AccentFill,
        ColorRole.TextPrimary => FlashTokens.Color.ThemePalette.Midnight.TextPrimary,
        ColorRole.TextSecondary => FlashTokens.Color.ThemePalette.Midnight.TextSecondary,
        ColorRole.TextTertiary => FlashTokens.Color.ThemePalette.Midnight.TextTertiary,
        ColorRole.TextOnSelection => FlashTokens.Color.ThemePalette.Midnight.TextOnSelection,
        ColorRole.TextOnSelectionSecondary => FlashTokens.Color.ThemePalette.Midnight.TextOnSelectionSecondary,
        ColorRole.TextOnControl => FlashTokens.Color.ThemePalette.Midnight.TextOnControl,
        ColorRole.TextOnControlSecondary => FlashTokens.Color.ThemePalette.Midnight.TextOnControlSecondary,
        ColorRole.TextDisabled => FlashTokens.Color.ThemePalette.Midnight.TextDisabled,
        ColorRole.StatusDanger => FlashTokens.Color.ThemePalette.Midnight.StatusDanger,
        ColorRole.StatusSuccess => FlashTokens.Color.ThemePalette.Midnight.StatusSuccess,
        ColorRole.StatusWarning => FlashTokens.Color.ThemePalette.Midnight.StatusWarning,
        _ => throw new ArgumentOutOfRangeException(nameof(role)),
    };

    /// <summary>The Sunset theme's token of <paramref name="role"/>.</summary>
    public static ThemedColor Sunset(ColorRole role) => role switch
    {
        ColorRole.AccentFill => FlashTokens.Color.ThemePalette.Sunset.AccentFill,
        ColorRole.AccentFillPressed => FlashTokens.Color.ThemePalette.Sunset.AccentFillPressed,
        ColorRole.AccentOnFill => FlashTokens.Color.ThemePalette.Sunset.AccentOnFill,
        ColorRole.AccentText => FlashTokens.Color.ThemePalette.Sunset.AccentText,
        ColorRole.BgWindow => FlashTokens.Color.ThemePalette.Sunset.BgWindow,
        ColorRole.BgSidebar => FlashTokens.Color.ThemePalette.Sunset.BgSidebar,
        ColorRole.BgCard => FlashTokens.Color.ThemePalette.Sunset.BgCard,
        ColorRole.BgElevated => FlashTokens.Color.ThemePalette.Sunset.BgElevated,
        ColorRole.FillHover => FlashTokens.Color.ThemePalette.Sunset.FillHover,
        ColorRole.FillSelected => FlashTokens.Color.ThemePalette.Sunset.FillSelected,
        ColorRole.FillSelectedElevated => FlashTokens.Color.ThemePalette.Sunset.FillSelectedElevated,
        ColorRole.FillField => FlashTokens.Color.ThemePalette.Sunset.FillField,
        ColorRole.FillCode => FlashTokens.Color.ThemePalette.Sunset.FillCode,
        ColorRole.FillControl => FlashTokens.Color.ThemePalette.Sunset.FillControl,
        ColorRole.FillKeycap => FlashTokens.Color.ThemePalette.Sunset.FillKeycap,
        ColorRole.FillControlPressed => FlashTokens.Color.ThemePalette.Sunset.FillControlPressed,
        ColorRole.StrokeDivider => FlashTokens.Color.ThemePalette.Sunset.StrokeDivider,
        ColorRole.StrokeControl => FlashTokens.Color.ThemePalette.Sunset.StrokeControl,
        ColorRole.StrokeOverlay => FlashTokens.Color.ThemePalette.Sunset.StrokeOverlay,
        ColorRole.StrokeFocus => FlashTokens.Color.ThemePalette.Sunset.AccentFill,
        ColorRole.TextPrimary => FlashTokens.Color.ThemePalette.Sunset.TextPrimary,
        ColorRole.TextSecondary => FlashTokens.Color.ThemePalette.Sunset.TextSecondary,
        ColorRole.TextTertiary => FlashTokens.Color.ThemePalette.Sunset.TextTertiary,
        ColorRole.TextOnSelection => FlashTokens.Color.ThemePalette.Sunset.TextOnSelection,
        ColorRole.TextOnSelectionSecondary => FlashTokens.Color.ThemePalette.Sunset.TextOnSelectionSecondary,
        ColorRole.TextOnControl => FlashTokens.Color.ThemePalette.Sunset.TextOnControl,
        ColorRole.TextOnControlSecondary => FlashTokens.Color.ThemePalette.Sunset.TextOnControlSecondary,
        ColorRole.TextDisabled => FlashTokens.Color.ThemePalette.Sunset.TextDisabled,
        ColorRole.StatusDanger => FlashTokens.Color.ThemePalette.Sunset.StatusDanger,
        ColorRole.StatusSuccess => FlashTokens.Color.ThemePalette.Sunset.StatusSuccess,
        ColorRole.StatusWarning => FlashTokens.Color.ThemePalette.Sunset.StatusWarning,
        _ => throw new ArgumentOutOfRangeException(nameof(role)),
    };

    /// <summary>The FlashLight theme's token of <paramref name="role"/>.</summary>
    public static ThemedColor FlashLight(ColorRole role) => role switch
    {
        ColorRole.AccentFill => FlashTokens.Color.ThemePalette.FlashLight.AccentFill,
        ColorRole.AccentFillPressed => FlashTokens.Color.ThemePalette.FlashLight.AccentFillPressed,
        ColorRole.AccentOnFill => FlashTokens.Color.ThemePalette.FlashLight.AccentOnFill,
        ColorRole.AccentText => FlashTokens.Color.ThemePalette.FlashLight.AccentText,
        ColorRole.BgWindow => FlashTokens.Color.ThemePalette.FlashLight.BgWindow,
        ColorRole.BgSidebar => FlashTokens.Color.ThemePalette.FlashLight.BgSidebar,
        ColorRole.BgCard => FlashTokens.Color.ThemePalette.FlashLight.BgCard,
        ColorRole.BgElevated => FlashTokens.Color.ThemePalette.FlashLight.BgElevated,
        ColorRole.FillHover => FlashTokens.Color.ThemePalette.FlashLight.FillHover,
        ColorRole.FillSelected => FlashTokens.Color.ThemePalette.FlashLight.FillSelected,
        ColorRole.FillSelectedElevated => FlashTokens.Color.ThemePalette.FlashLight.FillSelectedElevated,
        ColorRole.FillField => FlashTokens.Color.ThemePalette.FlashLight.FillField,
        ColorRole.FillCode => FlashTokens.Color.ThemePalette.FlashLight.FillCode,
        ColorRole.FillControl => FlashTokens.Color.ThemePalette.FlashLight.FillControl,
        ColorRole.FillKeycap => FlashTokens.Color.ThemePalette.FlashLight.FillKeycap,
        ColorRole.FillControlPressed => FlashTokens.Color.ThemePalette.FlashLight.FillControlPressed,
        ColorRole.StrokeDivider => FlashTokens.Color.ThemePalette.FlashLight.StrokeDivider,
        ColorRole.StrokeControl => FlashTokens.Color.ThemePalette.FlashLight.StrokeControl,
        ColorRole.StrokeOverlay => FlashTokens.Color.ThemePalette.FlashLight.StrokeOverlay,
        ColorRole.StrokeFocus => FlashTokens.Color.ThemePalette.FlashLight.AccentFill,
        ColorRole.TextPrimary => FlashTokens.Color.ThemePalette.FlashLight.TextPrimary,
        ColorRole.TextSecondary => FlashTokens.Color.ThemePalette.FlashLight.TextSecondary,
        ColorRole.TextTertiary => FlashTokens.Color.ThemePalette.FlashLight.TextTertiary,
        ColorRole.TextOnSelection => FlashTokens.Color.ThemePalette.FlashLight.TextOnSelection,
        ColorRole.TextOnSelectionSecondary => FlashTokens.Color.ThemePalette.FlashLight.TextOnSelectionSecondary,
        ColorRole.TextOnControl => FlashTokens.Color.ThemePalette.FlashLight.TextOnControl,
        ColorRole.TextOnControlSecondary => FlashTokens.Color.ThemePalette.FlashLight.TextOnControlSecondary,
        ColorRole.TextDisabled => FlashTokens.Color.ThemePalette.FlashLight.TextDisabled,
        ColorRole.StatusDanger => FlashTokens.Color.ThemePalette.FlashLight.StatusDanger,
        ColorRole.StatusSuccess => FlashTokens.Color.ThemePalette.FlashLight.StatusSuccess,
        ColorRole.StatusWarning => FlashTokens.Color.ThemePalette.FlashLight.StatusWarning,
        _ => throw new ArgumentOutOfRangeException(nameof(role)),
    };
}

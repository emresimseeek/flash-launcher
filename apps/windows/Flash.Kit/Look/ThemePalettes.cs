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

/// <summary>The role-to-token tables, read only from the generated design tokens: the base (Space Black and Warm Cream) roles
/// and each curated theme's <c>color.themePalette.*</c> table. A theme's focus stroke is its accent fill, as on the Mac.</summary>
internal static class ThemePalettes
{
    /// <summary>The base token of <paramref name="role"/>: the Space Black and Warm Cream colour pair.</summary>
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

    /// <summary>The Nord theme's token of <paramref name="role"/>.</summary>
    public static ThemedColor Nord(ColorRole role) => role switch
    {
        ColorRole.AccentFill => FlashTokens.Color.ThemePalette.Nord.AccentFill,
        ColorRole.AccentFillPressed => FlashTokens.Color.ThemePalette.Nord.AccentFillPressed,
        ColorRole.AccentOnFill => FlashTokens.Color.ThemePalette.Nord.AccentOnFill,
        ColorRole.AccentText => FlashTokens.Color.ThemePalette.Nord.AccentText,
        ColorRole.BgWindow => FlashTokens.Color.ThemePalette.Nord.BgWindow,
        ColorRole.BgSidebar => FlashTokens.Color.ThemePalette.Nord.BgSidebar,
        ColorRole.BgCard => FlashTokens.Color.ThemePalette.Nord.BgCard,
        ColorRole.BgElevated => FlashTokens.Color.ThemePalette.Nord.BgElevated,
        ColorRole.FillHover => FlashTokens.Color.ThemePalette.Nord.FillHover,
        ColorRole.FillSelected => FlashTokens.Color.ThemePalette.Nord.FillSelected,
        ColorRole.FillSelectedElevated => FlashTokens.Color.ThemePalette.Nord.FillSelectedElevated,
        ColorRole.FillField => FlashTokens.Color.ThemePalette.Nord.FillField,
        ColorRole.FillCode => FlashTokens.Color.ThemePalette.Nord.FillCode,
        ColorRole.FillControl => FlashTokens.Color.ThemePalette.Nord.FillControl,
        ColorRole.FillKeycap => FlashTokens.Color.ThemePalette.Nord.FillKeycap,
        ColorRole.FillControlPressed => FlashTokens.Color.ThemePalette.Nord.FillControlPressed,
        ColorRole.StrokeDivider => FlashTokens.Color.ThemePalette.Nord.StrokeDivider,
        ColorRole.StrokeControl => FlashTokens.Color.ThemePalette.Nord.StrokeControl,
        ColorRole.StrokeOverlay => FlashTokens.Color.ThemePalette.Nord.StrokeOverlay,
        ColorRole.StrokeFocus => FlashTokens.Color.ThemePalette.Nord.AccentFill,
        ColorRole.TextPrimary => FlashTokens.Color.ThemePalette.Nord.TextPrimary,
        ColorRole.TextSecondary => FlashTokens.Color.ThemePalette.Nord.TextSecondary,
        ColorRole.TextTertiary => FlashTokens.Color.ThemePalette.Nord.TextTertiary,
        ColorRole.TextOnSelection => FlashTokens.Color.ThemePalette.Nord.TextOnSelection,
        ColorRole.TextOnSelectionSecondary => FlashTokens.Color.ThemePalette.Nord.TextOnSelectionSecondary,
        ColorRole.TextOnControl => FlashTokens.Color.ThemePalette.Nord.TextOnControl,
        ColorRole.TextOnControlSecondary => FlashTokens.Color.ThemePalette.Nord.TextOnControlSecondary,
        ColorRole.TextDisabled => FlashTokens.Color.ThemePalette.Nord.TextDisabled,
        ColorRole.StatusDanger => FlashTokens.Color.ThemePalette.Nord.StatusDanger,
        ColorRole.StatusSuccess => FlashTokens.Color.ThemePalette.Nord.StatusSuccess,
        ColorRole.StatusWarning => FlashTokens.Color.ThemePalette.Nord.StatusWarning,
        _ => throw new ArgumentOutOfRangeException(nameof(role)),
    };

    /// <summary>The Warm Paper theme's token of <paramref name="role"/>.</summary>
    public static ThemedColor WarmPaper(ColorRole role) => role switch
    {
        ColorRole.AccentFill => FlashTokens.Color.ThemePalette.WarmPaper.AccentFill,
        ColorRole.AccentFillPressed => FlashTokens.Color.ThemePalette.WarmPaper.AccentFillPressed,
        ColorRole.AccentOnFill => FlashTokens.Color.ThemePalette.WarmPaper.AccentOnFill,
        ColorRole.AccentText => FlashTokens.Color.ThemePalette.WarmPaper.AccentText,
        ColorRole.BgWindow => FlashTokens.Color.ThemePalette.WarmPaper.BgWindow,
        ColorRole.BgSidebar => FlashTokens.Color.ThemePalette.WarmPaper.BgSidebar,
        ColorRole.BgCard => FlashTokens.Color.ThemePalette.WarmPaper.BgCard,
        ColorRole.BgElevated => FlashTokens.Color.ThemePalette.WarmPaper.BgElevated,
        ColorRole.FillHover => FlashTokens.Color.ThemePalette.WarmPaper.FillHover,
        ColorRole.FillSelected => FlashTokens.Color.ThemePalette.WarmPaper.FillSelected,
        ColorRole.FillSelectedElevated => FlashTokens.Color.ThemePalette.WarmPaper.FillSelectedElevated,
        ColorRole.FillField => FlashTokens.Color.ThemePalette.WarmPaper.FillField,
        ColorRole.FillCode => FlashTokens.Color.ThemePalette.WarmPaper.FillCode,
        ColorRole.FillControl => FlashTokens.Color.ThemePalette.WarmPaper.FillControl,
        ColorRole.FillKeycap => FlashTokens.Color.ThemePalette.WarmPaper.FillKeycap,
        ColorRole.FillControlPressed => FlashTokens.Color.ThemePalette.WarmPaper.FillControlPressed,
        ColorRole.StrokeDivider => FlashTokens.Color.ThemePalette.WarmPaper.StrokeDivider,
        ColorRole.StrokeControl => FlashTokens.Color.ThemePalette.WarmPaper.StrokeControl,
        ColorRole.StrokeOverlay => FlashTokens.Color.ThemePalette.WarmPaper.StrokeOverlay,
        ColorRole.StrokeFocus => FlashTokens.Color.ThemePalette.WarmPaper.AccentFill,
        ColorRole.TextPrimary => FlashTokens.Color.ThemePalette.WarmPaper.TextPrimary,
        ColorRole.TextSecondary => FlashTokens.Color.ThemePalette.WarmPaper.TextSecondary,
        ColorRole.TextTertiary => FlashTokens.Color.ThemePalette.WarmPaper.TextTertiary,
        ColorRole.TextOnSelection => FlashTokens.Color.ThemePalette.WarmPaper.TextOnSelection,
        ColorRole.TextOnSelectionSecondary => FlashTokens.Color.ThemePalette.WarmPaper.TextOnSelectionSecondary,
        ColorRole.TextOnControl => FlashTokens.Color.ThemePalette.WarmPaper.TextOnControl,
        ColorRole.TextOnControlSecondary => FlashTokens.Color.ThemePalette.WarmPaper.TextOnControlSecondary,
        ColorRole.TextDisabled => FlashTokens.Color.ThemePalette.WarmPaper.TextDisabled,
        ColorRole.StatusDanger => FlashTokens.Color.ThemePalette.WarmPaper.StatusDanger,
        ColorRole.StatusSuccess => FlashTokens.Color.ThemePalette.WarmPaper.StatusSuccess,
        ColorRole.StatusWarning => FlashTokens.Color.ThemePalette.WarmPaper.StatusWarning,
        _ => throw new ArgumentOutOfRangeException(nameof(role)),
    };

    /// <summary>The High Contrast theme's token of <paramref name="role"/>.</summary>
    public static ThemedColor HighContrast(ColorRole role) => role switch
    {
        ColorRole.AccentFill => FlashTokens.Color.ThemePalette.HighContrast.AccentFill,
        ColorRole.AccentFillPressed => FlashTokens.Color.ThemePalette.HighContrast.AccentFillPressed,
        ColorRole.AccentOnFill => FlashTokens.Color.ThemePalette.HighContrast.AccentOnFill,
        ColorRole.AccentText => FlashTokens.Color.ThemePalette.HighContrast.AccentText,
        ColorRole.BgWindow => FlashTokens.Color.ThemePalette.HighContrast.BgWindow,
        ColorRole.BgSidebar => FlashTokens.Color.ThemePalette.HighContrast.BgSidebar,
        ColorRole.BgCard => FlashTokens.Color.ThemePalette.HighContrast.BgCard,
        ColorRole.BgElevated => FlashTokens.Color.ThemePalette.HighContrast.BgElevated,
        ColorRole.FillHover => FlashTokens.Color.ThemePalette.HighContrast.FillHover,
        ColorRole.FillSelected => FlashTokens.Color.ThemePalette.HighContrast.FillSelected,
        ColorRole.FillSelectedElevated => FlashTokens.Color.ThemePalette.HighContrast.FillSelectedElevated,
        ColorRole.FillField => FlashTokens.Color.ThemePalette.HighContrast.FillField,
        ColorRole.FillCode => FlashTokens.Color.ThemePalette.HighContrast.FillCode,
        ColorRole.FillControl => FlashTokens.Color.ThemePalette.HighContrast.FillControl,
        ColorRole.FillKeycap => FlashTokens.Color.ThemePalette.HighContrast.FillKeycap,
        ColorRole.FillControlPressed => FlashTokens.Color.ThemePalette.HighContrast.FillControlPressed,
        ColorRole.StrokeDivider => FlashTokens.Color.ThemePalette.HighContrast.StrokeDivider,
        ColorRole.StrokeControl => FlashTokens.Color.ThemePalette.HighContrast.StrokeControl,
        ColorRole.StrokeOverlay => FlashTokens.Color.ThemePalette.HighContrast.StrokeOverlay,
        ColorRole.StrokeFocus => FlashTokens.Color.ThemePalette.HighContrast.AccentFill,
        ColorRole.TextPrimary => FlashTokens.Color.ThemePalette.HighContrast.TextPrimary,
        ColorRole.TextSecondary => FlashTokens.Color.ThemePalette.HighContrast.TextSecondary,
        ColorRole.TextTertiary => FlashTokens.Color.ThemePalette.HighContrast.TextTertiary,
        ColorRole.TextOnSelection => FlashTokens.Color.ThemePalette.HighContrast.TextOnSelection,
        ColorRole.TextOnSelectionSecondary => FlashTokens.Color.ThemePalette.HighContrast.TextOnSelectionSecondary,
        ColorRole.TextOnControl => FlashTokens.Color.ThemePalette.HighContrast.TextOnControl,
        ColorRole.TextOnControlSecondary => FlashTokens.Color.ThemePalette.HighContrast.TextOnControlSecondary,
        ColorRole.TextDisabled => FlashTokens.Color.ThemePalette.HighContrast.TextDisabled,
        ColorRole.StatusDanger => FlashTokens.Color.ThemePalette.HighContrast.StatusDanger,
        ColorRole.StatusSuccess => FlashTokens.Color.ThemePalette.HighContrast.StatusSuccess,
        ColorRole.StatusWarning => FlashTokens.Color.ThemePalette.HighContrast.StatusWarning,
        _ => throw new ArgumentOutOfRangeException(nameof(role)),
    };
}

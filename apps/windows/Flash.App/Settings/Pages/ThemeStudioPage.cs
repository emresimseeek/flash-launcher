using System.Globalization;
using Flash.App.Look;
using Flash.Design;
using Flash.Kit.Look;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Settings → Theme Studio page: visual <c>.flashtheme</c> custom theme editor with live swatch previews,
/// glass opacity/tint controls, live WCAG 2.1 AA contrast report, 1-click export/import, instant multi-window
/// activation, and the opt-in Root Search Widgets configuration card (off by default).
/// </summary>
internal sealed partial class ThemeStudioPage : UserControl
{
    private readonly ThemeStudioPageModel _model;
    private readonly StackPanel _body = new();
    private string? _importDraft;
    private string? _pluginSlotsDraft;

    public ThemeStudioPage(SettingsPageHost host, ThemeStudioPageModel model)
    {
        _ = host;
        _model = model;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        _body.Children.Clear();
        _body.Children.Add(Title("Theme Studio"));

        _body.Children.Add(SavedThemesCard());

        _body.Children.Add(Heading("Visual Theme Editor"));
        _body.Children.Add(EditorCard());

        _body.Children.Add(Heading("WCAG 2.1 AA Contrast Report"));
        _body.Children.Add(ContrastCard());

        _body.Children.Add(Heading("Import .flashtheme"));
        _body.Children.Add(ImportCard());

        _body.Children.Add(Heading("Root Search Widgets"));
        _body.Children.Add(WidgetsCard());
    }

    private UIElement SavedThemesCard()
    {
        var t = _model.Themes;
        var rows = new List<UIElement>
        {
            Row("Live preview across windows",
                Switch(t.LivePreview, "Live preview across windows", _model.SetLivePreview, "flash.settings.theme_studio.live-preview"),
                _model.ErrorOf("live_preview") is { } lpErr
                    ? Error(lpErr)
                    : Note("Recolors all open Flash windows live as you adjust swatches and glass settings.")),
            Row("Active theme",
                Buttons(
                    Button("New Theme", _model.NewDraft, automationId: "flash.settings.theme_studio.new"),
                    Button("Use Built-in Theme", () => _ = _model.ActivateTheme(""),
                        primary: false, automationId: "flash.settings.theme_studio.reset-builtin")),
                _model.ErrorOf("themes") is { } err
                    ? Error(err)
                    : Note(string.IsNullOrEmpty(t.ActiveThemeId)
                        ? (_model.LastLine ?? "Using curated Flash theme from Settings › General.")
                        : $"Active custom theme: {t.ActiveThemeId}")),
        };

        if (t.Themes.Count == 0)
        {
            rows.Add(Row("Saved themes", Note("None yet"),
                Note("Edit the palette below and click Save or Save & Activate to create your first .flashtheme.")));
        }
        else
        {
            foreach (var item in t.Themes)
            {
                var id = item.Id;
                var isActive = string.Equals(t.ActiveThemeId, id, StringComparison.Ordinal);
                var swatchStrip = ThemeSwatchDots(item.Resolved);
                var actions = Buttons(
                    swatchStrip,
                    Button(isActive ? "Active" : "Activate", () => _ = _model.ActivateTheme(id), primary: !isActive, automationId: $"flash.settings.theme_studio.activate.{id}"),
                    Button("Edit", () => _ = _model.LoadForEdit(id), automationId: $"flash.settings.theme_studio.edit.{id}"),
                    Button("Export", () => _ = _model.ExportTheme(id, copyToClipboard: true), automationId: $"flash.settings.theme_studio.export.{id}"),
                    Button("Remove", () => _ = _model.DeleteTheme(id), automationId: $"flash.settings.theme_studio.delete.{id}"));
                var aaTag = item.PassesAa ? "AA Pass" : "Low Contrast";
                var authorPart = string.IsNullOrWhiteSpace(item.Author) ? "" : $" by {item.Author}";
                rows.Add(Row(item.Name, actions, Note($"{item.Id}.flashtheme · {item.Appearance} · {aaTag}{authorPart}")));
            }
        }
        return Card(rows.ToArray());
    }

    private UIElement EditorCard()
    {
        var draft = _model.Draft;
        var idField = Field(draft.Id, "lowercase-slug", "flash.settings.theme_studio.id");
        var nameField = Field(draft.Name, "Theme display name", "flash.settings.theme_studio.name");
        var authorField = Field(draft.Author, "Optional author", "flash.settings.theme_studio.author");

        var surfaceField = Field(draft.Palette.Surface, "#101622", "flash.settings.theme_studio.surface");
        var elevatedField = Field(draft.Palette.SurfaceElevated, "#192234", "flash.settings.theme_studio.elevated");
        var borderField = Field(draft.Palette.Border, "#31415E", "flash.settings.theme_studio.border");
        var textPrimaryField = Field(draft.Palette.TextPrimary, "#F3F6FC", "flash.settings.theme_studio.text_primary");
        var textSecondaryField = Field(draft.Palette.TextSecondary, "#B2C0D9", "flash.settings.theme_studio.text_secondary");
        var accentField = Field(draft.Palette.Accent, "#529BFF", "flash.settings.theme_studio.accent");
        var dangerField = Field(draft.Palette.StatusDanger ?? "", "#FF6B6B (optional)", "flash.settings.theme_studio.danger");
        var successField = Field(draft.Palette.StatusSuccess ?? "", "#4CD964 (optional)", "flash.settings.theme_studio.success");
        var warningField = Field(draft.Palette.StatusWarning ?? "", "#FFC145 (optional)", "flash.settings.theme_studio.warning");

        var opacityField = Field(draft.Glass.GlassOpacity.ToString("0.00", CultureInfo.InvariantCulture), "0.20–0.95", "flash.settings.theme_studio.glass_opacity");
        var tintField = Field(draft.Glass.TintAlpha.ToString("0.00", CultureInfo.InvariantCulture), "0.00–0.40", "flash.settings.theme_studio.glass_tint");

        var appearanceChoices = Choices("themeAppearance", StudioValues.Appearances, draft.Appearance, v =>
        {
            draft.Appearance = v;
            _ = _model.UpdateDraft(draft, applyLive: true);
        }, "flash.settings.theme_studio.appearance");

        var blurChoices = Choices("themeBlurStyle", StudioValues.BlurStyles, draft.Glass.BlurStyle, v =>
        {
            draft.Glass.BlurStyle = v;
            _ = _model.UpdateDraft(draft, applyLive: true);
        }, "flash.settings.theme_studio.blur");

        ThemeDocument ReadDraft()
        {
            var nextOpacity = ThemeStudioPageModel.TryParseFloat(opacityField.Text, out var op) ? op : draft.Glass.GlassOpacity;
            var nextTint = ThemeStudioPageModel.TryParseFloat(tintField.Text, out var ta) ? ta : draft.Glass.TintAlpha;
            return new ThemeDocument
            {
                Format = StudioValues.ThemeFormat,
                Version = StudioValues.ThemeVersion,
                Id = idField.Text.Trim(),
                Name = nameField.Text.Trim(),
                Author = authorField.Text.Trim(),
                Appearance = CheckedValue(appearanceChoices, StudioValues.Appearances, draft.Appearance),
                Glass = new ThemeGlass
                {
                    GlassOpacity = nextOpacity,
                    TintAlpha = nextTint,
                    BlurStyle = CheckedValue(blurChoices, StudioValues.BlurStyles, draft.Glass.BlurStyle),
                },
                Palette = new ThemePaletteInput
                {
                    Surface = surfaceField.Text.Trim(),
                    SurfaceElevated = elevatedField.Text.Trim(),
                    Border = borderField.Text.Trim(),
                    TextPrimary = textPrimaryField.Text.Trim(),
                    TextSecondary = textSecondaryField.Text.Trim(),
                    Accent = accentField.Text.Trim(),
                    StatusDanger = NullIfBlank(dangerField.Text),
                    StatusSuccess = NullIfBlank(successField.Text),
                    StatusWarning = NullIfBlank(warningField.Text),
                    Overrides = draft.Palette.Overrides,
                },
            };
        }

        return Card(
            Row("Theme slug (ID)", idField, Note("Lowercase letters, digits, hyphens, or underscores (stored as <id>.flashtheme).")),
            Row("Theme name", nameField),
            Row("Author", authorField),
            Row("Appearance polarity", appearanceChoices),
            Row("Surface", SwatchControl(draft.Palette.Surface, surfaceField)),
            Row("Elevated surface", SwatchControl(draft.Palette.SurfaceElevated, elevatedField)),
            Row("Border / divider", SwatchControl(draft.Palette.Border, borderField)),
            Row("Primary text", SwatchControl(draft.Palette.TextPrimary, textPrimaryField)),
            Row("Secondary text", SwatchControl(draft.Palette.TextSecondary, textSecondaryField)),
            Row("Accent", SwatchControl(draft.Palette.Accent, accentField)),
            Row("Status danger", SwatchControl(draft.Palette.StatusDanger, dangerField)),
            Row("Status success", SwatchControl(draft.Palette.StatusSuccess, successField)),
            Row("Status warning", SwatchControl(draft.Palette.StatusWarning, warningField)),
            Row("Glass opacity (0.20–0.95)", opacityField),
            Row("Glass tint alpha (0.00–0.40)", tintField),
            Row("Blur style", blurChoices),
            Row("Actions", Buttons(
                Button("Preview & Check AA", () => _ = _model.UpdateDraft(ReadDraft(), applyLive: true), automationId: "flash.settings.theme_studio.preview"),
                Button("Stop Preview", _model.EndLivePreview, automationId: "flash.settings.theme_studio.stop-preview"),
                Button("Save", () =>
                {
                    if (_model.UpdateDraft(ReadDraft(), applyLive: false))
                    {
                        _ = _model.SaveDraft(activate: false);
                    }
                }, automationId: "flash.settings.theme_studio.save"),
                Button("Save & Activate", () =>
                {
                    if (_model.UpdateDraft(ReadDraft(), applyLive: true))
                    {
                        _ = _model.SaveDraft(activate: true);
                    }
                }, primary: true, automationId: "flash.settings.theme_studio.save-activate")),
                _model.ErrorOf("editor") is { } editorErr ? Error(editorErr) : Note(_model.LastLine ?? "Rust deterministically derives all 31 semantic UI roles from these swatches.")));
    }

    private UIElement ContrastCard()
    {
        var report = _model.Contrast;
        var rows = new List<UIElement>
        {
            Row("Overall WCAG 2.1 AA",
                report.Checks.Count == 0
                    ? Note("Run Preview to evaluate")
                    : report.PassesAa
                        ? Text("Pass (AA)", "SettingsBodyMedium")
                        : Warning("Warning: one or more text pairs are below 4.5:1"),
                Note("Contrast warnings never block creative themes; they help keep text legible across windows.")),
        };
        foreach (var check in report.Checks)
        {
            var ratioText = $"{check.Ratio:0.00}:1 (min {check.MinRatio:0.0}:1)";
            UIElement status = check.Pass
                ? Note($"Pass · {ratioText}")
                : check.Advisory
                    ? Note($"Advisory · {ratioText}")
                    : Warning($"Low · {ratioText}");
            rows.Add(Row(check.Pair, status));
        }
        return Card(rows.ToArray());
    }

    private UIElement ImportCard()
    {
        var jsonField = Field(_importDraft ?? "", "Paste canonical .flashtheme JSON here", "flash.settings.theme_studio.import-json");
        jsonField.TextChanged += (_, _) => _importDraft = jsonField.Text;
        return Card(
            Row("Import JSON", Buttons(
                jsonField,
                Button("Import Theme", () =>
                {
                    if (_model.ImportTheme(_importDraft ?? jsonField.Text))
                    {
                        _importDraft = null;
                    }
                }, automationId: "flash.settings.theme_studio.import-run")),
                _model.ErrorOf("import") is { } importErr
                    ? Error(importErr)
                    : Note("Strictly validated in Rust (max 64 KiB, version 1 schema, reserved built-in IDs refused).")));
    }

    private UIElement WidgetsCard()
    {
        var w = _model.Widgets;
        var rows = new List<UIElement>
        {
            Row("Enable Root Search Widgets",
                Switch(w.Enabled, "Enable Root Search Widgets", on => _ = _model.SetWidgetsEnabled(on), "flash.settings.widgets.enabled"),
                _model.ErrorOf("widgets") is { } err
                    ? Error(err)
                    : Note("Off by default for a minimal launcher. When on, shows a compact strip above empty Root Search (Alt+1..9 or Ctrl+Alt+1..9).")),
            Row("Compact single-row strip",
                Switch(w.Compact, "Compact single-row strip", _model.SetWidgetsCompact, "flash.settings.widgets.compact")),
            Row("Show shortcut badges",
                Switch(w.ShowShortcuts, "Show shortcut badges", _model.SetWidgetsShowShortcuts, "flash.settings.widgets.shortcuts")),
        };

        var enabledOrder = w.Order.ToList();
        var orderedDisplay = new List<string>(enabledOrder);
        foreach (var (id, _) in StudioValues.BuiltinWidgets)
        {
            if (!orderedDisplay.Contains(id, StringComparer.Ordinal))
            {
                orderedDisplay.Add(id);
            }
        }

        foreach (var id in orderedDisplay)
        {
            var widgetId = id;
            var isEnabled = enabledOrder.Contains(widgetId, StringComparer.Ordinal);
            var index = enabledOrder.IndexOf(widgetId);
            var controls = new List<UIElement>
            {
                Switch(isEnabled, StudioValues.WidgetLabel(widgetId), _ => _ = _model.ToggleWidget(widgetId), $"flash.settings.widgets.toggle.{widgetId}"),
            };
            if (isEnabled)
            {
                var up = Button("Up", () => _ = _model.MoveWidget(widgetId, -1), automationId: $"flash.settings.widgets.up.{widgetId}");
                up.IsEnabled = index > 0;
                var down = Button("Down", () => _ = _model.MoveWidget(widgetId, 1), automationId: $"flash.settings.widgets.down.{widgetId}");
                down.IsEnabled = index < enabledOrder.Count - 1;
                controls.Add(up);
                controls.Add(down);
            }
            var caption = isEnabled ? $"Slot {index + 1}" : "Hidden";
            rows.Add(Row(StudioValues.WidgetLabel(widgetId), Buttons(controls.ToArray()), Note(caption)));
        }

        var pluginField = Field(_pluginSlotsDraft ?? _model.PluginSlotsText, "Optional plugin IDs (comma-separated)", "flash.settings.widgets.plugin-slots");
        pluginField.TextChanged += (_, _) => _pluginSlotsDraft = pluginField.Text;
        rows.Add(Row("Plugin widget slots", Buttons(
            pluginField,
            Button("Save Slots", () =>
            {
                if (_model.SetPluginSlots(_pluginSlotsDraft ?? pluginField.Text))
                {
                    _pluginSlotsDraft = null;
                }
            }, automationId: "flash.settings.widgets.plugin-slots-save")),
            Note("Pin installed plugin IDs into extra widget slots (up to 9 total widgets).")));

        return Card(rows.ToArray());
    }

    private static UIElement SwatchControl(string? hex, TextBox field)
    {
        var panel = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
        };
        if (CustomThemePalette.TryParseHex(hex, out var rgb))
        {
            var dot = new Ellipse
            {
                Width = FlashTokens.Settings.SwatchSize,
                Height = FlashTokens.Settings.SwatchSize,
                Fill = TokenColor.Brush(rgb),
            };
            AutomationProperties.SetName(dot, hex ?? "");
            panel.Children.Add(dot);
        }
        panel.Children.Add(field);
        return panel;
    }

    private static UIElement ThemeSwatchDots(ResolvedPalette resolved)
    {
        var strip = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
        };
        var palette = resolved.ToCustomPalette();
        foreach (var role in new[] { ColorRole.BgWindow, ColorRole.BgElevated, ColorRole.AccentFill, ColorRole.TextPrimary })
        {
            strip.Children.Add(new Ellipse
            {
                Width = FlashTokens.Settings.SwatchSize,
                Height = FlashTokens.Settings.SwatchSize,
                Fill = TokenColor.Brush(palette.Rgb(role)),
            });
        }
        return strip;
    }

    private static string? NullIfBlank(string? text) =>
        string.IsNullOrWhiteSpace(text) ? null : text.Trim();
}

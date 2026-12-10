using System.Runtime.CompilerServices;
using System.Text.RegularExpressions;
using System.Xml;
using System.Xml.Linq;

namespace Flash.Kit.Tests;

/// <summary>
/// The look comes only from the design tokens. A text scan of the app's XAML and C# catches a literal
/// colour, size, radius or font before it ships; it cannot see what WinUI's own styles inject, which the
/// real-app bounds step measures instead.
/// </summary>
public sealed partial class DesignLiteralScanTests
{
    private const string WinFx = "http://schemas.microsoft.com/winfx/2006/xaml";

    // The one file that may draw from the icon font, relative to apps/windows as the scan names files.
    private const string RowIconFile = "Flash.App/Look/RowIconView.cs";

    private static readonly HashSet<string> _brushProperties =
    [
        "Foreground", "Background", "BorderBrush", "Fill", "Stroke", "SelectionHighlightColor",
        "FocusVisualPrimaryBrush", "FocusVisualSecondaryBrush", "PlaceholderForeground",
    ];

    private static readonly HashSet<string> _sizeProperties =
    [
        "Width", "Height", "MinWidth", "MinHeight", "MaxWidth", "MaxHeight", "Margin", "Padding", "Spacing",
        "RowSpacing", "ColumnSpacing", "BorderThickness", "LineHeight", "Opacity", "CharacterSpacing",
        "StrokeThickness", "FocusVisualPrimaryThickness", "FocusVisualSecondaryThickness", "FocusVisualMargin",
        "Canvas.Left", "Canvas.Top", "Translation", "DecodePixelWidth", "DecodePixelHeight",
        "HorizontalOffset", "VerticalOffset", "OpenPaneLength", "CompactPaneLength", "ExpandedModeThresholdWidth",
        "CompactModeThresholdWidth", "PreferredMinimumWidth", "PreferredMinimumHeight",
    ];

    private static readonly HashSet<string> _fontProperties = ["FontSize", "FontWeight", "FontFamily"];

    // Value types whose element content would be a design value written inline.
    private static readonly HashSet<string> _valueElements =
    [
        "Double", "Thickness", "CornerRadius", "Color", "SolidColorBrush", "FontWeight", "FontFamily", "GridLength", "Int32",
    ];

    [Fact]
    public void AppUiHasNoLiteralDesignValues()
    {
        var failures = new List<string>();
        foreach (var file in AppFiles("*.xaml"))
        {
            failures.AddRange(ScanXaml(Relative(file), File.ReadAllText(file)));
        }
        foreach (var file in AppFiles("*.cs"))
        {
            failures.AddRange(ScanCode(Relative(file), File.ReadAllText(file)));
        }
        Assert.True(failures.Count == 0, string.Join('\n', failures));
    }

    [Theory]
    [InlineData("LauncherWindow.xaml", "<TextBox FontSize=\"14\" />")]
    [InlineData("LauncherWindow.xaml", "<Grid Background=\"#FF0000\" />")]
    [InlineData("LauncherWindow.xaml", "<Grid Opacity=\"0.5\" />")]
    [InlineData("LauncherWindow.xaml", "<Grid Background=\"{StaticResource FlashBgWindowBrush}\" />")]
    [InlineData("LauncherWindow.xaml", "<SolidColorBrush Color=\"{ThemeResource FlashTextPrimaryColor}\" />")]
    [InlineData("LauncherWindow.xaml", "<Grid Background=\"{ThemeResource TextControlBackground}\" />")]
    [InlineData("LauncherWindow.xaml", "<Border CornerRadius=\"4\" />")]
    [InlineData("LauncherWindow.xaml", "<Border Padding=\"{ThemeResource TextControlThemePadding}\" />")]
    [InlineData("LauncherWindow.xaml", "<Grid><Grid.RowDefinitions><RowDefinition Height=\"38\" /></Grid.RowDefinitions></Grid>")]
    [InlineData("LauncherWindow.xaml", "<Style TargetType=\"TextBox\"><Setter Property=\"Padding\" Value=\"8\" /></Style>")]
    [InlineData("LauncherWindow.xaml", "<Path Data=\"M 0,0 L 1,1\" />")]
    [InlineData("LauncherWindow.xaml", "<Path Fill=\"{TemplateBinding Foreground}\" />")]
    [InlineData("Look/FlashMark.xaml", "<Path Fill=\"#FF000000\" Data=\"M 0,0 L 1,1\" />")]
    [InlineData("App.xaml", "<x:Double x:Key=\"Gap\">8</x:Double>")]
    [InlineData("Settings/Pages/GeneralPage.xaml", "<TextBlock FontSize=\"14\" />")]
    [InlineData("Actions/ActionsPanel.xaml", "<Border Background=\"#FFFFFF\" />")]
    [InlineData("Settings/SettingsWindow.xaml", "<ListView Width=\"230\" />")]
    [InlineData("Settings/SettingsWindow.xaml", "<NavigationView OpenPaneLength=\"230\" />")]
    [InlineData("Settings/SettingsWindow.xaml", "<NavigationView CompactModeThresholdWidth=\"640\" />")]
    [InlineData("Settings/SettingsWindow.xaml", "<ContentDialog MinWidth=\"320\" />")]
    [InlineData("Settings/SettingsWindow.xaml", "<FontIcon Glyph=\"&#xE713;\" />")]
    [InlineData("Look/PluginMetricStyles.xaml", "<Style TargetType=\"FontIcon\"><Setter Property=\"Glyph\" Value=\"&#xE713;\" /></Style>")]
    [InlineData("Look/PluginMetricStyles.xaml", "<Style TargetType=\"FontIcon\"><Setter Property=\"Glyph\" Value=\"{StaticResource FlashSomeGlyph}\" /></Style>")]
    public void LiteralXamlFails(string file, string xaml) => Assert.NotEmpty(ScanXaml(file, Wrap(xaml)));

    [Theory]
    [InlineData("Launcher/Layout.cs", "Panel.Margin = new Thickness(8);")]
    [InlineData("Launcher/Layout.cs", "Panel.Opacity = 0.5;")]
    [InlineData("Launcher/Layout.cs", "var c = Microsoft.UI.Colors.Red;")]
    [InlineData("Launcher/Layout.cs", "var b = new SolidColorBrush(c);")]
    [InlineData("Launcher/Layout.cs", "var c = Color.FromArgb(255, 1, 2, 3);")]
    [InlineData("Launcher/Layout.cs", "Query.FontSize = 14;")]
    [InlineData("Launcher/Layout.cs", "var f = new FontFamily(\"Segoe UI\");")]
    [InlineData("Launcher/LauncherLayout.cs", "public static double Gap => 4;")]
    [InlineData("Settings/SettingsLayout.cs", "public const double Gap = 16;")]
    [InlineData("Settings/SettingsWindow.xaml.cs", "Pages.Padding = new Thickness(16);")]
    [InlineData("Launcher/ActionsPanelLayout.cs", "public const double Width = 350;")]
    [InlineData("Look/TokenColor.cs", "Color.FromArgb(0xFF, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb); Color.FromArgb(0xFF, 0, 0, 0);")]
    [InlineData("Look/TokenColor.cs", "Color.FromArgb(0x80, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);")]
    [InlineData("Settings/WindowGlue.cs", "presenter.PreferredMinimumWidth = 720;")]
    [InlineData("Settings/WindowGlue.cs", "window.AppWindow.MoveAndResize(new RectInt32(0, 0, 800, 600));")]
    [InlineData("Settings/WindowGlue.cs", "window.AppWindow.Resize(new SizeInt32(800, 600));")]
    [InlineData("Settings/SettingsPages.cs", "var icon = new FontIcon { Glyph = \"\\uE713\" };")]
    [InlineData("Settings/SettingsPages.cs", "icon.Glyph = \"\\uE713\";")]
    [InlineData("Flash.App/Look/RowIconView.cs", "icon.Glyph = \"\\uE713\";")]
    [InlineData("Flash.App/Look/RowIconView.cs", "var a = new FontIcon(); var b = new FontIcon();")]
    [InlineData("Flash.App/Look/RowIconView.cs", "var icon = new PathIcon(); var font = new FontIcon();")]
    [InlineData("Flash.App/Look/RowIconView.cs", "_icon = new FontIcon(); FontIcon other = new();")]
    [InlineData("Flash.App/Look/RowIconView.cs", "_icon = new FontIcon(); var other = (FontIcon)Activator.CreateInstance(typeof(FontIcon))!;")]
    [InlineData("Flash.App/Launcher/PluginMetricViews.cs", "var icon = new FontIcon();")]
    [InlineData("Flash.App/Launcher/PluginMetricViews.cs", "FontIcon icon = new();")]
    [InlineData("Flash.App/Launcher/PluginMetricViews.cs", "private readonly FontIcon _icon;")]
    [InlineData("Other/Look/RowIconView.cs", "_icon = new FontIcon();")]
    public void LiteralCodeFails(string file, string code) => Assert.NotEmpty(ScanCode(file, code));

    [Theory]
    [InlineData("Flash.App/Look/RowIconView.cs", "_icon = new FontIcon { Visibility = Visibility.Collapsed }; _icon.Glyph = icon.Glyph;")]
    [InlineData("Flash.App/Look/RowIconView.cs", "    private readonly FontIcon _icon;\n    _icon = new FontIcon();")]
    public void TokenCodePasses(string file, string code) => Assert.Empty(ScanCode(file, code));

    [Theory]
    [InlineData("LauncherWindow.xaml", "<Grid Background=\"{ThemeResource FlashBgWindowBrush}\" Padding=\"0\" Width=\"{StaticResource FlashLauncherWidth}\" />")]
    [InlineData("LauncherWindow.xaml", "<TextBox ContextFlyout=\"{x:Null}\" FontSize=\"{StaticResource FlashFontSizeSearch}\" />")]
    [InlineData("LauncherWindow.xaml", "<Grid><Grid.ColumnDefinitions><ColumnDefinition Width=\"Auto\" /><ColumnDefinition Width=\"*\" /></Grid.ColumnDefinitions></Grid>")]
    [InlineData("App.xaml", "<Style TargetType=\"TextBox\"><Setter Property=\"FontFamily\" Value=\"{StaticResource FlashFontFamilyUi}\" /></Style>")]
    [InlineData("Look/PluginMetricStyles.xaml", "<Style TargetType=\"FontIcon\"><Setter Property=\"Foreground\" Value=\"{ThemeResource FlashTextSecondaryBrush}\" /></Style>")]
    [InlineData("Look/FlashMark.xaml", "<Path Stretch=\"Uniform\" Fill=\"{TemplateBinding Foreground}\" Data=\"M 0,0 L 1,1\" />")]
    public void TokenXamlPasses(string file, string xaml) => Assert.Empty(ScanXaml(file, Wrap(xaml)));

    [Fact]
    public void AppXamlUsesOnlyExistingTokenKeys()
    {
        var tokens = TokenKeys();
        var failures = new List<string>();
        foreach (var file in AppFiles("*.xaml"))
        {
            var lines = File.ReadAllLines(file);
            for (var i = 0; i < lines.Length; i++)
            {
                foreach (Match m in TokenReference().Matches(lines[i]))
                {
                    var key = m.Groups[1].Value;
                    if (key.EndsWith("Brush", StringComparison.Ordinal))
                    {
                        foreach (var theme in new[] { "Light", "Dark", "HighContrast" })
                        {
                            if (!tokens.Themes[theme].Contains(key))
                            {
                                failures.Add($"{Relative(file)}:{i + 1}: {key} is not in the {theme} dictionary");
                            }
                        }
                    }
                    else if (!tokens.Plain.Contains(key))
                    {
                        failures.Add($"{Relative(file)}:{i + 1}: {key} is not a token key");
                    }
                }
            }
        }
        Assert.True(failures.Count == 0, string.Join('\n', failures));
    }

    [Fact]
    public void EveryAliasedWinUiKeyIsDefinedInAllThreeThemes()
    {
        var failures = new List<string>();
        foreach (var file in new[] { "App.xaml", Path.Combine("Look", "SettingsStyles.xaml") })
        {
            var doc = XDocument.Load(Path.Combine(AppRoot(), "Flash.App", file), LoadOptions.SetLineInfo);
            foreach (var themes in doc.Descendants().Where(e => e.Name.LocalName == "ResourceDictionary.ThemeDictionaries"))
            {
                var byTheme = themes.Elements().ToDictionary(d => (string?)d.Attribute(XName.Get("Key", WinFx)) ?? "", Keys);
                var all = byTheme.Values.SelectMany(k => k).ToHashSet();
                foreach (var theme in new[] { "Light", "Dark", "HighContrast" })
                {
                    var keys = byTheme.GetValueOrDefault(theme) ?? [];
                    failures.AddRange(all.Except(keys).Select(k => $"{file}: {k} is missing from the {theme} dictionary"));
                }
            }
            // An alias outside the theme dictionaries would keep one brush in every theme, high contrast included.
            var resources = doc.Root!.Name.LocalName == "ResourceDictionary"
                ? doc.Root.Elements()
                : doc.Descendants().Where(e => e.Name.LocalName == "Application.Resources").Elements().Elements();
            failures.AddRange(resources
                .Where(e => e.Name.LocalName is "SolidColorBrush" or "StaticResource")
                .Select(e => $"{file}:{((IXmlLineInfo)e).LineNumber}: a brush alias outside the theme dictionaries"));
        }
        Assert.True(failures.Count == 0, string.Join('\n', failures));
    }

    private static HashSet<string> Keys(XElement dictionary) =>
        dictionary.Elements().Select(e => (string?)e.Attribute(XName.Get("Key", WinFx))).OfType<string>().ToHashSet();

    private static (HashSet<string> Plain, Dictionary<string, HashSet<string>> Themes) TokenKeys()
    {
        var root = Path.Combine(AppRoot(), "..", "..", "design", "generated", "FlashTokens.xaml");
        var doc = XDocument.Load(root);
        var themes = doc.Root!.Elements().Where(e => e.Name.LocalName == "ResourceDictionary.ThemeDictionaries")
            .Elements().ToDictionary(d => (string)d.Attribute(XName.Get("Key", WinFx))!, Keys);
        var plain = Keys(doc.Root!);
        plain.UnionWith(Keys(XDocument.Load(Path.Combine(AppRoot(), "Flash.App", "Look", "FlashMark.xaml")).Root!));
        return (plain, themes);
    }

    private static string Wrap(string xaml) =>
        $"<ResourceDictionary xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" xmlns:x=\"{WinFx}\">{xaml}</ResourceDictionary>";

    /// <summary>Every rule broken in one XAML file, as "file:line: text".</summary>
    internal static List<string> ScanXaml(string file, string text)
    {
        var mark = file.Replace('\\', '/').EndsWith("Look/FlashMark.xaml", StringComparison.Ordinal);
        var failures = new List<string>();
        var doc = XDocument.Parse(text, LoadOptions.SetLineInfo);
        foreach (var element in doc.Descendants())
        {
            var line = ((IXmlLineInfo)element).LineNumber;
            var name = element.Name.LocalName;
            // Glyphs come from the Symbol enum by name; a glyph code or an icon font is a design value.
            if (name is "FontIcon" or "PathIcon" || element.Attribute("Glyph") is not null)
            {
                failures.Add($"{file}:{line}: {name} draws a glyph outside the Symbol enum");
            }
            if (name == "Setter" && (string?)element.Attribute("Property") == "Glyph")
            {
                failures.Add($"{file}:{line}: a style sets a glyph outside the Symbol enum");
            }
            if (_valueElements.Contains(name) && !element.HasElements && element.Value.Trim().Length > 0)
            {
                failures.Add($"{file}:{line}: {name} written inline");
            }
            if (name == "Setter" && (string?)element.Attribute("Property") is { } property && (string?)element.Attribute("Value") is { } value)
            {
                Check(failures, file, line, element, property, value, mark);
            }
            foreach (var attribute in element.Attributes())
            {
                if (attribute.IsNamespaceDeclaration || attribute.Name.NamespaceName.Length > 0 || name == "Setter")
                {
                    continue;
                }
                Check(failures, file, line, element, attribute.Name.LocalName, attribute.Value, mark);
            }
        }
        return failures;
    }

    private static void Check(List<string> failures, string file, int line, XElement element, string property, string value, bool mark)
    {
        var at = $"{file}:{line}: {property}=\"{value}\"";
        if (HexColour().IsMatch(value))
        {
            failures.Add($"{at}: a hex colour");
        }
        if (ColourKey().IsMatch(value))
        {
            // In high contrast those keys are snapshots of the system colours; only the brushes follow it.
            failures.Add($"{at}: a Flash colour key; use its brush");
        }
        if (property is "Data" or "Geometry" or "Figures")
        {
            if (!mark)
            {
                failures.Add($"{at}: a path outside FlashMark.xaml");
            }
            return;
        }
        if (_brushProperties.Contains(property))
        {
            // The mark's geometry is generated and filled by whoever uses it, always with a token brush.
            var markFill = mark && element.Name.LocalName == "Path" && property == "Fill" && value == "{TemplateBinding Foreground}";
            if (!markFill && !ThemeBrush().IsMatch(value) && !Bound(value) && value != "{x:Null}")
            {
                failures.Add($"{at}: not a Flash brush as a theme resource");
            }
        }
        else if (property == "Color")
        {
            if (!Bound(value))
            {
                failures.Add($"{at}: a colour not bound from code");
            }
        }
        else if (property == "CornerRadius" || _fontProperties.Contains(property))
        {
            if (!StaticToken().IsMatch(value) && !Bound(value))
            {
                failures.Add($"{at}: not a Flash token");
            }
        }
        else if (_sizeProperties.Contains(property)
            || (property == "Height" && element.Name.LocalName == "RowDefinition")
            || (property == "Width" && element.Name.LocalName == "ColumnDefinition"))
        {
            var definition = element.Name.LocalName is "RowDefinition" or "ColumnDefinition";
            var allowed = Zero().IsMatch(value) || value == "Auto" || StaticToken().IsMatch(value) || Bound(value)
                || value.StartsWith("{TemplateBinding ", StringComparison.Ordinal)
                || (definition && Star().IsMatch(value));
            if (!allowed)
            {
                failures.Add($"{at}: not a Flash token");
            }
        }
    }

    private static bool Bound(string value) => value.StartsWith("{x:Bind ", StringComparison.Ordinal);

    /// <summary>Every rule broken in one C# file, as "file:line: text".</summary>
    internal static List<string> ScanCode(string file, string text)
    {
        var name = file.Replace('\\', '/');
        var layout = name.EndsWith("Launcher/LauncherLayout.cs", StringComparison.Ordinal)
            || name.EndsWith("Launcher/ActionsPanelLayout.cs", StringComparison.Ordinal)
            || name.EndsWith("Settings/SettingsLayout.cs", StringComparison.Ordinal);
        var tokenColor = name.EndsWith("Look/TokenColor.cs", StringComparison.Ordinal);
        // A plugin row's semantic icon reaches past the Symbol enum, so one view draws it from the icon font,
        // with its glyph from the Kit's table.
        var rowIcon = name == RowIconFile;
        var fontIcons = 0;
        var failures = new List<string>();
        var fromArgb = 0;
        var lines = text.Split('\n');
        for (var i = 0; i < lines.Length; i++)
        {
            var code = LineComment().Replace(lines[i], "");
            var at = $"{file}:{i + 1}: {code.Trim()}";
            fromArgb += FromArgb().Matches(code).Count;
            if (rowIcon)
            {
                // Only the field and its one constructor; any other mention would be a second icon.
                fontIcons += NewFontIcon().Matches(code).Count;
                code = NewFontIcon().Replace(FontIconField().Replace(code, ""), "");
            }
            if (FontIconWord().IsMatch(code))
            {
                failures.Add($"{at}: a FontIcon outside the one row icon field and constructor in {RowIconFile}");
            }
            if (tokenColor)
            {
                foreach (Match m in Number().Matches(code))
                {
                    if (m.Value is not ("0xFF" or "16" or "8"))
                    {
                        failures.Add($"{at}: {m.Value} is not the opaque alpha or an unpacking shift");
                    }
                }
                continue;
            }
            if (layout && Number().IsMatch(code))
            {
                failures.Add($"{at}: a number in the layout; only token expressions belong there");
            }
            if (FromArgb().IsMatch(code) || CodeColour().IsMatch(code))
            {
                failures.Add($"{at}: a colour written in code");
            }
            if (NewThickness().Match(code) is { Success: true } t && NonZero().IsMatch(t.Groups[1].Value))
            {
                failures.Add($"{at}: a Thickness from numbers");
            }
            if (NewCornerRadius().Match(code) is { Success: true } c && NonZero().IsMatch(c.Groups[1].Value))
            {
                failures.Add($"{at}: a CornerRadius from numbers");
            }
            if (code.Contains("new FontFamily(\"", StringComparison.Ordinal))
            {
                failures.Add($"{at}: a font family written in code");
            }
            if (SizeAssignment().Match(code) is { Success: true } s && NonZero().IsMatch(s.Groups[2].Value))
            {
                failures.Add($"{at}: a number assigned to {s.Groups[1].Value}");
            }
            if (WindowGeometry().Match(code) is { Success: true } g && NonZero().IsMatch(g.Groups[2].Value))
            {
                failures.Add($"{at}: a window {g.Groups[1].Value} from numbers");
            }
            if (CodeGlyph().IsMatch(code))
            {
                failures.Add($"{at}: a glyph outside the Symbol enum");
            }
        }
        if (tokenColor && fromArgb != 1)
        {
            failures.Add($"{file}: {fromArgb} Color.FromArgb calls; the one conversion is the only one allowed");
        }
        if (rowIcon && fontIcons != 1)
        {
            failures.Add($"{file}: {fontIcons} icon font elements; the one row icon is the only one allowed");
        }
        return failures;
    }

    private static IEnumerable<string> AppFiles(string pattern) =>
        new[] { "Flash.App", "Flash.Kit" }
            .SelectMany(p => Directory.EnumerateFiles(Path.Combine(AppRoot(), p), pattern, SearchOption.AllDirectories))
            .Where(f => !f.Contains($"{Path.DirectorySeparatorChar}bin{Path.DirectorySeparatorChar}", StringComparison.Ordinal)
                && !f.Contains($"{Path.DirectorySeparatorChar}obj{Path.DirectorySeparatorChar}", StringComparison.Ordinal));

    private static string Relative(string file) => Path.GetRelativePath(AppRoot(), file).Replace('\\', '/');

    // The scan reads the sources, not the build output: apps/windows, from this file's own place.
    private static string AppRoot([CallerFilePath] string self = "") => Path.GetFullPath(Path.Combine(Path.GetDirectoryName(self)!, ".."));

    [GeneratedRegex(@"^#[0-9A-Fa-f]{3}([0-9A-Fa-f]{3}([0-9A-Fa-f]{2})?)?$")]
    private static partial Regex HexColour();

    [GeneratedRegex(@"\bFlash\w*Color\b")]
    private static partial Regex ColourKey();

    [GeneratedRegex(@"^\{ThemeResource Flash\w*Brush\}$")]
    private static partial Regex ThemeBrush();

    [GeneratedRegex(@"^\{StaticResource Flash\w+\}$")]
    private static partial Regex StaticToken();

    [GeneratedRegex(@"^0(\s*,\s*0)*$")]
    private static partial Regex Zero();

    [GeneratedRegex(@"^(\d+(\.\d+)?)?\*$")]
    private static partial Regex Star();

    [GeneratedRegex(@"\{(?:StaticResource|ThemeResource)\s+(Flash\w+)\}")]
    private static partial Regex TokenReference();

    [GeneratedRegex(@"(^|\s)//.*$")]
    private static partial Regex LineComment();

    [GeneratedRegex(@"\bColor\.FromArgb\s*\(")]
    private static partial Regex FromArgb();

    [GeneratedRegex(@"\bColors\.|\bnew\s+SolidColorBrush\s*\(|\bnew\s+(Windows\.UI\.)?Color\s*[({]")]
    private static partial Regex CodeColour();

    [GeneratedRegex(@"\bnew\s+Thickness\s*\(([^)]*)\)")]
    private static partial Regex NewThickness();

    [GeneratedRegex(@"\bnew\s+CornerRadius\s*\(([^)]*)\)")]
    private static partial Regex NewCornerRadius();

    [GeneratedRegex(@"\b(Width|Height|MinWidth|MinHeight|MaxWidth|MaxHeight|Margin|Padding|Spacing|RowSpacing|ColumnSpacing|BorderThickness|LineHeight|Opacity|CharacterSpacing|StrokeThickness|FontSize|Translation|DecodePixelWidth|DecodePixelHeight|OpenPaneLength|CompactPaneLength|ExpandedModeThresholdWidth|CompactModeThresholdWidth|PreferredMinimumWidth|PreferredMinimumHeight)\s*=\s*(-?[\d.]+)")]
    private static partial Regex SizeAssignment();

    [GeneratedRegex(@"\b(MoveAndResize|Resize|Move)\s*\(\s*new\s+(?:RectInt32|SizeInt32|PointInt32)\s*\(([^)]*)\)")]
    private static partial Regex WindowGeometry();

    [GeneratedRegex(@"\bnew\s+(FontIcon|PathIcon)\b|\bGlyph\s*=\s*""")]
    private static partial Regex CodeGlyph();

    [GeneratedRegex(@"\bnew\s+FontIcon\b")]
    private static partial Regex NewFontIcon();

    [GeneratedRegex(@"\bFontIcon\b")]
    private static partial Regex FontIconWord();

    [GeneratedRegex(@"^\s*private\s+readonly\s+FontIcon\s+_\w+\s*;\s*$")]
    private static partial Regex FontIconField();

    [GeneratedRegex(@"(?<![\w.])(0x[0-9A-Fa-f]+|\d+(\.\d+)?)(?![\w.])")]
    private static partial Regex Number();

    [GeneratedRegex(@"(?<![\w.])(0x0*[1-9A-Fa-f][0-9A-Fa-f]*|0*[1-9]\d*(\.\d+)?|0?\.\d*[1-9]\d*)(?![\w.])")]
    private static partial Regex NonZero();
}

using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>Appearance: theme gallery, accent swatches, surface/Theme Studio link, launcher sizing and chrome.</summary>
internal sealed partial class AppearancePage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly AppearancePageModel _model;
    private readonly StackPanel _body = new();

    public AppearancePage(SettingsPageHost host, AppearancePageModel model)
    {
        _host = host;
        _model = model;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        _body.Children.Clear();

        var studioNote = string.IsNullOrEmpty(_model.ActiveCustomThemeId)
            ? "Customize glass opacity, blur style and palettes in Theme Studio."
            : $"Active custom theme: {_model.ActiveCustomThemeId}";
        _body.Children.Add(Card(
            AppearancePicker.ThemeRow(_model, Error(_model.ErrorOf(AppearancePageModel.ThemeControl))),
            AppearancePicker.AccentRow(_model, Error(_model.ErrorOf(AppearancePageModel.AccentControl))),
            Row("Surface & custom themes",
                Button("Open Theme Studio", () => _host.ShowPage?.Invoke(SettingsTarget.ThemeStudioPage), automationId: "flash.settings.appearance.theme-studio"),
                Note(studioNote))));

        _body.Children.Add(Heading("Launcher Sizing & Chrome"));
        _body.Children.Add(Card(
            Row("Window size",
                Choices("windowsize", GeneralPageModel.WindowSizes, _model.WindowSize, _model.SetWindowSize, "flash.settings.window-size"),
                Error(_model.ErrorOf(AppearancePageModel.WindowSizeControl))),
            Row("Empty window density",
                Choices("mode", new (string, string)[] { ("expanded", "Expanded"), ("compact", "Compact") }, _model.WindowMode, _model.SetWindowMode, "flash.settings.window-mode"),
                Error(_model.ErrorOf(AppearancePageModel.ModeControl))),
            Row("Emoji skin tone",
                SkinToneRow(),
                Error(_model.ErrorOf(AppearancePageModel.SkinToneControl)))));
    }

    private StackPanel SkinToneRow()
    {
        var tones = EmojiGrid.SkinTones;
        var options = new List<(string, string)>();
        foreach (var tone in tones)
        {
            options.Add((tone.Value, tone.Sample));
        }
        var row = Choices("skintone", options, _model.EmojiSkinTone, _model.SetEmojiSkinTone, "flash.settings.skin-tone");
        row.Spacing = FlashTokens.Space.Xs;
        for (var i = 0; i < row.Children.Count && i < tones.Count; i++)
        {
            if (row.Children[i] is RadioButton pill)
            {
                pill.Width = FlashTokens.Settings.TonePillSize;
                pill.Height = FlashTokens.Settings.TonePillSize;
                pill.Padding = new Thickness(0);
                pill.FontSize = FlashTokens.Emoji.PreviewGlyphSize;
                AutomationProperties.SetAutomationId(pill, $"flash.settings.skin-tone.{tones[i].Value}");
                AutomationProperties.SetName(pill, tones[i].Title);
                ToolTipService.SetToolTip(pill, tones[i].Title);
            }
        }
        return row;
    }
}

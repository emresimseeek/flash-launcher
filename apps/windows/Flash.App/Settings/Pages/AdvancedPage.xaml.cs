using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>Advanced: learning, the calculator separator, developer mode and the folders.</summary>
internal sealed partial class AdvancedPage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly AdvancedPageModel _model;

    public AdvancedPage(SettingsPageHost host, AdvancedPageModel model)
    {
        _host = host;
        _model = model;
        InitializeComponent();
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        Body.Children.Clear();
        Body.Children.Add(Title("Advanced"));
        Body.Children.Add(Card(
            Row("Learn from what I open", Switch(_model.Learning, "Learn from what I open", _model.SetLearning), Error(_model.ErrorOf("learning"))),
            Row("Calculator decimal separator", Choices("separator", new (string, string)[] { ("auto", "Automatic"), (".", "Dot"), (",", "Comma") }, _model.DecimalSeparator, _model.SetDecimalSeparator), Error(_model.ErrorOf("separator"))),
            Row("Developer mode", Switch(_model.DeveloperMode, "Developer mode", _model.SetDeveloperMode), Error(_model.ErrorOf("developer")))));
        Body.Children.Add(Heading("Files"));
        Body.Children.Add(Card(
            Row("Log folder", Button("Open Log Folder", _model.OpenLogFolder)),
            Row("Settings folder", Button("Open Settings Folder", _model.OpenSettingsFolder)),
            Row("Settings file", Button("Open Settings File", _model.OpenConfig), Error(_model.ErrorOf("config")))));
    }
}

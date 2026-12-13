using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>Advanced: learning, the calculator separator, developer mode, the web panel's data and the folders.</summary>
internal sealed partial class AdvancedPage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly AdvancedPageModel _model;
    private readonly Func<Task<string?>>? _pickFolder;
    private readonly Func<Task<string?>>? _pickFile;

    public AdvancedPage(
        SettingsPageHost host,
        AdvancedPageModel model,
        Func<Task<string?>>? pickFolder = null,
        Func<Task<string?>>? pickFile = null)
    {
        _host = host;
        _model = model;
        _pickFolder = pickFolder;
        _pickFile = pickFile;
        InitializeComponent();
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        model.Ergonomics.Changed += () => DispatcherQueue.TryEnqueue(Build);
        model.BackupSync.Changed += () => DispatcherQueue.TryEnqueue(Build);
        model.Migrator.Changed += () => DispatcherQueue.TryEnqueue(Build);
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
        Body.Children.Add(Heading("Migrate from Another Launcher (30-Second Switch)"));
        Body.Children.Add(MigratorSection.ImportCard(_model.Migrator, _pickFile));
        Body.Children.Add(Heading("Scheduled Encrypted Backups"));
        Body.Children.Add(BackupSyncSection.EncryptedBackupsCard(_model.BackupSync, _pickFolder));
        Body.Children.Add(Heading("BYO-Folder Sync"));
        Body.Children.Add(BackupSyncSection.ByoFolderSyncCard(_model.BackupSync, _pickFolder));
        Body.Children.Add(Heading("Cloud Sync Encryption (E2EE)"));
        Body.Children.Add(BackupSyncSection.CloudE2eeCard(_model.BackupSync));
        Body.Children.Add(Heading("Hyper Key"));
        Body.Children.Add(ErgonomicsSections.HyperCard(_model.Ergonomics));
        Body.Children.Add(Heading("Auto-Quit"));
        Body.Children.Add(ErgonomicsSections.AutoQuitCard(_model.Ergonomics));
        Body.Children.Add(Heading("Paste Keys"));
        Body.Children.Add(ErgonomicsSections.PasteCard(_model.Ergonomics));
        Body.Children.Add(Heading("Window Management"));
        Body.Children.Add(ErgonomicsSections.WindowsCard(_model.Ergonomics));
        Body.Children.Add(Heading("Notes & Tasks"));
        Body.Children.Add(ErgonomicsSections.NotesCard(_model.Ergonomics));
        Body.Children.Add(Heading("Web Panel"));
        Body.Children.Add(Card(WebRows()));
        Body.Children.Add(Heading("Files"));
        Body.Children.Add(Card(
            Row("Log folder", Button("Open Log Folder", _model.OpenLogFolder)),
            Row("Settings folder", Button("Open Settings Folder", _model.OpenSettingsFolder)),
            Row("Settings file", Button("Open Settings File", _model.OpenConfig), Error(_model.ErrorOf("config")))));
    }

    // The Mac's Web Panel group: the history switch, then each clear behind its question.
    private UIElement[] WebRows()
    {
        var rows = new List<UIElement>
        {
            Row("Keep web history", Switch(_model.KeepWebHistory, "Keep web history", _model.SetKeepWebHistory)),
            Row("Clear Web History", Button("Clear Web History…", () => Confirm(AdvancedPageModel.ClearWebHistoryQuestion, "Clear Web History", _model.ClearWebHistory), automationId: "flash.web.clearHistory"),
                _model.WebHistoryLine is { } history ? Note(history) : _model.CanClearWebsiteData ? null : Error(_model.ErrorOf("web"))),
        };
        if (_model.CanClearWebsiteData)
        {
            rows.Add(Row("Clear Website Data", Button("Clear Website Data…", () => Confirm(AdvancedPageModel.ClearWebsiteDataQuestion, "Clear Website Data", () => _ = _model.ClearWebsiteDataAsync()), automationId: "flash.web.clearWebsiteData"),
                _model.WebsiteDataLine is { } data ? Note(data) : Error(_model.ErrorOf("web"))));
        }
        return rows.ToArray();
    }

    private void Confirm(string question, string confirm, Action run)
    {
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        sheet.Children.Add(Text(question));
        sheet.Children.Add(Buttons(
            Button(confirm, () =>
            {
                _host.CloseSheet();
                run();
            }, primary: true),
            Button("Cancel", _host.CloseSheet)));
        _ = _host.OpenSheet(sheet);
    }
}

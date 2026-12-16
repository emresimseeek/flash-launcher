using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>Files: the folders to search, the skipped names, hidden folders, the index and Rebuild.</summary>
internal sealed partial class FilesPage : UserControl
{
    private readonly FilesPageModel _model;
    private readonly Func<Task<string?>> _pickFolder;

    public FilesPage(FilesPageModel model, Func<Task<string?>> pickFolder)
    {
        _model = model;
        _pickFolder = pickFolder;
        InitializeComponent();
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        Body.Children.Clear();
        Body.Children.Add(Card(
            Row(_model.IndexLine, Button("Refresh Files", () => _model.Rebuild(), automationId: "flash.settings.files.rebuild"), Error(_model.ErrorOf("rebuild"))),
            Row(_model.WatchLine ?? _model.HelperLine, null, _model.WatchLine is null ? null : Note(_model.HelperLine))));

        Body.Children.Add(Heading("Folders to search"));
        var roots = _model.Roots;
        var rootList = List(roots.Count, i => (roots[i].Display, roots[i].Caption, false), "flash.settings.files.roots");
        var rootStack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        rootStack.Children.Add(roots.Count == 0 ? Note("No folders.") : rootList);
        rootStack.Children.Add(Buttons(
            Button("Add…", AddFolder, automationId: "flash.settings.files.add-folder"),
            Button("Remove", () => _model.RemoveRoot(rootList.SelectedIndex), automationId: "flash.settings.files.remove-folder")));
        rootStack.Children.Add(Error(_model.ErrorOf("roots")));
        Body.Children.Add(Card(rootStack));

        Body.Children.Add(Heading("Skipped folder names"));
        var names = _model.SkipNames;
        var nameList = List(names.Count, i => (names[i], null, false), "flash.settings.files.skip");
        var nameStack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        nameStack.Children.Add(Note(FilesPageModel.SkipNote));
        nameStack.Children.Add(names.Count == 0 ? Note("No skipped names.") : nameList);
        var field = Field("", "Folder name", "flash.settings.files.skip-field");
        nameStack.Children.Add(FieldWithActions(
            field,
            Button("Add", () =>
            {
                if (field.Text.Trim().Length > 0)
                {
                    _model.AddSkip(field.Text);
                }
            }, automationId: "flash.settings.files.add-skip"),
            Button("Remove", () => _model.RemoveSkip(nameList.SelectedIndex), automationId: "flash.settings.files.remove-skip")));
        nameStack.Children.Add(Error(_model.ErrorOf("skip")));
        Body.Children.Add(Card(nameStack));

        var hiddenCard = Card(
            Row(FilesPageModel.HiddenLabel, Switch(_model.SkipHidden, FilesPageModel.HiddenLabel, on => _model.SetSkipHidden(on), "flash.settings.files.skip-hidden"),
                _model.ErrorOf("hidden") is { } hidden ? Error(hidden) : Note(_model.HiddenNote)));
        hiddenCard.Margin = new Thickness(0, SettingsLayout.ControlGap, 0, 0);
        Body.Children.Add(hiddenCard);
    }

    private async void AddFolder()
    {
        try
        {
            if (await _pickFolder() is { } path)
            {
                _model.AddRoot(path);
            }
        }
        catch (Exception e)
        {
            // Kind and number only: a picker that failed adds nothing.
            AppLog.Warn($"folder picker failed type={e.GetType().Name} hr=0x{e.HResult:X8}");
        }
    }
}

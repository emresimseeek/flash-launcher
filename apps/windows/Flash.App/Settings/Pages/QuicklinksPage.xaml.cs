using Flash.Core;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>Quicklinks: the list with add, edit and remove; the core checks every value.</summary>
internal sealed partial class QuicklinksPage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly QuicklinksPageModel _model;
    private TextBlock? _sheetError;

    public QuicklinksPage(SettingsPageHost host, QuicklinksPageModel model)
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
        Body.Children.Add(Title("Quicklinks"));
        var links = _model.Links;
        var list = List(links.Count, i => (links[i].Name, links[i].UrlTemplate, false), "flash.settings.quicklinks");
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(links.Count == 0 ? Note("No quicklinks yet.") : list);
        stack.Children.Add(Buttons(
            Button("Add…", () => Edit(null), automationId: "flash.settings.quicklinks.add"),
            Button("Edit…", () =>
            {
                if (list.SelectedIndex >= 0)
                {
                    Edit(links[list.SelectedIndex]);
                }
            }),
            Button("Remove", () =>
            {
                if (list.SelectedIndex >= 0)
                {
                    _ = _model.Remove(links[list.SelectedIndex].Id);
                }
            })));
        stack.Children.Add(Error(_model.ErrorOf("list")));
        Body.Children.Add(Card(stack));
        if (_model.TakeEdit() is { } pending)
        {
            _ = DispatcherQueue.TryEnqueue(() => Edit(pending));
        }
        if (_sheetError is not null)
        {
            _sheetError.Text = _model.ErrorOf(QuicklinksPageModel.SheetControl) ?? "";
            _sheetError.Visibility = _sheetError.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }
    }

    private void Edit(Quicklink? link)
    {
        _model.ClearSheetError();
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        sheet.Children.Add(Text(link is null ? "Add Quicklink" : "Edit Quicklink", "SettingsHeading"));
        var name = Field(link?.Name ?? "", "Name", "flash.settings.quicklink.name");
        var url = Field(link?.UrlTemplate ?? "", "URL", "flash.settings.quicklink.url");
        sheet.Children.Add(name);
        sheet.Children.Add(url);
        sheet.Children.Add(Note(QuicklinksPageModel.UrlHint));
        _sheetError = Error(null, "flash.settings.quicklink.error");
        sheet.Children.Add(_sheetError);
        sheet.Children.Add(Buttons(
            Button("Save", () =>
            {
                var saved = link is null ? _model.Add(name.Text, url.Text) : _model.Update(link.Id, name.Text, url.Text);
                if (saved)
                {
                    _sheetError = null;
                    _host.CloseSheet();
                }
            }, primary: true, automationId: "flash.settings.quicklink.save"),
            Button("Cancel", () =>
            {
                _sheetError = null;
                _host.CloseSheet();
            })));
        _ = _host.OpenSheet(sheet);
    }
}

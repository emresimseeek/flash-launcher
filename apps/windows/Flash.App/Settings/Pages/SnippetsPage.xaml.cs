using Flash.Core;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>Snippets: the searchable table and the editor; on save the core's own message wins.</summary>
internal sealed partial class SnippetsPage : UserControl
{
    private readonly SettingsPageHost _host;
    private readonly SnippetsPageModel _model;
    private TextBlock? _sheetError;
    private TextBox? _search;

    public SnippetsPage(SettingsPageHost host, SnippetsPageModel model)
    {
        _host = host;
        _model = model;
        InitializeComponent();
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        Build();
    }

    private void Build()
    {
        var keepFocus = _search?.FocusState is not null and not FocusState.Unfocused;
        Body.Children.Clear();
        Body.Children.Add(Card(
            Row("Expand snippets as you type", Switch(_model.ExpandOn, "Expand snippets as you type", _model.SetExpand, "flash.settings.snippets.expand"), Error(_model.ErrorOf("expand")))));
        var stateNote = Note(_model.State);
        stateNote.Margin = new Thickness(0, SettingsLayout.ControlGap, 0, SettingsLayout.ControlGap);
        Body.Children.Add(stateNote);
        var visible = _model.Visible;
        _search = Field(_model.Filter, "Search snippets", "flash.settings.snippets.search");
        _search.TextChanged += (_, _) =>
        {
            if (_search.Text != _model.Filter)
            {
                _model.Search(_search.Text);
            }
        };
        var list = List(visible.Count, i => (visible[i].Name, visible[i].IsDisabled ? SnippetsPageModel.DisabledCaption : $"{visible[i].Keyword}  {SnippetsPageModel.FirstLine(visible[i].Text)}", false), "flash.settings.snippets");
        var stack = new StackPanel { Spacing = SettingsLayout.ControlGap, Padding = new Thickness(SettingsLayout.RowPadding) };
        stack.Children.Add(_search);
        stack.Children.Add(Note(_model.CountLine));
        stack.Children.Add(list);
        stack.Children.Add(Buttons(
            Button("Add…", () => Edit(null), automationId: "flash.settings.snippets.add"),
            Button("Edit…", () =>
            {
                if (list.SelectedIndex >= 0)
                {
                    Edit(visible[list.SelectedIndex]);
                }
            }),
            Button("Remove", () =>
            {
                if (list.SelectedIndex >= 0)
                {
                    ConfirmRemove(visible[list.SelectedIndex]);
                }
            }, automationId: "flash.settings.snippets.remove")));
        stack.Children.Add(Error(_model.ErrorOf("list")));
        Body.Children.Add(Card(stack));
        if (keepFocus)
        {
            _search.SelectionStart = _search.Text.Length;
            _ = _search.Focus(FocusState.Programmatic);
        }
        if (_sheetError is not null)
        {
            _sheetError.Text = _model.ErrorOf(SnippetsPageModel.SheetControl) ?? "";
            _sheetError.Visibility = _sheetError.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }
    }

    private void Edit(Snippet? snippet)
    {
        _model.ClearSheetError();
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        sheet.Children.Add(Text(snippet is null ? "Add Snippet" : "Edit Snippet", "SettingsHeading"));
        var name = Field(snippet?.Name ?? "", "Name", "flash.settings.snippet.name");
        var keyword = Field(snippet?.Keyword ?? "", "Keyword", "flash.settings.snippet.keyword");
        var text = Field(snippet?.Text ?? "", "Text", "flash.settings.snippet.text");
        text.AcceptsReturn = true;
        text.TextWrapping = TextWrapping.Wrap;
        sheet.Children.Add(name);
        sheet.Children.Add(keyword);
        sheet.Children.Add(text);
        _sheetError = Error(null, "flash.settings.snippet.error");
        sheet.Children.Add(_sheetError);
        sheet.Children.Add(Buttons(
            Button("Save", () =>
            {
                var body = text.Text.Replace("\r\n", "\n", StringComparison.Ordinal).Replace('\r', '\n');
                var saved = snippet is { } s ? _model.Update(s.Id, name.Text, keyword.Text, body) : _model.Add(name.Text, keyword.Text, body);
                if (saved)
                {
                    _sheetError = null;
                    _host.CloseSheet();
                }
            }, primary: true, automationId: "flash.settings.snippet.save"),
            Button("Cancel", () =>
            {
                _sheetError = null;
                _host.CloseSheet();
            })));
        _ = _host.OpenSheet(sheet);
    }

    private void ConfirmRemove(Snippet snippet)
    {
        var sheet = new StackPanel { Spacing = SettingsLayout.SheetSpacing };
        sheet.Children.Add(Text(SnippetsPageModel.DeleteQuestion(snippet.Name)));
        sheet.Children.Add(Buttons(
            Button("Delete", () =>
            {
                _host.CloseSheet();
                _ = _model.Remove(snippet.Id);
            }, primary: true, automationId: "flash.settings.snippet.delete"),
            Button("Cancel", _host.CloseSheet)));
        _ = _host.OpenSheet(sheet);
    }
}

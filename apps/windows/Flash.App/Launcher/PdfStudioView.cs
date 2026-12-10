using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Apps;
using Flash.Kit.PdfStudio;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Launcher;

/// <summary>What the studio needs from the app around it.</summary>
/// <param name="Driver">Runs the edits through the pdf-tools plugin.</param>
/// <param name="Timers">Delays a redraw until zooming or resizing settles.</param>
/// <param name="WorkFolder">Where the working copy lives.</param>
/// <param name="WindowId">The launcher window, which owns the pickers.</param>
/// <param name="Files">Copies text, and shows or opens files.</param>
/// <param name="Roots">The folders the recents scan walks.</param>
internal sealed record PdfStudioServices(
    PdfStudioDriver Driver,
    IUiTimers Timers,
    string WorkFolder,
    Func<Microsoft.UI.WindowId> WindowId,
    PdfStudioShell Files,
    Func<IReadOnlyList<PdfScanRoot>> Roots);

/// <summary>The shell actions the studio hands text and files to.</summary>
/// <param name="CopyText">Copies text and keeps the panel open.</param>
/// <param name="Reveal">Shows a file in File Explorer.</param>
/// <param name="OpenFile">Opens a file in its default app.</param>
internal sealed record PdfStudioShell(Action<string> CopyText, Action<string> Reveal, Action<string> OpenFile);

/// <summary>
/// The PDF studio drawn in the launcher in place of the pdf-tools rows, as the Mac studio is: recent PDFs with
/// a live preview, then the open document with a thumbnail rail, zoom, page tools and drawers. Pages are drawn
/// by the system's PDF renderer; every edit is a pdf-tools form run by the driver on a working copy, which is
/// read back and drawn again. The launcher's search field types into the studio: a recents filter, or a text
/// search over the document. The document outlives a hidden launcher, so a lost focus or a file opened in
/// another app never discards edits; it closes only when the user closes it or leaves the scope with it saved.
/// </summary>
internal sealed partial class PdfStudioView
{
    private readonly PdfStudioServices _services;
    private readonly PdfStudioModel _model = new();
    private readonly PdfEditQueue _edits;
    private readonly PdfConfirmGuard _guard = new();
    private readonly Grid _root = new();
    private readonly StackPanel _toolbar = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Center };
    private readonly TextBlock _title = SettingsUi.Text("PDF Studio", "SettingsBodyMedium");
    private readonly TextBlock _pageLine = SettingsUi.Text("", "SettingsNote");
    private readonly TextBlock _zoomLine = SettingsUi.Text("", "SettingsNote");
    private readonly TextBlock _status = SettingsUi.Text("", "SettingsNote", "flash.pdfstudio.status");
    private readonly Border _drawer = new() { Visibility = Visibility.Collapsed };
    private readonly Grid _body = new();
    private readonly Button _tools;
    private readonly List<UIElement> _homeTools = [];
    private readonly List<UIElement> _documentTools = [];
    private bool _isError;
    private string? _lastLine;

    public PdfStudioView(PdfStudioServices services)
    {
        _services = services;
        _edits = new PdfEditQueue(services.Driver.Run, services.Driver.Cancel);
        _edits.Changed += RefreshStatus;
        _services.Driver.Message += line => ShowLine(line, isError: false);
        _tools = IconButton(Symbol.More, "Tools (Ctrl+K)", ShowTools);
        AutomationProperties.SetAutomationId(_root, "flash.pdfstudio");
        _root.RowSpacing = FlashTokens.Space.S;
        _root.Padding = new Thickness(FlashTokens.PdfStudio.ToolbarPadH, FlashTokens.Space.S, FlashTokens.PdfStudio.ToolbarPadH, FlashTokens.Space.S);
        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        BuildToolbar();
        Grid.SetRow(_toolbar, 0);
        Grid.SetRow(_drawer, 1);
        Grid.SetRow(_body, 2);
        Grid.SetRow(_status, 3);
        _status.TextTrimming = TextTrimming.CharacterEllipsis;
        _root.Children.Add(_toolbar);
        _root.Children.Add(_drawer);
        _root.Children.Add(_body);
        _root.Children.Add(_status);
        BuildRecents();
        BuildDocument();
        BuildDrop();
        Refresh();
    }

    /// <summary>The studio's element, hosted in the launcher's plugin surface.</summary>
    public FrameworkElement Root => _root;

    /// <summary>Whether a document is open.</summary>
    public bool HasDocument => _model.HasDocument;

    /// <summary>Whether a drawer is open.</summary>
    public bool IsDrawerOpen => _model.Drawer != PdfDrawer.None;

    /// <summary>Asks the window to put the focus back in its search field (after a drawer, a picker or a click).</summary>
    public Action? FocusField { get; set; }

    /// <summary>Keeps the launcher on screen while a picker has the focus, which would otherwise hide it.</summary>
    public Action<bool>? HoldOpen { get; set; }

    /// <summary>
    /// The studio came on screen: the recents are scanned, edits left waiting by a hidden launcher go on, and a
    /// path the plugin was given opens, unless it would replace unsaved edits.
    /// </summary>
    public void Shown(string? initialPath)
    {
        _services.Driver.Host();
        _edits.Resume();
        ScanRecents();
        if (initialPath is not { Length: > 0 } given || !PdfRecents.IsPdf(given))
        {
            Refresh();
            return;
        }
        var path = Environment.ExpandEnvironmentVariables(given);
        if (_model.HasDocument && string.Equals(path, _model.OriginalPath, StringComparison.OrdinalIgnoreCase))
        {
            Refresh();
            return;
        }
        if (_model.IsDirty)
        {
            ShowLine($"Save or close {_model.DocumentName} to open {Path.GetFileName(path)}", isError: false);
            Refresh();
            return;
        }
        _ = OpenAsync(path);
    }

    /// <summary>
    /// The studio left the screen. The plugin cannot answer while the launcher is hidden, so the running edit
    /// waits to run again; the document stays. When the user left the PDF scope (<paramref name="isLeavingScope"/>),
    /// a saved document closes, while unsaved edits stay until they are saved or closed.
    /// </summary>
    public void Hidden(bool isLeavingScope)
    {
        _edits.Suspend();
        _services.Driver.Unhost();
        _model.SetFieldText("");
        _guard.Reset();
        if (isLeavingScope && !_model.IsDirty)
        {
            CloseDocument();
        }
        ShowLine(_model.IsDirty ? $"Unsaved edits to {_model.DocumentName} are kept here" : null, isError: false);
    }

    /// <summary>New text in the launcher's search field.</summary>
    public void FieldTextChanged(string text)
    {
        _guard.Reset();
        _model.SetFieldText(text);
        if (_model.CanEdit && _model.FieldText.Trim().Length > 0)
        {
            EnsureTexts(JumpToMatch);
        }
        JumpToMatch();
        Refresh();
    }

    /// <summary>Esc: the step the studio took, or <see cref="PdfEscapeStep.LeaveScope"/> and
    /// <see cref="PdfEscapeStep.ClearText"/>, which the window takes.</summary>
    public PdfEscapeStep Escape(bool fieldHasText)
    {
        var step = PdfStudioKeys.EscapeStep(IsDrawerOpen, fieldHasText, _model.HasDocument);
        switch (step)
        {
            case PdfEscapeStep.CloseDrawer:
                _model.CloseDrawer();
                Refresh();
                FocusField?.Invoke();
                break;
            case PdfEscapeStep.CloseDocument:
                CloseWithConfirm("Esc");
                break;
            default:
                break;
        }
        return step;
    }

    // Closing loses unsaved edits, so a dirty document takes the same key twice.
    private void CloseWithConfirm(string again)
    {
        if (!_guard.Confirm(PdfStudioCommand.CloseDocument, _model.IsDirty))
        {
            ShowLine($"{_model.DocumentName} has unsaved edits: Ctrl+S saves them, {again} again closes without saving", isError: false);
            return;
        }
        CloseDocument();
        FocusField?.Invoke();
    }

    private void BuildToolbar()
    {
        _title.TextTrimming = TextTrimming.CharacterEllipsis;
        _title.VerticalAlignment = VerticalAlignment.Center;
        _title.MaxWidth = FlashTokens.RichUi.SplitListWidth;
        _pageLine.VerticalAlignment = VerticalAlignment.Center;
        _zoomLine.VerticalAlignment = VerticalAlignment.Center;
        _toolbar.Children.Add(_title);

        _homeTools.Add(SettingsUi.Button("Browse PDF…", () => Click(PdfStudioCommand.Browse), primary: true, automationId: "flash.pdfstudio.browse"));
        _homeTools.Add(SettingsUi.Button("Merge PDFs…", () => Click(PdfStudioCommand.Merge)));
        _homeTools.Add(IconButton(Symbol.Refresh, "Refresh Recent PDFs (Ctrl+R)", () => Click(PdfStudioCommand.RefreshRecents)));

        _documentTools.Add(_pageLine);
        _documentTools.Add(IconButton(Symbol.Back, "Previous Page", () => Click(PdfStudioCommand.PreviousPage)));
        _documentTools.Add(IconButton(Symbol.Forward, "Next Page", () => Click(PdfStudioCommand.NextPage)));
        _documentTools.Add(IconButton(Symbol.ZoomOut, "Zoom Out (Ctrl+-)", () => Click(PdfStudioCommand.ZoomOut)));
        _documentTools.Add(_zoomLine);
        _documentTools.Add(IconButton(Symbol.ZoomIn, "Zoom In (Ctrl+=)", () => Click(PdfStudioCommand.ZoomIn)));
        _documentTools.Add(IconButton(Symbol.FullScreen, "Fit Page (Ctrl+0)", () => Click(PdfStudioCommand.ZoomFit)));
        _documentTools.Add(SettingsUi.Button("−90°", () => Click(PdfStudioCommand.RotateCounterClockwise)));
        _documentTools.Add(SettingsUi.Button("+90°", () => Click(PdfStudioCommand.RotateClockwise)));
        _documentTools.Add(IconButton(Symbol.Save, "Save As (Ctrl+S)", () => Click(PdfStudioCommand.Save)));
        foreach (var part in _homeTools.Concat(_documentTools))
        {
            _toolbar.Children.Add(part);
        }
        _toolbar.Children.Add(_tools);
    }

    // A click leaves the focus on the button; the field takes it back so the studio's keys keep working.
    private void Click(PdfStudioCommand command)
    {
        _ = Run(command);
        FocusField?.Invoke();
    }

    // An icon button in the settings button style; its name and tooltip carry the words the icon stands for.
    private static Button IconButton(Symbol symbol, string name, Action clicked)
    {
        var button = new Button
        {
            Style = SettingsUi.StyleOf("SettingsSecondaryButton"),
            Content = new SymbolIcon(symbol),
            Padding = new Thickness(SettingsLayout.ButtonPadding, 0, SettingsLayout.ButtonPadding, 0),
            BorderThickness = new Thickness(SettingsLayout.Border),
            IsTabStop = false,
        };
        AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
        button.Click += (_, _) => clicked();
        return button;
    }

    /// <summary>Draws the model: which parts show, the page and zoom lines, and the status.</summary>
    private void Refresh()
    {
        var doc = _model.HasDocument;
        foreach (var part in _homeTools)
        {
            part.Visibility = doc ? Visibility.Collapsed : Visibility.Visible;
        }
        foreach (var part in _documentTools)
        {
            part.Visibility = doc ? Visibility.Visible : Visibility.Collapsed;
        }
        _title.Text = doc ? (_model.IsDirty ? _model.DocumentName + " •" : _model.DocumentName) : "PDF Studio";
        _pageLine.Text = _model.PageLine;
        _zoomLine.Text = PdfZoom.Percent(_model.Zoom);
        _recentsPane.Visibility = doc ? Visibility.Collapsed : Visibility.Visible;
        _documentPane.Visibility = doc ? Visibility.Visible : Visibility.Collapsed;
        _rail.Visibility = doc && _model.IsSidebarVisible ? Visibility.Visible : Visibility.Collapsed;
        RefreshDrawer();
        RefreshStatus();
    }

    private void RefreshStatus()
    {
        string line;
        var isError = false;
        if (_edits.Status is { } busy)
        {
            line = busy;
        }
        else if (_model.HasDocument && _model.Search.Query.Length > 0)
        {
            line = _model.CanEdit
                ? $"Find “{_model.Search.Query}”: {_model.Search.Status}"
                : PdfStudioLimits.TooLargeLine;
        }
        else
        {
            line = _lastLine ?? (!_model.HasDocument
                ? "Enter opens · Ctrl+O browse · Ctrl+M merge · drop PDFs here"
                : _model.CanEdit
                    ? "Ctrl+K tools · Ctrl+R rotate · Ctrl+E split · Ctrl+T stamp · Ctrl+S save · type to find text"
                    : PdfStudioLimits.TooLargeLine);
            isError = _isError && _lastLine is not null;
        }
        _status.Text = line;
        _status.Style = SettingsUi.StyleOf(isError ? "SettingsError" : "SettingsNote");
    }

    private void ShowLine(string? line, bool isError)
    {
        _lastLine = line;
        _isError = isError;
        RefreshStatus();
    }
}

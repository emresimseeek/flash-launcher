using Flash.App.Launcher;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.PdfStudio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App;

public sealed partial class LauncherWindow
{
    private PdfStudioView? _pdfStudio;
    private PdfStudioDriver? _pdfDriver;
    private bool _isPdfHosted;
    private bool _isPdfHeldOpen;
    private string _pdfScope = "";

    /// <summary>The PDF studio, drawn in place of the pdf-tools rows when the plugin asks for it.</summary>
    internal void AttachPdfStudio(PdfStudioServices services)
    {
        _pdfDriver = services.Driver;
        _pdfStudio = new PdfStudioView(services)
        {
            FocusField = () => _ = Query.Focus(FocusState.Programmatic),
            HoldOpen = held => _isPdfHeldOpen = held,
        };
        Panel.SizeChanged += (_, _) =>
        {
            if (_isPdfHosted)
            {
                SizePdfStudio();
            }
        };
    }

    // The studio replaces the rows while the pdf-tools scope shows its document visual, and stays for that plugin
    // until the scope changes: a re-query drops the block for a moment, which must not close the document.
    private bool RenderPdfStudio()
    {
        if (_pdfStudio is not { } studio || _session is not { InPluginScope: true } session)
        {
            UnhostPdfStudio(isLeavingScope: true);
            return false;
        }
        if (_pluginPage is { IsOpen: true })
        {
            UnhostPdfStudio(isLeavingScope: false);
            return false;
        }
        var scope = SearchSession.BasePluginId(session.PluginId);
        if (_isPdfHosted && scope != _pdfScope)
        {
            UnhostPdfStudio(isLeavingScope: true);
        }
        if (!_isPdfHosted)
        {
            if (PdfStudioHosting.StudioPath(session.PluginId, session.RichUi.Visuals.DocumentPagesByRow) is not { } path)
            {
                return false;
            }
            _isPdfHosted = true;
            _pdfScope = scope;
            studio.Shown(path);
            if (session.Text.Length > 0)
            {
                // Every tool row must be in the block the edits run through, so the plugin's query is emptied;
                // the field then types into the studio.
                _ = DispatcherQueue.TryEnqueue(() =>
                {
                    if (_isPdfHosted)
                    {
                        ShowQueryText("");
                        _session?.TextChanged("");
                    }
                });
            }
        }
        _richUiHost.Clear();
        _heroBanner.Clear();
        PluginSurface.Child = studio.Root;
        SizePdfStudio();
        ListArea.Visibility = Visibility.Collapsed;
        PluginSurface.Visibility = Visibility.Visible;
        DividerTop.Visibility = DividerBottom.Visibility = Footer.Visibility = Visibility.Visible;
        Query.PlaceholderText = studio.HasDocument ? "Find in PDF…" : "Filter recent PDFs…";
        ShowSearchHint();
        ShowFooterWords(Array.Empty<RowAction>());
        _pdfDriver!.RowsChanged();
        Reframe(ContentNow());
        return true;
    }

    // The studio takes the panel's height below the search row, which the browser window makes taller than the rows.
    private void SizePdfStudio()
    {
        var chrome = SearchRow.ActualHeight + DividerTop.ActualHeight + DividerBottom.ActualHeight + Footer.ActualHeight;
        var rows = FlashTokens.Launcher.MaxVisibleRows * FlashTokens.Launcher.RowHeight;
        PluginSurface.Height = Math.Max(Panel.ActualHeight - chrome, rows);
    }

    // A hidden launcher keeps the studio's document for when the scope comes back; leaving the scope closes
    // it unless it holds unsaved edits.
    private void UnhostPdfStudio(bool isLeavingScope)
    {
        if (!_isPdfHosted)
        {
            return;
        }
        _isPdfHosted = false;
        _pdfScope = "";
        _pdfStudio?.Hidden(isLeavingScope);
        if (_pdfStudio is { } studio && ReferenceEquals(PluginSurface.Child, studio.Root))
        {
            PluginSurface.Child = null;
        }
    }

    // While the studio shows, the field types into it rather than into the plugin's query.
    private bool PdfStudioTakesText()
    {
        if (!_isPdfHosted || _pdfStudio is not { } studio)
        {
            return false;
        }
        studio.FieldTextChanged(Query.Text);
        ShowSearchHint();
        return true;
    }

    /// <summary>A show-page action for the plugin; true when the studio's driver took it.</summary>
    internal bool PdfStudioTakesPage(string pluginId, uint pageNo) => _pdfDriver?.TakePage(pluginId, pageNo) == true;

    // The footer's actions button opens the studio's tools instead of the hidden rows' actions.
    private void ToggleToolsOrActions()
    {
        if (!_isPdfHosted || _pdfStudio?.Run(PdfStudioCommand.Tools) != true)
        {
            ToggleActions?.Invoke();
        }
    }

    // The studio's keys come first; true when the launcher's own key handling must not run.
    private bool PdfStudioKeyDown(KeyRoutedEventArgs e, bool control)
    {
        if (!_isPdfHosted || _pdfStudio is not { } studio || WebPanelNow())
        {
            return false;
        }
        var alt = Down(VirtualKey.Menu);
        var shift = Down(VirtualKey.Shift);
        var press = PressOf(e, control, alt, shift, Query, multiline: false);
        if (press.Composing || FieldShortcuts.IsAltGr(press))
        {
            return true;
        }
        var key = new PdfStudioKey((int)e.Key, control, shift, alt, Query.Text.Length > 0, studio.HasDocument, e.KeyStatus.WasKeyDown);
        if (PdfStudioKeys.Map(key) is { } command)
        {
            if (command != PdfStudioCommand.Escape)
            {
                e.Handled = true;
                _ = studio.Run(command);
                return true;
            }
            switch (studio.Escape(Query.Text.Length > 0))
            {
                case PdfEscapeStep.LeaveScope:
                    return false;
                case PdfEscapeStep.ClearText:
                    Query.Text = "";
                    break;
                default:
                    break;
            }
            e.Handled = true;
            Render();
            return true;
        }
        switch (PdfStudioKeys.RouteUnmapped(key))
        {
            case PdfKeyRoute.Launcher:
                return false;
            case PdfKeyRoute.Swallow:
                e.Handled = true;
                return true;
            default:
                return true;
        }
    }
}

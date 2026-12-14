using Flash.Kit.AI;
using Flash.Kit.FilePeek;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Data.Pdf;
using Windows.Storage;
using Windows.Storage.Streams;

namespace Flash.App.FilePeek;

/// <summary>The richer panes: coloured code and the first page of a PDF.</summary>
internal sealed partial class FilePeekWindow
{
    // Bumped whenever the panes are cleared, so a PDF that finishes rendering after the user moved on is dropped.
    private int _pdfTicket;

    // Code is coloured with the same tokenizer and brushes as code in Flash AI; long files stay plain.
    private void ShowText(FilePeekSnapshot snapshot)
    {
        if (!FilePeekLanguage.ShouldHighlight(snapshot))
        {
            TextPreview.Text = snapshot.TextContent;
            return;
        }
        TextPreview.Inlines.Clear();
        var text = snapshot.TextContent;
        var brushes = new Brush?[Enum.GetValues<CodeTokenKind>().Length];
        foreach (var token in CodeSyntaxTokenizer.Tokenize(text, snapshot.Language))
        {
            var run = new Run { Text = text.Substring(token.Start, token.Length) };
            if (token.Kind != CodeTokenKind.Plain)
            {
                run.Foreground = brushes[(int)token.Kind] ??= Brush(CodeSyntaxTokenizer.BrushKeyOf(token.Kind));
            }
            if (token.Kind == CodeTokenKind.Comment)
            {
                run.FontStyle = Windows.UI.Text.FontStyle.Italic;
            }
            TextPreview.Inlines.Add(run);
        }
    }

    // The system PDF reader counts the pages and draws the first one at the window's width; a protected or
    // damaged document keeps the details pane with a notice.
    private async Task ShowPdfAsync(FilePeekSnapshot snapshot)
    {
        var ticket = _pdfTicket;
        try
        {
            var file = await StorageFile.GetFileFromPathAsync(snapshot.FullPath);
            var document = await PdfDocument.LoadFromFileAsync(file);
            if (ticket != _pdfTicket || _disposed)
            {
                return;
            }
            SummaryText.Text = FilePeekPdf.Summary(document.PageCount, snapshot.FormattedSize);
            if (document.PageCount == 0)
            {
                return;
            }
            using var page = document.GetPage(0);
            using var stream = new InMemoryRandomAccessStream();
            var width = FilePeekModel.ImageDecodeWidth(AppWindow.ClientSize.Width, Root.XamlRoot?.RasterizationScale);
            await page.RenderToStreamAsync(stream, new PdfPageRenderOptions { DestinationWidth = (uint)Math.Max(1, width) });
            if (ticket != _pdfTicket || _disposed)
            {
                return;
            }
            var bitmap = new BitmapImage();
            stream.Seek(0);
            await bitmap.SetSourceAsync(stream);
            if (ticket != _pdfTicket || _disposed)
            {
                return;
            }
            InfoScroll.Visibility = Visibility.Collapsed;
            PreviewImage.Source = bitmap;
            PreviewImage.Visibility = Visibility.Visible;
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            if (ticket == _pdfTicket && !_disposed)
            {
                NoticeText.Text = FilePeekPdf.UnreadableNotice;
                NoticeText.Visibility = Visibility.Visible;
            }
        }
    }

    private static Brush? Brush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null;
}

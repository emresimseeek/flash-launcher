using Flash.App.Launcher;
using Flash.Kit.Actions;
using Flash.Kit.PdfStudio;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.UI.Shell;

namespace Flash.App;

public partial class App
{
    private PdfStudioDriver? _pdfDriver;

    // The studio runs its edits through the same core and action path as the rows it replaces, so the
    // plugin's pages and replies come back through the host hooks below rather than a channel of its own.
    private void StartPdfStudio(ICoreClient client)
    {
        if (_window is null || _timers is null)
        {
            return;
        }
        _pdfDriver = new PdfStudioDriver(
            new CorePdfStudio(client, () => _session?.Block),
            _timers,
            action => _executor?.Perform(action, ActionOrigin.Panel));
        var window = _window;
        DropPdfWorkCopy(_paths.PdfStudio);
        _window.AttachPdfStudio(new PdfStudioServices(
            _pdfDriver,
            _timers,
            _paths.PdfStudio,
            () => window.AppWindow.Id,
            new PdfStudioShell(
                text => _executor?.CopyTextInPanel(text),
                path => _executor?.RevealPath(path),
                path => _executor?.OpenPath(path)),
            PdfRoots));
    }

    // A working copy left by a session that ended with a document open holds that document's pages; nothing
    // reopens it, so it does not outlive the next start.
    private static void DropPdfWorkCopy(string folder)
    {
        try
        {
            File.Delete(Path.Combine(folder, PdfStudioForms.WorkName));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            AppLog.Info($"pdf studio cleanup failed kind={e.GetType().Name}");
        }
    }

    // The Mac studio lists Desktop, Downloads and Documents; Downloads has no .NET special folder, and a
    // user may have moved it, so it comes from the known-folder API.
    private static IReadOnlyList<PdfScanRoot> PdfRoots()
    {
        var roots = new List<PdfScanRoot>();
        AddRoot(roots, "Desktop", Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory));
        AddRoot(roots, "Downloads", DownloadsFolder());
        AddRoot(roots, "Documents", Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments));
        return roots;
    }

    private static void AddRoot(List<PdfScanRoot> roots, string label, string? path)
    {
        if (!string.IsNullOrEmpty(path))
        {
            roots.Add(new PdfScanRoot(label, path));
        }
    }

    private static unsafe string? DownloadsFolder()
    {
        var id = PInvoke.FOLDERID_Downloads;
        Windows.Win32.Foundation.PWSTR path = default;
        // The shell allocates the string; it is freed here whether or not the call worked.
        var hr = PInvoke.SHGetKnownFolderPath(&id, KNOWN_FOLDER_FLAG.KF_FLAG_DEFAULT, Windows.Win32.Foundation.HANDLE.Null, &path);
        var folder = hr.Succeeded && path.Value is not null ? path.ToString() : null;
        PInvoke.CoTaskMemFree(path.Value);
        return folder;
    }
}

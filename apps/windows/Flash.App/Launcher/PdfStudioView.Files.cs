using Flash.Kit.PdfStudio;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.Windows.Storage.Pickers;
using Windows.ApplicationModel.DataTransfer;

namespace Flash.App.Launcher;

internal sealed partial class PdfStudioView
{
    private void BuildDrop()
    {
        _root.AllowDrop = true;
        _root.DragOver += (_, e) =>
            e.AcceptedOperation = e.DataView.Contains(StandardDataFormats.StorageItems) ? DataPackageOperation.Copy : DataPackageOperation.None;
        _root.Drop += OnDrop;
    }

    private async void OnDrop(object sender, DragEventArgs e)
    {
        try
        {
            if (!e.DataView.Contains(StandardDataFormats.StorageItems))
            {
                return;
            }
            var items = await e.DataView.GetStorageItemsAsync();
            var paths = new List<string>();
            for (var i = 0; i < items.Count; i++)
            {
                paths.Add(items[i].Path);
            }
            var plan = PdfDropPlan.For(paths);
            if (plan.Kind == PdfDropKind.None)
            {
                ShowLine("Drop PDF files", isError: false);
                return;
            }
            // A drop is too easy to make by accident to replace unsaved edits on its own.
            if (_model.IsDirty)
            {
                ShowLine($"Save or close {_model.DocumentName} before dropping other PDFs", isError: false);
                return;
            }
            if (plan.Kind == PdfDropKind.Open)
            {
                await OpenAsync(plan.Paths[0]);
                return;
            }
            if (_model.HasDocument)
            {
                CloseDocument();
            }
            Merge(plan.Paths);
        }
        catch (Exception ex) when (ex is System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
        {
            AppLog.Info($"pdf studio drop failed kind={ex.GetType().Name}");
        }
    }

    // A picker takes the foreground from the launcher, which would hide it; the hold keeps it up meanwhile.
    private async Task<T> WithPickerAsync<T>(Func<Task<T>> pick)
    {
        HoldOpen?.Invoke(true);
        try
        {
            return await pick();
        }
        finally
        {
            HoldOpen?.Invoke(false);
            FocusField?.Invoke();
        }
    }

    private async Task BrowseAsync()
    {
        var picked = await WithPickerAsync(async () =>
        {
            var picker = new FileOpenPicker(_services.WindowId());
            picker.FileTypeFilter.Add(".pdf");
            return await picker.PickSingleFileAsync();
        });
        if (picked is not null && !string.IsNullOrEmpty(picked.Path))
        {
            await OpenAsync(picked.Path);
        }
    }

    private async Task PickMergeAsync()
    {
        var picked = await WithPickerAsync(async () =>
        {
            var picker = new FileOpenPicker(_services.WindowId());
            picker.FileTypeFilter.Add(".pdf");
            return await picker.PickMultipleFilesAsync();
        });
        var paths = new List<string>();
        for (var i = 0; i < picked.Count; i++)
        {
            if (picked[i].Path is { Length: > 0 } path)
            {
                paths.Add(path);
            }
        }
        if (paths.Count > 0)
        {
            Merge(paths);
        }
    }

    private Task<string?> PickSaveAsync(string suggestedName, string label, string extension) => WithPickerAsync(async () =>
    {
        var picker = new FileSavePicker(_services.WindowId())
        {
            SuggestedFileName = suggestedName,
            ShowOverwritePrompt = true,
        };
        picker.FileTypeChoices.Add(label, new List<string> { extension });
        var result = await picker.PickSaveFileAsync();
        return result?.Path is { Length: > 0 } path ? path : null;
    });

    private async Task SaveAsync()
    {
        // The working copy is about to change under a running edit; saving now would write the version before it.
        if (_edits.IsBusy)
        {
            ShowLine("Wait for the edit to finish, then save", isError: false);
            return;
        }
        if (!_guard.Confirm(PdfStudioCommand.Save, _model.HasMergedFiles))
        {
            ShowLine("Merged files keep their pages, not their bookmarks, forms or links; Ctrl+S again saves", isError: false);
            return;
        }
        var bytes = _bytes;
        var revision = _model.Revision;
        var name = Path.GetFileNameWithoutExtension(_model.DocumentName);
        if (await PickSaveAsync(name.Length > 0 ? name : "document", "PDF document", ".pdf") is not { } path)
        {
            return;
        }
        if (!await WriteAsync(path, bytes))
        {
            return;
        }
        // An edit that landed while the picker was open is not in the file, so the document stays unsaved.
        if (_model.HasDocument && revision == _model.Revision)
        {
            _model.MarkSaved(path);
            ShowLine($"Saved {Path.GetFileName(path)}", isError: false);
        }
        else
        {
            ShowLine($"Saved {Path.GetFileName(path)} without the edits made since", isError: false);
        }
        Refresh();
    }

    private async Task SaveExtractAsync(PdfToolOutcome outcome)
    {
        if (outcome.OutputPath is not { } output)
        {
            ShowLine(outcome.Error ?? "The extract failed", isError: true);
            return;
        }
        if (await ReadOutputAsync(output) is not { } bytes)
        {
            return;
        }
        var name = $"{Path.GetFileNameWithoutExtension(_model.DocumentName)}-pages";
        if (await PickSaveAsync(name, "PDF document", ".pdf") is { } path && await WriteAsync(path, bytes))
        {
            ShowLine($"Saved {Path.GetFileName(path)}", isError: false);
        }
    }

    private async Task ExportPngAsync()
    {
        if (_renderer is not { } renderer)
        {
            return;
        }
        var page = _model.CurrentPage;
        var size = renderer.PageSize(page);
        var width = PdfZoom.RenderWidth(size.Width, size.Height, size.Width * PdfZoom.ExportScale);
        if (await renderer.RenderPngAsync(page, width) is not { } png)
        {
            ShowLine("The page could not be drawn", isError: true);
            return;
        }
        var name = $"{Path.GetFileNameWithoutExtension(_model.DocumentName)}-page-{page}";
        if (await PickSaveAsync(name, "PNG image", ".png") is { } path && await WriteAsync(path, png))
        {
            ShowLine($"Exported page {page} to {Path.GetFileName(path)}", isError: false);
        }
    }

    private async Task<bool> WriteAsync(string path, byte[] bytes)
    {
        try
        {
            await File.WriteAllBytesAsync(path, bytes);
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Info($"pdf studio save failed kind={e.GetType().Name}");
            ShowLine($"Could not write {Path.GetFileName(path)}", isError: true);
            return false;
        }
    }
}

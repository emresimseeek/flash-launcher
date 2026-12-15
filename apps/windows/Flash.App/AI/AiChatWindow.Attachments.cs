using System.Runtime.InteropServices;
using Flash.App.Notes;
using Flash.Design;
using Flash.Kit.AI;
using Flash.Kit.Support;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.Windows.Storage.Pickers;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Streams;

namespace Flash.App.AI;

/// <summary>
/// The composer's attachments: an image pasted with Ctrl+V (re-encoded as PNG), files dropped on the chat or
/// picked with Attach a File (read by the core within its limits), shown as a strip of thumbnails and file
/// chips, each with its own remove button. Paths and contents are the user's and are never logged.
/// </summary>
internal sealed partial class AiChatWindow
{
    // The core refuses larger images; a pasted screenshot is rarely near it.
    private const long MaxImageBytes = 8L * 1024 * 1024;

    private readonly List<AiAttachment> _attachments = [];
    private readonly StackPanel _attachmentStrip = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S, Visibility = Visibility.Collapsed };

    private void AllowDropOn(UIElement target)
    {
        target.AllowDrop = true;
        target.DragOver += (_, e) =>
        {
            e.AcceptedOperation = e.DataView.Contains(StandardDataFormats.StorageItems) ? DataPackageOperation.Copy : DataPackageOperation.None;
            if (e.AcceptedOperation == DataPackageOperation.Copy && e.DragUIOverride is { } ui)
            {
                ui.Caption = "Attach to the message";
            }
        };
        target.Drop += async (_, e) =>
        {
            if (!e.DataView.Contains(StandardDataFormats.StorageItems))
            {
                return;
            }
            var deferral = e.GetDeferral();
            try
            {
                var items = await e.DataView.GetStorageItemsAsync();
                foreach (var item in items)
                {
                    if (item is IStorageFile { Path.Length: > 0 } file)
                    {
                        await AttachFileAsync(file.Path).ConfigureAwait(true);
                    }
                }
            }
            catch (COMException ex)
            {
                AppLog.Warn($"ai drop failed hr=0x{ex.HResult:X8}");
            }
            finally
            {
                deferral.Complete();
            }
        };
    }

    private async Task PickFilesAsync()
    {
        try
        {
            var picker = new FileOpenPicker(AppWindow.Id);
            picker.FileTypeFilter.Add("*");
            var picked = await picker.PickMultipleFilesAsync();
            for (var i = 0; i < picked.Count; i++)
            {
                if (picked[i].Path is { Length: > 0 } path)
                {
                    await AttachFileAsync(path).ConfigureAwait(true);
                }
            }
        }
        catch (COMException e)
        {
            AppLog.Warn($"ai file picker failed hr=0x{e.HResult:X8}");
        }
    }

    private async Task AttachFileAsync(string path)
    {
        if (await _ai.ReadAttachmentFileAsync(path).ConfigureAwait(true) is not { } attachment)
        {
            _status.Text = _ai.LastLine ?? "The file could not be attached";
            return;
        }
        _attachments.Add(attachment);
        await RenderAttachmentsAsync().ConfigureAwait(true);
    }

    // Ctrl+V with an image on the clipboard attaches it; text pastes as usual.
    private async void OnPromptPaste(object sender, TextControlPasteEventArgs e)
    {
        DataPackageView view;
        try
        {
            view = Clipboard.GetContent();
            if (!view.Contains(StandardDataFormats.Bitmap) || view.Contains(StandardDataFormats.Text))
            {
                return;
            }
        }
        catch (COMException ex)
        {
            AppLog.Warn($"ai paste read failed hr=0x{ex.HResult:X8}");
            return;
        }
        e.Handled = true;
        try
        {
            var reference = await view.GetBitmapAsync();
            using var source = await reference.OpenReadAsync();
            var decoder = await BitmapDecoder.CreateAsync(source);
            using var bitmap = await decoder.GetSoftwareBitmapAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied);
            using var png = new InMemoryRandomAccessStream();
            var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, png);
            encoder.SetSoftwareBitmap(bitmap);
            await encoder.FlushAsync();
            if ((long)png.Size > MaxImageBytes)
            {
                _status.Text = "The pasted image is larger than 8 MB";
                return;
            }
            var bytes = new byte[png.Size];
            using (var reader = new DataReader(png.GetInputStreamAt(0)))
            {
                _ = await reader.LoadAsync((uint)png.Size);
                reader.ReadBytes(bytes);
            }
            _attachments.Add(new AiAttachment { Kind = "image", Label = "Pasted image", Mime = "image/png", Content = Convert.ToBase64String(bytes), SizeBytes = bytes.LongLength });
            await RenderAttachmentsAsync().ConfigureAwait(true);
        }
        catch (Exception ex) when (ex is COMException or InvalidOperationException)
        {
            AppLog.Warn($"ai pasted image failed hr=0x{ex.HResult:X8}");
            _status.Text = "The pasted image could not be read";
        }
    }

    private async Task RenderAttachmentsAsync()
    {
        _attachmentStrip.Children.Clear();
        for (var i = 0; i < _attachments.Count; i++)
        {
            var attachment = _attachments[i];
            var index = i;
            var face = attachment.IsImage ? await Thumbnail(attachment).ConfigureAwait(true) : FileChip(attachment);
            var remove = IconPill($"flash.ai.chat.attachment.remove.{index}", Symbol.Cancel, $"Remove {attachment.Label}", () =>
            {
                if (index < _attachments.Count)
                {
                    _attachments.RemoveAt(index);
                }
                _ = RenderAttachmentsAsync();
            });
            remove.VerticalAlignment = VerticalAlignment.Top;
            var cell = new Grid();
            cell.Children.Add(face);
            remove.HorizontalAlignment = HorizontalAlignment.Right;
            cell.Children.Add(remove);
            AutomationProperties.SetName(cell, attachment.Label);
            _attachmentStrip.Children.Add(cell);
        }
        _attachmentStrip.Visibility = _attachments.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        PaintSend();
    }

    private static async Task<FrameworkElement> Thumbnail(AiAttachment attachment)
    {
        var image = new BitmapImage { DecodePixelWidth = (int)FlashTokens.Ai.AttachmentThumbSize };
        try
        {
            using var stream = new InMemoryRandomAccessStream();
            using (var writer = new DataWriter(stream.GetOutputStreamAt(0)))
            {
                writer.WriteBytes(Convert.FromBase64String(attachment.Content));
                _ = await writer.StoreAsync();
            }
            stream.Seek(0);
            await image.SetSourceAsync(stream);
        }
        catch (Exception e) when (e is COMException or FormatException)
        {
            AppLog.Warn($"ai thumbnail failed type={e.GetType().Name}");
        }
        return new Border
        {
            Width = FlashTokens.Ai.AttachmentThumbSize,
            Height = FlashTokens.Ai.AttachmentThumbSize,
            CornerRadius = new CornerRadius(FlashTokens.Radius.Card),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Child = new Image { Source = image, Stretch = Microsoft.UI.Xaml.Media.Stretch.UniformToFill },
        };
    }

    private static Border FileChip(AiAttachment attachment)
    {
        var face = NotesLook.Face(Symbol.Document, attachment.Truncated ? $"{attachment.Label} (cut)" : attachment.Label, "FlashTextSecondaryBrush");
        return new Border
        {
            Height = FlashTokens.Ai.AttachmentThumbSize,
            Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Notes.PillHeight + FlashTokens.Space.Xs, 0),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Card),
            Background = NotesLook.Brush("FlashFillControlBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Child = face,
        };
    }

    private void ClearAttachments()
    {
        _attachments.Clear();
        _attachmentStrip.Children.Clear();
        _attachmentStrip.Visibility = Visibility.Collapsed;
    }
}

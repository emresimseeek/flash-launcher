using Flash.Kit.Support;

namespace Flash.Kit.QuickCapture;

/// <summary>A frozen monitor: where it is and its pixels.</summary>
public sealed record QuickCaptureFrame(QuickCaptureScreen Screen, CaptureImage Image);

/// <summary>How a status line reads: done, still working, or failed.</summary>
public enum QuickCaptureStatusKind
{
    /// <summary>The action finished.</summary>
    Success,
    /// <summary>The action is still running.</summary>
    Progress,
    /// <summary>The action failed.</summary>
    Failure,
}

/// <summary>What a press inside the overlay started, for the view to follow up.</summary>
public enum QuickCapturePress
{
    /// <summary>Nothing the view has to do.</summary>
    None,
    /// <summary>The view opens a text field at the press.</summary>
    BeginText,
}

/// <summary>The OS side of a capture: the freeze, the overlay window and the outputs.</summary>
public interface IQuickCaptureDriver
{
    /// <summary>Freezes the monitor under the pointer, or null when the screen could not be read.</summary>
    Task<QuickCaptureFrame?> FreezeAsync();

    /// <summary>Shows the overlay over <paramref name="frame"/>'s monitor.</summary>
    void Show(QuickCaptureFrame frame, QuickCaptureSnapshot snapshot);

    /// <summary>Redraws the overlay; <paramref name="preview"/> is the new frame under the shapes when it changed.</summary>
    void Update(QuickCaptureSnapshot snapshot, CaptureImage? preview);

    /// <summary>The drawn shapes and text rendered premultiplied over transparency, at the frame's size or smaller; null when the render failed.</summary>
    Task<CaptureImage?> RenderShapesAsync();

    /// <summary>Closes the overlay and lets go of its pixels.</summary>
    void Close();

    /// <summary>Copies the image to the clipboard.</summary>
    Task<bool> CopyImageAsync(CaptureImage image);

    /// <summary>Asks where to save the image and saves it as PNG: true saved, false failed, null cancelled.</summary>
    Task<bool?> SaveImageAsync(CaptureImage image, string suggestedFileName);

    /// <summary>Pins the image on screen at <paramref name="scale"/>.</summary>
    Task<bool> PinImageAsync(CaptureImage image, double scale);

    /// <summary>The image's text lines in reading order, or null when no recognizer is installed for the user's languages.</summary>
    Task<IReadOnlyList<string>?> ReadTextAsync(CaptureImage image);

    /// <summary>Copies text to the clipboard.</summary>
    Task<bool> CopyTextAsync(string text);

    /// <summary>Shows a short status line.</summary>
    void ShowStatus(string line, QuickCaptureStatusKind kind);
}

/// <summary>
/// One capture from freeze to export, the Mac's QuickCapture flow: freeze the monitor, select, annotate,
/// then copy, save, pin or read the text; Esc cancels. Runs on the UI thread. Logs counts and sizes only,
/// never text, paths or pixels. <paramref name="clipboardLimit"/> bounds a clipboard write, so a clipboard
/// another app keeps open cannot leave the session busy for good.
/// </summary>
public sealed class QuickCaptureSession(IQuickCaptureDriver driver, TimeSpan clipboardLimit)
{
    /// <summary>How long a clipboard write may take before it counts as failed.</summary>
    public static readonly TimeSpan DefaultClipboardLimit = TimeSpan.FromSeconds(5);

    private enum Drag
    {
        None,
        Selecting,
        Moving,
        Resizing,
        Annotating,
    }

    private readonly QuickCaptureModel _model = new();

    /// <summary>A session whose clipboard writes may take <see cref="DefaultClipboardLimit"/>.</summary>
    public QuickCaptureSession(IQuickCaptureDriver driver)
        : this(driver, DefaultClipboardLimit)
    {
    }

    private QuickCaptureFrame? _frame;
    private CaptureImage? _committedPreview;
    private QuickCaptureAnnotation[] _composedMarks = [];
    private Drag _drag;
    private CapturePoint _dragLast;
    private QuickCaptureHandle _dragHandle;
    private bool _isBusy;

    /// <summary>Whether a capture is open.</summary>
    public bool IsActive => _model.IsActive;

    /// <summary>Whether a new selection is being dragged out.</summary>
    public bool IsSelecting => _drag == Drag.Selecting;

    /// <summary>Whether a press is being dragged, so a release still has something to end.</summary>
    public bool IsDragging => _drag != Drag.None;

    /// <summary>The editor state.</summary>
    public QuickCaptureModel Model => _model;

    /// <summary>The recognizer Screen OCR uses; without one it reads through the driver.</summary>
    public IScreenTextEngine? TextEngine { get; init; }

    /// <summary>
    /// Freezes the screen and opens the overlay; with <paramref name="isInstantCopy"/> releasing the selection
    /// copies it at once. Does nothing while a capture is open.
    /// </summary>
    public Task StartAsync(bool isInstantCopy) => StartAsync(isInstantCopy ? QuickCaptureMode.InstantCopy : QuickCaptureMode.Editor);

    /// <summary>
    /// Freezes the screen and opens the overlay in <paramref name="mode"/>: with <see cref="QuickCaptureMode.InstantText"/>
    /// releasing the selection reads its text and copies that (Screen OCR). Does nothing while a capture is open.
    /// </summary>
    public async Task StartAsync(QuickCaptureMode mode)
    {
        if (_model.IsActive || _isBusy)
        {
            return;
        }
        _isBusy = true;
        try
        {
            var frame = await driver.FreezeAsync();
            if (frame is null)
            {
                AppLog.Error("quick_capture action=capture_failed");
                driver.ShowStatus("Couldn't capture the screen.", QuickCaptureStatusKind.Failure);
                return;
            }
            _frame = frame;
            _committedPreview = frame.Image;
            _composedMarks = [];
            _model.Start(frame.Screen.CanvasWidth, frame.Screen.CanvasHeight, mode);
            driver.Show(frame, _model.Snapshot());
            AppLog.Info($"quick_capture action=started instant={(_model.IsInstantCopy ? 1 : 0)} text={(_model.IsInstantText ? 1 : 0)} w={frame.Image.Width} h={frame.Image.Height}");
        }
        finally
        {
            _isBusy = false;
        }
    }

    /// <summary>A press at <paramref name="point"/>: grabs a handle, draws, starts text, moves the selection or starts a new one.</summary>
    public QuickCapturePress PointerDown(CapturePoint point)
    {
        if (!_model.IsActive || _isBusy)
        {
            return QuickCapturePress.None;
        }
        if (_model.Selection is { } selection)
        {
            if (_model.HitHandle(point) is { } handle)
            {
                _drag = Drag.Resizing;
                _dragHandle = handle;
                return QuickCapturePress.None;
            }
            if (selection.Contains(point))
            {
                return PressInside(point);
            }
        }
        _drag = Drag.Selecting;
        _model.BeginSelection(point);
        Push();
        return QuickCapturePress.None;
    }

    /// <summary>The pointer moved to <paramref name="point"/> while pressed; <paramref name="isShift"/> snaps lines to 45°.</summary>
    public void PointerMove(CapturePoint point, bool isShift)
    {
        switch (_drag)
        {
            case Drag.Selecting:
                _model.UpdateSelection(point);
                break;
            case Drag.Moving:
                _model.MoveSelection(point.X - _dragLast.X, point.Y - _dragLast.Y);
                _dragLast = point;
                break;
            case Drag.Resizing:
                _model.ResizeSelection(_dragHandle, point);
                break;
            case Drag.Annotating:
                _model.ContinueAnnotation(point, isShift);
                break;
            default:
                return;
        }
        Push();
    }

    /// <summary>The pointer was released: ends the drag, and in instant-copy mode copies the new selection.</summary>
    public async Task PointerUpAsync()
    {
        var drag = _drag;
        _drag = Drag.None;
        switch (drag)
        {
            case Drag.Selecting:
                _model.EndSelection();
                if (_model.IsInstantCopy && _model.Selection is not null)
                {
                    await RunAsync(QuickCaptureAction.Copy);
                    return;
                }
                break;
            case Drag.Annotating:
                _model.EndAnnotation();
                break;
            case Drag.None:
                return;
            default:
                break;
        }
        Push();
    }

    /// <summary>A double-click: with the Select tool inside the selection it copies, as Enter does.</summary>
    public async Task DoubleTapAsync(CapturePoint point)
    {
        if (_model.Tool == QuickCaptureTool.Select && _model.Selection is { } selection && selection.Contains(point))
        {
            await RunAsync(QuickCaptureAction.Copy);
        }
    }

    /// <summary>A wheel turn: away from the user thickens the stroke, towards thins it.</summary>
    public void Wheel(int delta)
    {
        if (delta == 0 || !_model.IsActive)
        {
            return;
        }
        _model.AdjustThickness(delta > 0 ? QuickCaptureLimits.ThicknessStep : -QuickCaptureLimits.ThicknessStep);
        Push();
    }

    /// <summary>Runs what a key or toolbar button asked for.</summary>
    public async Task ApplyAsync(QuickCaptureIntent intent)
    {
        if (!_model.IsActive)
        {
            return;
        }
        switch (intent.Kind)
        {
            case QuickCaptureIntentKind.Action:
                await RunAsync(intent.Action);
                return;
            case QuickCaptureIntentKind.Tool:
                _model.SelectTool(intent.Tool);
                break;
            case QuickCaptureIntentKind.SelectAll:
                _model.SelectFullScreen();
                if (_model.IsInstantCopy && _model.Selection is not null)
                {
                    await RunAsync(QuickCaptureAction.Copy);
                    return;
                }
                break;
            case QuickCaptureIntentKind.Undo:
                _model.Undo();
                break;
            case QuickCaptureIntentKind.Redo:
                _model.Redo();
                break;
            case QuickCaptureIntentKind.CycleInk:
                _model.SelectInk(QuickCaptureInks.Next(_model.Ink));
                break;
            case QuickCaptureIntentKind.Thickness:
                _model.AdjustThickness(intent.Amount);
                break;
            default:
                _model.MoveSelection(intent.Dx, intent.Dy);
                break;
        }
        Push();
    }

    /// <summary>Opens or closes the colour swatches.</summary>
    public void ToggleColorPicker()
    {
        _model.ToggleColorPicker();
        Push();
    }

    /// <summary>Picks an ink from the swatches.</summary>
    public void SelectInk(QuickCaptureInk ink)
    {
        _model.SelectInk(ink);
        Push();
    }

    /// <summary>Adds the typed note at <paramref name="origin"/>.</summary>
    public void CommitText(string text, CapturePoint origin)
    {
        _model.AddText(text, origin);
        Push();
    }

    /// <summary>Runs an action button: copy, save, pin, OCR or close. Ignored while another runs.</summary>
    public async Task RunAsync(QuickCaptureAction action)
    {
        if (!_model.IsActive || _isBusy)
        {
            return;
        }
        if (action == QuickCaptureAction.Close)
        {
            AppLog.Info("quick_capture action=cancelled");
            Stop();
            return;
        }
        if (_model.Selection is null || _frame is null)
        {
            return;
        }
        _isBusy = true;
        try
        {
            await (action switch
            {
                // In Screen OCR "copy" is the text: the release, A and Enter all copy what the selection says.
                QuickCaptureAction.Copy => _model.IsInstantText ? CopyScreenTextAsync() : CopyAsync(),
                QuickCaptureAction.Save => SaveAsync(),
                QuickCaptureAction.Pin => PinAsync(),
                _ => ReadTextAsync(),
            });
        }
        finally
        {
            _isBusy = false;
        }
    }

    /// <summary>
    /// Moves the open capture onto <paramref name="frame"/>, another frozen monitor the user pressed on: the
    /// selection and annotations start over there, while the mode, ink and thickness stay. Ignored mid-drag,
    /// mid-export or for the frame already in use.
    /// </summary>
    public void Retarget(QuickCaptureFrame frame)
    {
        ArgumentNullException.ThrowIfNull(frame);
        if (!_model.IsActive || _isBusy || _drag != Drag.None || ReferenceEquals(frame, _frame))
        {
            return;
        }
        var mode = _model.IsInstantText ? QuickCaptureMode.InstantText
            : _model.IsInstantCopy ? QuickCaptureMode.InstantCopy
            : QuickCaptureMode.Editor;
        _frame = frame;
        _committedPreview = frame.Image;
        _composedMarks = [];
        _model.Start(frame.Screen.CanvasWidth, frame.Screen.CanvasHeight, mode);
        driver.Show(frame, _model.Snapshot());
        AppLog.Info($"quick_capture action=retargeted w={frame.Image.Width} h={frame.Image.Height}");
    }

    /// <summary>The frozen monitor the capture works on, or null when none is open.</summary>
    public QuickCaptureFrame? Frame => _frame;

    /// <summary>Cancels the capture and lets go of the frozen frame.</summary>
    public void Stop()
    {
        _model.Stop();
        _frame = null;
        _committedPreview = null;
        _drag = Drag.None;
        driver.Close();
    }

    /// <summary>The file name the save dialog suggests, the Mac's pattern.</summary>
    public static string SuggestedFileName(DateTime at) =>
        $"Screenshot {at.ToString("yyyy-MM-dd 'at' HH.mm.ss", System.Globalization.CultureInfo.InvariantCulture)}.png";

    private QuickCapturePress PressInside(CapturePoint point)
    {
        switch (_model.Tool)
        {
            case QuickCaptureTool.Text:
                return QuickCapturePress.BeginText;
            case QuickCaptureTool.Select:
                _drag = Drag.Moving;
                _dragLast = point;
                return QuickCapturePress.None;
            default:
                _drag = Drag.Annotating;
                _model.BeginAnnotation(point);
                Push();
                return QuickCapturePress.None;
        }
    }

    private async Task CopyAsync()
    {
        var image = await RenderAsync();
        var count = _model.Annotations.Count;
        Stop();
        if (image is null)
        {
            driver.ShowStatus("Couldn't copy screenshot.", QuickCaptureStatusKind.Failure);
            return;
        }
        var isCopied = await WithinClipboardLimitAsync(driver.CopyImageAsync(image));
        AppLog.Info($"quick_capture action=copy ok={(isCopied ? 1 : 0)} w={image.Width} h={image.Height} annotations={count}");
        driver.ShowStatus(
            isCopied ? $"Screenshot copied ({image.Width}×{image.Height})" : "Couldn't copy screenshot.",
            isCopied ? QuickCaptureStatusKind.Success : QuickCaptureStatusKind.Failure);
    }

    private async Task SaveAsync()
    {
        var image = await RenderAsync();
        var count = _model.Annotations.Count;
        if (image is null)
        {
            Stop();
            driver.ShowStatus("Couldn't save screenshot.", QuickCaptureStatusKind.Failure);
            return;
        }
        var saved = await driver.SaveImageAsync(image, SuggestedFileName(DateTime.Now));
        Stop();
        AppLog.Info($"quick_capture action=save saved={(saved == true ? 1 : 0)} w={image.Width} h={image.Height} annotations={count}");
        if (saved is { } isSaved)
        {
            driver.ShowStatus(
                isSaved ? $"Screenshot saved ({image.Width}×{image.Height})" : "Couldn't save screenshot.",
                isSaved ? QuickCaptureStatusKind.Success : QuickCaptureStatusKind.Failure);
        }
    }

    private async Task PinAsync()
    {
        var image = await RenderAsync();
        var count = _model.Annotations.Count;
        var scale = _frame?.Screen.Scale ?? 1;
        Stop();
        if (image is null)
        {
            driver.ShowStatus("Couldn't pin screenshot.", QuickCaptureStatusKind.Failure);
            return;
        }
        var isPinned = await driver.PinImageAsync(image, scale);
        AppLog.Info($"quick_capture action=pin ok={(isPinned ? 1 : 0)} w={image.Width} h={image.Height} annotations={count}");
        driver.ShowStatus(
            isPinned ? $"Screenshot pinned ({image.Width}×{image.Height})" : "Couldn't pin screenshot.",
            isPinned ? QuickCaptureStatusKind.Success : QuickCaptureStatusKind.Failure);
    }

    // The text is read from the bare frame: a highlight or a redaction box would only hide letters.
    private async Task ReadTextAsync()
    {
        var clean = QuickCaptureRaster.Export(_frame!.Image, _frame.Screen, _model.Selection, null)!;
        Stop();
        driver.ShowStatus("Reading text…", QuickCaptureStatusKind.Progress);
        var lines = await driver.ReadTextAsync(clean);
        if (lines is null)
        {
            AppLog.Info($"quick_capture action=ocr engine=0 w={clean.Width} h={clean.Height}");
            driver.ShowStatus("No text recognizer is installed for your languages.", QuickCaptureStatusKind.Failure);
            return;
        }
        if (lines.Count == 0)
        {
            AppLog.Info($"quick_capture action=ocr lines=0 w={clean.Width} h={clean.Height}");
            driver.ShowStatus("No text found in that area.", QuickCaptureStatusKind.Failure);
            return;
        }
        var isCopied = await WithinClipboardLimitAsync(driver.CopyTextAsync(string.Join('\n', lines)));
        AppLog.Info($"quick_capture action=ocr ok={(isCopied ? 1 : 0)} lines={lines.Count} w={clean.Width} h={clean.Height}");
        var noun = lines.Count == 1 ? "line" : "lines";
        driver.ShowStatus(
            isCopied ? $"Copied {lines.Count} {noun} of text" : "Couldn't copy text.",
            isCopied ? QuickCaptureStatusKind.Success : QuickCaptureStatusKind.Failure);
    }

    // Screen OCR: the bare frame's selection is read, the text is copied, and only counts are logged.
    private async Task CopyScreenTextAsync()
    {
        var clean = QuickCaptureRaster.Export(_frame!.Image, _frame.Screen, _model.Selection, null)!;
        Stop();
        driver.ShowStatus(ScreenOcr.ReadingText, QuickCaptureStatusKind.Progress);
        var result = await RecognizeAsync(clean);
        var text = result.Outcome == ScreenTextOutcome.Text ? ScreenOcr.Join(result.Lines) : "";
        if (text.Length == 0)
        {
            var outcome = result.Outcome == ScreenTextOutcome.Text ? ScreenTextOutcome.NoText : result.Outcome;
            AppLog.Info($"screen_ocr outcome={outcome} w={clean.Width} h={clean.Height}");
            driver.ShowStatus(ScreenOcr.LineFor(outcome), QuickCaptureStatusKind.Failure);
            return;
        }
        var chars = ScreenOcr.CountChars(text);
        var isCopied = await WithinClipboardLimitAsync(driver.CopyTextAsync(text));
        AppLog.Info($"screen_ocr outcome=text ok={(isCopied ? 1 : 0)} lines={result.Lines.Count} chars={chars} w={clean.Width} h={clean.Height}");
        driver.ShowStatus(
            isCopied ? ScreenOcr.CopiedText(chars) : ScreenOcr.CopyFailedText,
            isCopied ? QuickCaptureStatusKind.Success : QuickCaptureStatusKind.Failure);
    }

    private async Task<ScreenTextResult> RecognizeAsync(CaptureImage image)
    {
        try
        {
            if (TextEngine is { } engine)
            {
                return await engine.RecognizeAsync(image);
            }
            return await driver.ReadTextAsync(image) is { } lines
                ? new ScreenTextResult(lines.Count > 0 ? ScreenTextOutcome.Text : ScreenTextOutcome.NoText, lines)
                : ScreenTextResult.Of(ScreenTextOutcome.NoEngine);
        }
        catch (Exception e) when (e is InvalidOperationException or ArgumentException or System.Runtime.InteropServices.COMException or TimeoutException)
        {
            AppLog.Warn($"screen_ocr action=failed type={e.GetType().Name}");
            return ScreenTextResult.Of(ScreenTextOutcome.Failed);
        }
    }

    private async Task<bool> WithinClipboardLimitAsync(Task<bool> write)
    {
        try
        {
            return await write.WaitAsync(clipboardLimit);
        }
        catch (TimeoutException)
        {
            AppLog.Warn("quick_capture action=clipboard_timeout");
            return false;
        }
    }

    // The shapes are rendered before the overlay closes: the render needs the live window.
    private async Task<CaptureImage?> RenderAsync()
    {
        var frame = _frame!;
        var composed = Preview();
        var hasShapes = _model.Annotations.Any(a => !a.IsRaster);
        var shapes = hasShapes ? await driver.RenderShapesAsync() : null;
        if (hasShapes && shapes is null)
        {
            AppLog.Warn("quick_capture action=render_failed");
            return null;
        }
        return QuickCaptureRaster.Export(composed, frame.Screen, _model.Selection, shapes);
    }

    private void Push()
    {
        if (!_model.IsActive || _frame is null)
        {
            return;
        }
        var before = _committedPreview;
        var preview = Preview();
        // The frame under the shapes is sent only when the committed raster marks changed: a mark being
        // dragged is drawn by the view as a vector, so a move never composes or uploads a frame.
        var hasPreviewChanged = !ReferenceEquals(before, preview);
        driver.Update(_model.Snapshot(), hasPreviewChanged ? preview : null);
    }

    // The committed marks are composed again only when the raster marks change.
    private CaptureImage Preview()
    {
        var frame = _frame!;
        var raster = _model.Annotations.Where(a => a.IsRaster).ToArray();
        if (!raster.SequenceEqual(_composedMarks, ReferenceEqualityComparer.Instance))
        {
            _committedPreview = raster.Length == 0 ? frame.Image : QuickCaptureRaster.Compose(frame.Image, frame.Screen, raster);
            _composedMarks = raster;
        }
        return _committedPreview!;
    }
}

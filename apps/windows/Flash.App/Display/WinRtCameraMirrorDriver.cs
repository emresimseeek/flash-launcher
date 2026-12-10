using Flash.Kit.Display;
using Windows.Graphics.Imaging;
using Windows.Media.Capture;
using Windows.Media.Capture.Frames;
using Windows.Media.MediaProperties;

namespace Flash.App.Display;

/// <summary>
/// Pure WinRT <see cref="MediaCapture"/> and <see cref="MediaFrameReader"/> live camera preview driver.
/// Streams frames strictly in memory (zero disk writes) and immediately stops and disposes the camera
/// session on hide, Escape, or shutdown so the hardware LED turns off immediately.
/// Zero hand-written P/Invoke and zero reflection.
/// </summary>
internal sealed partial class WinRtCameraMirrorDriver : ICameraMirrorDriver, IDisposable
{
    private readonly SemaphoreSlim _gate = new(1, 1);
    private MediaCapture? _capture;
    private MediaFrameReader? _reader;
    private int _frameBusy;
    private bool _disposed;

    /// <summary>Raised off the UI thread with a converted BGRA8 premultiplied frame; receiver owns disposal.</summary>
    public event Action<SoftwareBitmap>? FrameReady;

    /// <inheritdoc />
    public async Task<CameraMirrorPermission> StartSessionAsync(CancellationToken ct = default)
    {
        if (_disposed)
        {
            return CameraMirrorPermission.Unavailable;
        }

        await _gate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            await StopLockedAsync().ConfigureAwait(false);

            var groups = await MediaFrameSourceGroup.FindAllAsync().AsTask(ct).ConfigureAwait(false);
            MediaFrameSourceGroup? selectedGroup = null;
            MediaFrameSourceInfo? selectedInfo = null;

            for (var i = 0; i < groups.Count && selectedInfo is null; i++)
            {
                var group = groups[i];
                for (var j = 0; j < group.SourceInfos.Count; j++)
                {
                    var info = group.SourceInfos[j];
                    if (info.SourceKind == MediaFrameSourceKind.Color
                        && (info.MediaStreamType == MediaStreamType.VideoPreview
                            || info.MediaStreamType == MediaStreamType.VideoRecord))
                    {
                        selectedGroup = group;
                        selectedInfo = info;
                        break;
                    }
                }
            }

            if (selectedGroup is null || selectedInfo is null)
            {
                return CameraMirrorPermission.Unavailable;
            }

            var capture = new MediaCapture();
            var settings = new MediaCaptureInitializationSettings
            {
                SourceGroup = selectedGroup,
                SharingMode = MediaCaptureSharingMode.SharedReadOnly,
                StreamingCaptureMode = StreamingCaptureMode.Video,
                MemoryPreference = MediaCaptureMemoryPreference.Cpu,
            };

            try
            {
                await capture.InitializeAsync(settings).AsTask(ct).ConfigureAwait(false);
            }
            catch (UnauthorizedAccessException)
            {
                capture.Dispose();
                return CameraMirrorPermission.Denied;
            }
            catch (OperationCanceledException)
            {
                capture.Dispose();
                throw;
            }
            catch
            {
                capture.Dispose();
                return CameraMirrorPermission.Unavailable;
            }

            if (!capture.FrameSources.TryGetValue(selectedInfo.Id, out var frameSource))
            {
                capture.Dispose();
                return CameraMirrorPermission.Unavailable;
            }

            MediaFrameReader? reader = null;
            try
            {
                reader = await capture
                    .CreateFrameReaderAsync(frameSource, MediaEncodingSubtypes.Bgra8)
                    .AsTask(ct)
                    .ConfigureAwait(false);
                reader.FrameArrived += OnFrameArrived;

                var status = await reader.StartAsync().AsTask(ct).ConfigureAwait(false);
                if (status != MediaFrameReaderStartStatus.Success || _disposed || ct.IsCancellationRequested)
                {
                    reader.FrameArrived -= OnFrameArrived;
                    if (status == MediaFrameReaderStartStatus.Success)
                    {
                        try
                        {
                            await reader.StopAsync().AsTask().ConfigureAwait(false);
                        }
                        catch
                        {
                            // Ignore stop races during teardown.
                        }
                    }
                    reader.Dispose();
                    capture.Dispose();
                    return CameraMirrorPermission.Unavailable;
                }

                _capture = capture;
                _reader = reader;
                return CameraMirrorPermission.Authorized;
            }
            catch (OperationCanceledException)
            {
                if (reader is not null)
                {
                    reader.FrameArrived -= OnFrameArrived;
                    reader.Dispose();
                }
                capture.Dispose();
                throw;
            }
            catch
            {
                if (reader is not null)
                {
                    reader.FrameArrived -= OnFrameArrived;
                    reader.Dispose();
                }
                capture.Dispose();
                return CameraMirrorPermission.Unavailable;
            }
        }
        finally
        {
            _gate.Release();
        }
    }

    /// <inheritdoc />
    public async Task StopSessionAsync()
    {
        if (_disposed)
        {
            return;
        }
        await _gate.WaitAsync().ConfigureAwait(false);
        try
        {
            await StopLockedAsync().ConfigureAwait(false);
        }
        finally
        {
            _gate.Release();
        }
    }

    /// <inheritdoc />
    public bool OpenPrivacySettings()
    {
        try
        {
            _ = Windows.System.Launcher.LaunchUriAsync(new Uri("ms-settings:privacy-webcam"));
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        try
        {
            StopLockedSync();
        }
        finally
        {
            _gate.Dispose();
        }
    }

    private void OnFrameArrived(MediaFrameReader sender, MediaFrameArrivedEventArgs args)
    {
        if (_disposed || Interlocked.CompareExchange(ref _frameBusy, 1, 0) != 0)
        {
            return;
        }

        try
        {
            using var frame = sender.TryAcquireLatestFrame();
            using var rawBitmap = frame?.VideoMediaFrame?.SoftwareBitmap;
            if (rawBitmap is null)
            {
                return;
            }

            var converted = SoftwareBitmap.Convert(
                rawBitmap,
                BitmapPixelFormat.Bgra8,
                BitmapAlphaMode.Premultiplied);

            var handler = FrameReady;
            if (handler is not null)
            {
                handler(converted);
            }
            else
            {
                converted.Dispose();
            }
        }
        catch
        {
            // Ignore transient frame drop errors.
        }
        finally
        {
            Interlocked.Exchange(ref _frameBusy, 0);
        }
    }

    private async Task StopLockedAsync()
    {
        var reader = _reader;
        _reader = null;
        if (reader is not null)
        {
            reader.FrameArrived -= OnFrameArrived;
            try
            {
                await reader.StopAsync().AsTask().ConfigureAwait(false);
            }
            catch
            {
                // Ignore stop races.
            }
            reader.Dispose();
        }

        var capture = _capture;
        _capture = null;
        capture?.Dispose();
    }

    private void StopLockedSync()
    {
        var reader = _reader;
        _reader = null;
        if (reader is not null)
        {
            reader.FrameArrived -= OnFrameArrived;
            try
            {
                reader.StopAsync().AsTask().GetAwaiter().GetResult();
            }
            catch
            {
                // Ignore stop races during shutdown.
            }
            reader.Dispose();
        }

        var capture = _capture;
        _capture = null;
        capture?.Dispose();
    }
}

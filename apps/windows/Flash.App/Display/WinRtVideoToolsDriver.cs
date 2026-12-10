using System.Diagnostics;
using Flash.Kit.Display;
using Windows.Media.MediaProperties;
using Windows.Media.Transcoding;
using Windows.Storage;

namespace Flash.App.Display;

/// <summary>
/// Pure WinRT <see cref="MediaTranscoder"/> and <see cref="MediaEncodingProfile"/> video tools driver.
/// Executes all media probing and transcoding off the UI thread with progress and cancellation support.
/// Zero external binaries, zero hand-written P/Invoke, and zero reflection.
/// </summary>
internal sealed partial class WinRtVideoToolsDriver : IVideoToolsDriver
{
    /// <inheritdoc />
    public Task<VideoProbeInfo?> ProbeAsync(string inputPath, CancellationToken ct = default) =>
        Task.Run(() => ProbeInternalAsync(inputPath, ct), ct);

    /// <inheritdoc />
    public Task<bool> ExportAsync(
        VideoExportRequest request,
        IProgress<double>? progress = null,
        CancellationToken ct = default) =>
        Task.Run(() => ExportInternalAsync(request, progress, ct), ct);

    /// <inheritdoc />
    public bool RevealOutput(string outputPath)
    {
        if (string.IsNullOrWhiteSpace(outputPath) || !File.Exists(outputPath))
        {
            return false;
        }
        try
        {
            var psi = new ProcessStartInfo("explorer.exe")
            {
                UseShellExecute = false,
            };
            psi.ArgumentList.Add("/select," + outputPath);
            _ = Process.Start(psi);
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static async Task<VideoProbeInfo?> ProbeInternalAsync(string inputPath, CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(inputPath) || !File.Exists(inputPath))
        {
            return null;
        }
        try
        {
            var file = await StorageFile.GetFileFromPathAsync(inputPath).AsTask(ct).ConfigureAwait(false);
            var props = await file.Properties.GetVideoPropertiesAsync().AsTask(ct).ConfigureAwait(false);
            return new VideoProbeInfo(
                DurationSeconds: props.Duration.TotalSeconds,
                Width: (int)props.Width,
                Height: (int)props.Height);
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch
        {
            return null;
        }
    }

    private static async Task<bool> ExportInternalAsync(
        VideoExportRequest request,
        IProgress<double>? progress,
        CancellationToken ct)
    {
        var outDir = Path.GetDirectoryName(request.OutputPath);
        var outName = Path.GetFileName(request.OutputPath);
        if (string.IsNullOrWhiteSpace(outDir) || string.IsNullOrWhiteSpace(outName))
        {
            return false;
        }

        var createdDest = false;
        try
        {
            var sourceFile = await StorageFile.GetFileFromPathAsync(request.InputPath).AsTask(ct).ConfigureAwait(false);
            var folder = await StorageFolder.GetFolderFromPathAsync(outDir).AsTask(ct).ConfigureAwait(false);
            var destFile = await folder
                .CreateFileAsync(outName, CreationCollisionOption.FailIfExists)
                .AsTask(ct)
                .ConfigureAwait(false);
            createdDest = true;

            var profile = BuildProfile(request.Mode, request.Preset);
            var transcoder = new MediaTranscoder
            {
                HardwareAccelerationEnabled = true,
            };

            if (request.Mode == VideoToolMode.Trim && request.TrimRange is { } trim)
            {
                transcoder.TrimStartTime = TimeSpan.FromSeconds(trim.StartSeconds);
                transcoder.TrimStopTime = TimeSpan.FromSeconds(trim.EndSeconds);
            }

            var prepared = await transcoder
                .PrepareFileTranscodeAsync(sourceFile, destFile, profile)
                .AsTask(ct)
                .ConfigureAwait(false);

            if (!prepared.CanTranscode)
            {
                TryDeletePartialFile(request.OutputPath);
                return false;
            }

            await prepared.TranscodeAsync().AsTask(ct, progress).ConfigureAwait(false);
            return true;
        }
        catch (OperationCanceledException)
        {
            if (createdDest)
            {
                TryDeletePartialFile(request.OutputPath);
            }
            throw;
        }
        catch
        {
            if (createdDest)
            {
                TryDeletePartialFile(request.OutputPath);
            }
            return false;
        }
    }

    private static MediaEncodingProfile BuildProfile(VideoToolMode mode, VideoCompressPreset preset)
    {
        if (mode == VideoToolMode.ExtractAudio)
        {
            return MediaEncodingProfile.CreateM4a(AudioEncodingQuality.High);
        }

        var quality = preset switch
        {
            VideoCompressPreset.Fhd1080High => VideoEncodingQuality.HD1080p,
            VideoCompressPreset.CompactShare => VideoEncodingQuality.Wvga,
            _ => VideoEncodingQuality.HD720p,
        };
        return MediaEncodingProfile.CreateMp4(quality);
    }

    private static void TryDeletePartialFile(string path)
    {
        try
        {
            if (File.Exists(path))
            {
                File.Delete(path);
            }
        }
        catch
        {
            // Ignore cleanup failures.
        }
    }
}

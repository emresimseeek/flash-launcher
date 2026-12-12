using Flash.Kit.Support;

namespace Flash.Kit.Dictation;

/// <summary>
/// The local whisper.cpp GGML models under <c>%LOCALAPPDATA%\Flash\models\whisper</c>. A model is fetched only
/// when the user presses Download and removed only when they press Delete; dictation itself never opens the
/// network. A download lands in a ".part" file and is moved into place only when complete, so a cut-off
/// transfer never looks installed.
/// </summary>
public sealed class WhisperModelManager(string folder, HttpClient? http = null)
{
    /// <summary>Where the models come from (the whisper.cpp project's published GGML files).</summary>
    public const string SourceBase = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";

    private readonly Dictionary<string, CancellationTokenSource> _downloads = new(StringComparer.Ordinal);

    /// <summary>The default folder: <c>%LOCALAPPDATA%\Flash\models\whisper</c>.</summary>
    public static string DefaultFolder() =>
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Flash", "models", "whisper");

    /// <summary>The models folder.</summary>
    public string Folder { get; } = folder;

    /// <summary>Raised when a model was installed, removed, or a download moved on.</summary>
    public event Action? Changed;

    /// <summary>The approximate download size of a model, in MB, for the picker.</summary>
    public static int SizeMb(string model) => model switch
    {
        "tiny" => 75,
        "small" => 466,
        _ => 142,
    };

    /// <summary>The file name of a model.</summary>
    public static string FileName(string model) => $"ggml-{model}.bin";

    /// <summary>The download address of a model.</summary>
    public static Uri SourceOf(string model) => new(SourceBase + FileName(model));

    /// <summary>The full path of a model.</summary>
    public string PathOf(string model) => System.IO.Path.Combine(Folder, FileName(model));

    /// <summary>Whether a model is on disk.</summary>
    public bool IsInstalled(string model) => File.Exists(PathOf(model));

    /// <summary>Whether a model is downloading now.</summary>
    public bool IsDownloading(string model) => _downloads.ContainsKey(model);

    /// <summary>The fraction downloaded (0 to 1) while downloading, else null.</summary>
    public double? Progress(string model) => _progress.TryGetValue(model, out var p) ? p : null;

    private readonly Dictionary<string, double> _progress = new(StringComparer.Ordinal);

    /// <summary>The line the settings page shows for a model.</summary>
    public string StatusLine(string model)
    {
        if (Progress(model) is { } p)
        {
            return $"Downloading… {Math.Round(p * 100):0}%";
        }
        if (IsInstalled(model))
        {
            var mb = new FileInfo(PathOf(model)).Length / (1024 * 1024);
            return $"Installed ({mb} MB)";
        }
        return $"Not downloaded (about {SizeMb(model)} MB)";
    }

    /// <summary>Downloads a model; false when the transfer failed or was cancelled (nothing is left behind).</summary>
    public async Task<bool> DownloadAsync(string model, CancellationToken ct = default)
    {
        if (http is null || IsDownloading(model) || IsInstalled(model))
        {
            return IsInstalled(model);
        }
        using var cts = CancellationTokenSource.CreateLinkedTokenSource(ct);
        _downloads[model] = cts;
        _progress[model] = 0;
        Changed?.Invoke();
        var part = PathOf(model) + ".part";
        try
        {
            Directory.CreateDirectory(Folder);
            using var response = await http.GetAsync(SourceOf(model), HttpCompletionOption.ResponseHeadersRead, cts.Token).ConfigureAwait(true);
            if (!response.IsSuccessStatusCode)
            {
                AppLog.Warn($"whisper model download refused status={(int)response.StatusCode}");
                return false;
            }
            var total = response.Content.Headers.ContentLength;
            await using (var source = await response.Content.ReadAsStreamAsync(cts.Token).ConfigureAwait(true))
            await using (var target = new FileStream(part, FileMode.Create, FileAccess.Write, FileShare.None))
            {
                var buffer = new byte[81920];
                long written = 0;
                int read;
                while ((read = await source.ReadAsync(buffer, cts.Token).ConfigureAwait(true)) > 0)
                {
                    await target.WriteAsync(buffer.AsMemory(0, read), cts.Token).ConfigureAwait(true);
                    written += read;
                    if (total is > 0)
                    {
                        // One change per whole percent: a redraw per buffer would be thousands of page rebuilds.
                        var before = Math.Floor(_progress[model] * 100);
                        _progress[model] = Math.Min(1.0, (double)written / total.Value);
                        if (Math.Floor(_progress[model] * 100) > before)
                        {
                            Changed?.Invoke();
                        }
                    }
                }
                if (written == 0 || (total is > 0 && written != total.Value))
                {
                    AppLog.Warn("whisper model download incomplete");
                    return false;
                }
            }
            File.Move(part, PathOf(model), overwrite: true);
            AppLog.Info("whisper model installed");
            return true;
        }
        catch (Exception e) when (e is HttpRequestException or IOException or UnauthorizedAccessException or OperationCanceledException)
        {
            AppLog.Warn($"whisper model download failed type={e.GetType().Name}");
            return false;
        }
        finally
        {
            _ = _downloads.Remove(model);
            _ = _progress.Remove(model);
            TryDelete(part);
            Changed?.Invoke();
        }
    }

    /// <summary>Cancels a running download.</summary>
    public void CancelDownload(string model)
    {
        if (_downloads.TryGetValue(model, out var cts))
        {
            cts.Cancel();
        }
    }

    /// <summary>Removes a model; false when it was not there or could not be removed.</summary>
    public bool Delete(string model)
    {
        var path = PathOf(model);
        if (!File.Exists(path))
        {
            return false;
        }
        var removed = TryDelete(path);
        Changed?.Invoke();
        return removed;
    }

    private static bool TryDelete(string path)
    {
        try
        {
            if (File.Exists(path))
            {
                File.Delete(path);
            }
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"whisper model file not removed type={e.GetType().Name}");
            return false;
        }
    }
}

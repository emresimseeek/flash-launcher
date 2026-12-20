using Flash.Kit.Dictation;

namespace Flash.App;

/// <summary>
/// Local Whisper's setup, found again at every start: the whisper.cpp program the user installed (in the model
/// folder or on PATH; Flash downloads none) and the chosen model. Nothing here runs unless Local Whisper is picked.
/// </summary>
public partial class App
{
    /// <summary>The whisper.cpp program Local Whisper would run, or null.</summary>
    private string? LocalWhisperBinaryPath() =>
        WhisperBinary.Find(WhisperModels().Folder, File.Exists, Environment.GetEnvironmentVariable("PATH"));

    private WhisperSetup LocalWhisperSetup()
    {
        var settings = CurrentDictationSettings();
        var models = WhisperModels();
        var modelId = settings.Engine == DictationValues.HybridWhisper
            ? ResolveHybridModel(models, settings.WhisperModel)
            : settings.WhisperModel;
        string? prompt = null;
        if (_coreClient is { } client)
        {
            try
            {
                var appId = DictationTargetApp() ?? "";
                var contextTerms = settings.AutoContext && appId.Length > 0
                    ? new[] { Path.GetFileNameWithoutExtension(appId) }.Where(s => s.Length >= 3).ToArray()
                    : [];
                var hints = DictationJson.Hints(client.DictationCommandJson(DictationJson.ResolveHints(appId, settings.Language, contextTerms)));
                if (!string.IsNullOrWhiteSpace(hints.WhisperPrompt))
                {
                    prompt = hints.WhisperPrompt;
                }
            }
            catch (Flash.Core.FlashException)
            {
                // Fall back to unprompted Whisper if core hints are unavailable.
            }
        }
        return new WhisperSetup(
            LocalWhisperBinaryPath(),
            modelId is not null && models.IsInstalled(modelId) ? models.PathOf(modelId) : null,
            settings.Language,
            prompt);
    }

    private static string? ResolveHybridModel(WhisperModelManager models, string configured)
    {
        if (models.IsInstalled(DictationValues.TurboModel))
        {
            return DictationValues.TurboModel;
        }
        if (models.IsInstalled(configured))
        {
            return configured;
        }
        if (models.IsInstalled("small"))
        {
            return "small";
        }
        return models.IsInstalled("base") ? "base" : null;
    }

    private bool IsHybridWhisperReady()
    {
        if (LocalWhisperBinaryPath() is null)
        {
            return false;
        }
        return ResolveHybridModel(WhisperModels(), CurrentDictationSettings().WhisperModel) is not null;
    }

    private void TriggerTurboAutoDownload()
    {
        if (!CurrentDictationSettings().AutoDownloadTurbo || LocalWhisperBinaryPath() is null)
        {
            return;
        }
        WhisperModels().EnsureAutoDownload(DictationValues.TurboModel);
    }

    // Checked before anything is recorded, so a missing program or model is explained instead of a silent failure.
    private string? LocalWhisperRefusal()
    {
        if (CurrentDictationSettings().Engine != DictationValues.WhisperLocal)
        {
            return null;
        }
        var setup = LocalWhisperSetup();
        return setup.Model is null ? LocalWhisperEngine.MissingModelText
            : setup.Binary is null ? LocalWhisperEngine.MissingBinaryText
            : null;
    }
}

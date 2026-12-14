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
        return new WhisperSetup(
            LocalWhisperBinaryPath(),
            models.IsInstalled(settings.WhisperModel) ? models.PathOf(settings.WhisperModel) : null,
            settings.Language);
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

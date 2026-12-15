namespace Flash.Kit.AI;

/// <summary>
/// The Selection AI palette's state: the selected text it works on, the presets in one-keystroke order (the
/// built-in writing presets first, then the user's), an ad-hoc instruction, Translate with the recent languages,
/// and the one stream it started, so a chat answering at the same time never shows here. Replace and Insert
/// Below use the core's cleaned answer. The selection and answers are the user's and are never logged.
/// </summary>
public sealed class AiSelectionPalette
{
    /// <summary>The built-in presets in the palette's order; the rest follow by title, then the user's own.</summary>
    public static IReadOnlyList<string> BuiltinOrder { get; } =
    [
        "builtin.fix_spelling",
        "builtin.improve_writing",
        "builtin.make_concise",
        "builtin.professional_tone",
        "builtin.friendly_tone",
        "builtin.translate",
        "builtin.summarize",
        "builtin.explain_simply",
        "builtin.find_bugs",
    ];

    /// <summary>The languages offered before the user translated anything.</summary>
    public static IReadOnlyList<string> DefaultLanguages { get; } = ["English", "Turkish", "German"];

    /// <summary>How many recent languages are kept.</summary>
    public const int RecentLanguagesLimit = 5;

    /// <summary>The built-in preset that takes a language.</summary>
    public const string TranslateId = "builtin.translate";

    private readonly AiController _ai;
    private (AiCommand? Preset, string Argument, string Instruction)? _last;

    /// <summary>A palette over <paramref name="selection"/>.</summary>
    public AiSelectionPalette(AiController ai, string selection, IReadOnlyList<string>? recentLanguages = null)
    {
        ArgumentNullException.ThrowIfNull(ai);
        _ai = ai;
        Selection = selection ?? "";
        RecentLanguages = recentLanguages is { Count: > 0 } saved ? saved.Take(RecentLanguagesLimit).ToList() : DefaultLanguages;
        Presets = Ordered(ai.Commands());
    }

    /// <summary>The text the presets work on.</summary>
    public string Selection { get; }

    /// <summary>The app the selection came from, for <c>@window</c>.</summary>
    public string FrontApp { get; init; } = "";

    /// <summary>The presets in palette order.</summary>
    public IReadOnlyList<AiCommand> Presets { get; private set; }

    /// <summary>The languages Translate offers, most recent first.</summary>
    public IReadOnlyList<string> RecentLanguages { get; private set; }

    /// <summary>A model picked for this palette only, or empty for the Quick AI route.</summary>
    public (string Provider, string Model) ModelOverride { get; set; } = ("", "");

    /// <summary>The stream this palette started (0 before one).</summary>
    public ulong StreamId { get; private set; }

    /// <summary>The answer as last seen.</summary>
    public AiStream Reply => _ai.StreamOf(StreamId);

    /// <summary>Whether an answer is arriving or waiting on an approval.</summary>
    public bool IsActive => Reply.IsActive;

    /// <summary>Whether a finished answer has text.</summary>
    public bool HasResult => StreamId != 0 && Reply.Status == AiValues.StatusDone && Reply.Text.Trim().Length > 0;

    /// <summary>How many words the selection has.</summary>
    public int WordCount => Selection.Split((char[])[' ', '\n', '\r', '\t'], StringSplitOptions.RemoveEmptyEntries).Length;

    /// <summary>The selection on one line, cut to <paramref name="max"/> characters with an ellipsis.</summary>
    public string PreviewLine(int max = 90)
    {
        var line = string.Join(' ', Selection.Split((char[])['\n', '\r'], StringSplitOptions.RemoveEmptyEntries)).Trim();
        return line.Length <= max ? line : line[..max] + "…";
    }

    /// <summary>The built-in presets in <see cref="BuiltinOrder"/>, then any other built-in by title, then the user's.</summary>
    public static IReadOnlyList<AiCommand> Ordered(IReadOnlyList<AiCommand> commands)
    {
        ArgumentNullException.ThrowIfNull(commands);
        var rank = BuiltinOrder.Select((id, i) => (id, i)).ToDictionary(p => p.id, p => p.i, StringComparer.Ordinal);
        var builtins = commands.Where(c => c.IsBuiltin)
            .OrderBy(c => rank.GetValueOrDefault(c.Id, int.MaxValue))
            .ThenBy(c => c.Title, StringComparer.OrdinalIgnoreCase);
        return builtins.Concat(commands.Where(c => !c.IsBuiltin)).ToList();
    }

    /// <summary>The presets whose title or slug holds <paramref name="query"/>.</summary>
    public IReadOnlyList<AiCommand> Filter(string query)
    {
        var needle = query.Trim().TrimStart('/');
        return needle.Length == 0
            ? Presets
            : Presets.Where(c => c.Title.Contains(needle, StringComparison.OrdinalIgnoreCase)
                || c.Slug.Contains(needle, StringComparison.OrdinalIgnoreCase)).ToList();
    }

    /// <summary>The preset typed exactly (its title or <c>/slug</c>), or null.</summary>
    public AiCommand? Exact(string typed)
    {
        var text = typed.Trim();
        return Presets.FirstOrDefault(c => string.Equals(c.Title, text, StringComparison.OrdinalIgnoreCase)
            || (c.Slug.Length > 0 && string.Equals("/" + c.Slug, text, StringComparison.OrdinalIgnoreCase)));
    }

    /// <summary>Runs a preset over the selection; Translate needs <paramref name="argument"/> (a language).</summary>
    public bool RunPreset(AiCommand preset, string argument = "")
    {
        ArgumentNullException.ThrowIfNull(preset);
        var (provider, model) = Route(preset);
        if (_ai.Ask(new AiAsk
        {
            CommandId = preset.Id,
            Selection = Selection,
            Argument = argument.Trim(),
            Provider = provider,
            Model = model,
            FrontApp = FrontApp,
        }) is not { } stream)
        {
            return false;
        }
        StreamId = stream.StreamId;
        _last = (preset, argument, "");
        return true;
    }

    /// <summary>Translates the selection into <paramref name="language"/> and remembers the language.</summary>
    public bool Translate(string language)
    {
        var trimmed = language.Trim();
        if (trimmed.Length == 0)
        {
            return false;
        }
        RememberLanguage(trimmed);
        return Presets.FirstOrDefault(c => c.Id == TranslateId) is { } translate
            ? RunPreset(translate, trimmed)
            : RunInstruction($"Translate the selected text to {trimmed}. Return only the translation.");
    }

    /// <summary>Runs an instruction the user typed over the selection.</summary>
    public bool RunInstruction(string instruction)
    {
        var trimmed = instruction.Trim();
        if (trimmed.Length == 0)
        {
            return false;
        }
        var (provider, model) = ModelOverride;
        if (_ai.Ask(new AiAsk
        {
            Prompt = $"{trimmed}\n\nSelected text:\n{Selection}",
            Selection = Selection,
            Provider = provider,
            Model = model,
            FrontApp = FrontApp,
        }) is not { } stream)
        {
            return false;
        }
        StreamId = stream.StreamId;
        _last = (null, "", trimmed);
        return true;
    }

    /// <summary>Runs what was typed: a preset named exactly, else the text as an instruction.</summary>
    public bool Submit(string typed) => Exact(typed) is { } preset
        ? preset.Id == TranslateId ? false : RunPreset(preset)
        : RunInstruction(typed);

    /// <summary>Runs the last preset or instruction again, stopping the answer still arriving.</summary>
    public bool Retry()
    {
        if (_last is not { } last)
        {
            return false;
        }
        if (IsActive)
        {
            _ai.Cancel(StreamId);
        }
        return last.Preset is { } preset ? RunPreset(preset, last.Argument) : RunInstruction(last.Instruction);
    }

    /// <summary>Stops the answer.</summary>
    public void Stop()
    {
        if (StreamId != 0 && IsActive)
        {
            _ai.Cancel(StreamId);
        }
    }

    /// <summary>The finished answer as it replaces the selection (fences and quotes stripped by the core), or empty.</summary>
    public string Result() => HasResult ? _ai.CleanReplacement(Reply.Text) : "";

    /// <summary>The selection with the answer under it, for Insert Below.</summary>
    public string InsertedBelow() => HasResult ? $"{Selection.TrimEnd()}\n\n{Result()}" : "";

    /// <summary>Puts <paramref name="language"/> first in the recent languages.</summary>
    public void RememberLanguage(string language)
    {
        var trimmed = language.Trim();
        if (trimmed.Length == 0)
        {
            return;
        }
        RecentLanguages = new[] { trimmed }
            .Concat(RecentLanguages.Where(l => !string.Equals(l, trimmed, StringComparison.OrdinalIgnoreCase)))
            .Take(RecentLanguagesLimit)
            .ToList();
    }

    // A pick in the palette wins, then the preset's own route; empty lets the core use the Quick AI route.
    private (string Provider, string Model) Route(AiCommand preset) =>
        ModelOverride.Provider.Length > 0 ? ModelOverride
        : preset.Provider.Length > 0 ? (preset.Provider, preset.Model)
        : ("", "");
}

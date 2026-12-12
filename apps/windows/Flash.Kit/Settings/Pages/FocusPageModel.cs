using System.Globalization;
using Flash.Core;
using Flash.Kit.Focus;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Focus: the running session's controls, the <c>[focus]</c> defaults, and the categories with their JSON export
/// and import. Settings writes go through the core, which checks them; session and category commands go through
/// the Focus controller when the app runs one, else straight to the core.
/// </summary>
public sealed class FocusPageModel : PageModel
{
    /// <summary>The sections whose change reloads this model (a FocusChanged event reloads "focus" too).</summary>
    public static IReadOnlyList<string> Sections { get; } = ["focus"];

    private readonly SettingsServices _services;

    /// <summary>A model over the core and the app's Focus controller.</summary>
    public FocusPageModel(ICoreClient core, SettingsServices services) : base(core)
    {
        _services = services;
        if (services.Focus is { } focus)
        {
            focus.Changed += OnFocusChanged;
        }
    }

    /// <summary>Raised when only the running session moved (the countdown, a pause): the view redraws its session part.</summary>
    public event Action? SessionChanged;

    /// <summary>The session now.</summary>
    public FocusState State { get; private set; } = FocusState.Idle;

    /// <summary>The saved categories, by name.</summary>
    public IReadOnlyList<FocusCategory> Categories { get; private set; } = [];

    /// <summary>Default length in minutes.</summary>
    public int DefaultDuration { get; private set; } = 25;

    /// <summary>Default mode.</summary>
    public string DefaultMode { get; private set; } = FocusValues.Block;

    /// <summary>Snooze policy.</summary>
    public string SnoozePolicy { get; private set; } = "5m";

    /// <summary>Open closed apps again when the session ends.</summary>
    public bool RestoreApps { get; private set; } = true;

    /// <summary>Turn on Focus Dimmer with every session.</summary>
    public bool PairDimmer { get; private set; }

    /// <summary>Start Ambient Noise with every session.</summary>
    public bool PairAmbient { get; private set; }

    /// <summary>Start the floating timer with every session.</summary>
    public bool PairPomodoro { get; private set; }

    /// <summary>Show the countdown in the tray.</summary>
    public bool TrayCountdown { get; private set; } = true;

    /// <summary>The status line under the session controls (the last command's result).</summary>
    public string? SessionLine { get; private set; }

    /// <summary>The durations the picker offers, with the configured one included.</summary>
    public IReadOnlyList<int> DurationChoices =>
        FocusValues.DurationChoices.Contains(DefaultDuration)
            ? FocusValues.DurationChoices
            : FocusValues.DurationChoices.Append(DefaultDuration).Order().ToList();

    /// <inheritdoc />
    public override void Reload()
    {
        DefaultDuration = Read("focus.default_duration_min") is { } d && Toml.Int(d) is { } n ? (int)Math.Clamp(n, 1, 480) : 25;
        DefaultMode = FocusValues.ParseMode(Str("focus.default_mode"));
        SnoozePolicy = FocusValues.ParseSnooze(Str("focus.snooze_policy"));
        RestoreApps = Bool("focus.restore_terminated_apps", true);
        PairDimmer = Bool("focus.pair_focus_dimmer", false);
        PairAmbient = Bool("focus.pair_ambient_noise", false);
        PairPomodoro = Bool("focus.pair_pomodoro", false);
        TrayCountdown = Bool("focus.show_menubar_countdown", true);
        try
        {
            State = _services.Focus?.Current is { IsRunning: true } live ? live : FocusJson.State(Core.FocusStateJson());
            Categories = FocusJson.Categories(Core.FocusCommandJson(FocusJson.Op("categories_list")));
        }
        catch (FlashException e)
        {
            AppLog.Warn($"focus page not read kind={e.Kind}");
        }
        RaiseChanged();
    }

    /// <summary>Sets the default length.</summary>
    public void SetDefaultDuration(int minutes) =>
        Write("duration", () => Core.SetSetting("focus.default_duration_min", Math.Clamp(minutes, 1, 480).ToString(CultureInfo.InvariantCulture)));

    /// <summary>Sets the default mode.</summary>
    public void SetDefaultMode(string mode) => Write("mode", () => Core.SetSetting("focus.default_mode", Toml.Quote(FocusValues.ParseMode(mode))));

    /// <summary>Sets the snooze policy.</summary>
    public void SetSnoozePolicy(string policy) => Write("snooze", () => Core.SetSetting("focus.snooze_policy", Toml.Quote(FocusValues.ParseSnooze(policy))));

    /// <summary>Turns restore on or off.</summary>
    public void SetRestoreApps(bool on) => WriteBool("restore", "focus.restore_terminated_apps", on);

    /// <summary>Turns dimmer pairing on or off.</summary>
    public void SetPairDimmer(bool on) => WriteBool("pair", "focus.pair_focus_dimmer", on);

    /// <summary>Turns ambient pairing on or off.</summary>
    public void SetPairAmbient(bool on) => WriteBool("pair", "focus.pair_ambient_noise", on);

    /// <summary>Turns timer pairing on or off.</summary>
    public void SetPairPomodoro(bool on) => WriteBool("pair", "focus.pair_pomodoro", on);

    /// <summary>Shows the tray countdown or not.</summary>
    public void SetTrayCountdown(bool on) => WriteBool("tray", "focus.show_menubar_countdown", on);

    /// <summary>Starts a session with a category (null: the first) at the default length.</summary>
    public void Start(string? categoryId) => Session(f => f.Start(categoryId, DefaultDuration), FocusJson.Start(categoryId, DefaultDuration), "Focus started");

    /// <summary>Pauses or resumes.</summary>
    public void PauseOrResume() => Session(f => f.PauseOrResume(), FocusJson.Op(State.Status == FocusStatus.Paused ? "resume" : "pause"), "Focus updated");

    /// <summary>Snoozes for the policy's length.</summary>
    public void Snooze() => Session(f => f.Snooze(), FocusJson.Snooze(null), "Focus snoozed");

    /// <summary>Adds minutes to the session.</summary>
    public void AddMinutes(int minutes) => Session(f => f.AddMinutes(minutes), FocusJson.AddMinutes(minutes), "Focus extended");

    /// <summary>Ends the session.</summary>
    public void Complete() => Session(f => f.Complete(), FocusJson.Op("complete"), "Focus complete");

    /// <summary>Saves a category (a new one when the id is empty); blank names are refused by the core.</summary>
    public bool SaveCategory(FocusCategory category) =>
        Write("categories", () => Core.FocusCommandJson(FocusJson.CategorySave(category)));

    /// <summary>Deletes a category.</summary>
    public bool DeleteCategory(string id) => Write("categories", () => Core.FocusCommandJson(FocusJson.CategoryDelete(id)));

    /// <summary>The categories as a JSON document, or null when the core refused.</summary>
    public string? ExportCategories()
    {
        try
        {
            SetError("transfer", null);
            return FocusJson.Export(Core.FocusCommandJson(FocusJson.Op("categories_export")));
        }
        catch (FlashException e)
        {
            SetError("transfer", e.Message);
            RaiseChanged();
            return null;
        }
    }

    /// <summary>Imports categories from a JSON document: merged by id, or replacing every one.</summary>
    public bool ImportCategories(string json, bool replace) =>
        Write("transfer", () => Core.FocusCommandJson(FocusJson.CategoriesImport(json, replace)));

    /// <summary>The list text of a category's apps or domains: one per line.</summary>
    public static string Lines(IReadOnlyList<string> items) => string.Join('\n', items);

    /// <summary>The items in a multi-line field: trimmed, blanks and repeats dropped.</summary>
    public static IReadOnlyList<string> ParseLines(string text) =>
        text.Split(['\n', '\r', ','], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
            .Distinct(StringComparer.OrdinalIgnoreCase)
            .ToList();

    private void Session(Action<FocusController> viaController, string command, string done)
    {
        if (_services.Focus is { } focus)
        {
            viaController(focus);
            SessionLine = focus.LastLine;
            Reload();
            return;
        }
        try
        {
            _ = Core.FocusCommandJson(command);
            SessionLine = done;
        }
        catch (FlashException e)
        {
            SessionLine = e.Message;
        }
        Reload();
    }

    private void OnFocusChanged()
    {
        if (Disposed)
        {
            _services.Focus!.Changed -= OnFocusChanged;
            return;
        }
        State = _services.Focus!.Current;
        SessionChanged?.Invoke();
    }

    /// <inheritdoc />
    protected override void Released()
    {
        SessionChanged = null;
        if (_services.Focus is { } focus)
        {
            focus.Changed -= OnFocusChanged;
        }
    }

    private void WriteBool(string control, string key, bool on) => Write(control, () => Core.SetSetting(key, on ? "true" : "false"));

    private bool Bool(string key, bool fallback) => Read(key) is { } f && Toml.Bool(f) is { } b ? b : fallback;

    private string? Str(string key) => Read(key) is { } f ? Toml.String(f) : null;
}

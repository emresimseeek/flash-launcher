using Flash.Core;
using Flash.Kit.Settings;

namespace Flash.Kit.Notes;

/// <summary>The <c>[notes]</c> settings the window reads and writes; the core in the app, a fake in the tests.</summary>
public interface INotesSettings
{
    /// <summary>A setting's TOML fragment, or null when it cannot be read.</summary>
    string? Read(string key);

    /// <summary>Writes a setting's TOML fragment; throws <see cref="FlashException"/> when the core refuses.</summary>
    void Write(string key, string fragment);
}

/// <summary>The production adapter over the core's settings calls.</summary>
public sealed class CoreNotesSettings(Core.Core core) : INotesSettings
{
    /// <inheritdoc />
    public string? Read(string key)
    {
        try
        {
            return core.GetSetting(key);
        }
        catch (FlashException)
        {
            return null;
        }
    }

    /// <inheritdoc />
    public void Write(string key, string fragment) => core.SetSetting(key, fragment);
}

/// <summary>The window's <c>[notes]</c> switches and the daily note, as on the Mac.</summary>
public sealed partial class NotesWindowModel
{
    /// <summary>The key of Hide While Screen Sharing.</summary>
    public const string HideWhenSharingKey = "notes.hide_when_sharing";

    /// <summary>The key of Move Checked Tasks Down.</summary>
    public const string MoveCheckedTasksDownKey = "notes.move_checked_tasks_down";

    /// <summary>Raised when Hide While Screen Sharing changes, so the window sets its display affinity.</summary>
    public event Action<bool>? HideWhenSharingChanged;

    /// <summary><c>notes.hide_when_sharing</c>: the window is left out of screen captures and shares.</summary>
    public bool HideWhenSharing { get; private set; }

    /// <summary><c>notes.move_checked_tasks_down</c>: All keeps completed tasks, below the open ones.</summary>
    public bool MoveCheckedTasksDown { get; private set; }

    /// <summary>All: open tasks only, or open tasks then completed ones (each group in core order) when checked
    /// tasks move down.</summary>
    public static List<FlashTaskItem> OrderedForAll(IReadOnlyList<FlashTaskItem> tasks, bool moveCheckedDown)
    {
        ArgumentNullException.ThrowIfNull(tasks);
        var open = tasks.Where(t => !t.IsCompleted).ToList();
        if (moveCheckedDown)
        {
            open.AddRange(tasks.Where(t => t.IsCompleted));
        }
        return open;
    }

    /// <summary>Reads <c>[notes]</c> (on open and when the section changes).</summary>
    public void ReloadSettings()
    {
        var hide = deps.Settings?.Read(HideWhenSharingKey) is { } h && Toml.Bool(h) == true;
        MoveCheckedTasksDown = deps.Settings?.Read(MoveCheckedTasksDownKey) is { } m && Toml.Bool(m) == true;
        var changed = hide != HideWhenSharing;
        HideWhenSharing = hide;
        if (changed)
        {
            HideWhenSharingChanged?.Invoke(hide);
        }
        Changed?.Invoke();
    }

    /// <summary>Turns Hide While Screen Sharing on or off.</summary>
    public void SetHideWhenSharing(bool hide)
    {
        if (!Persist(HideWhenSharingKey, hide))
        {
            return;
        }
        HideWhenSharing = hide;
        HideWhenSharingChanged?.Invoke(hide);
        Changed?.Invoke();
    }

    /// <summary>Turns Move Checked Tasks Down on or off.</summary>
    public void SetMoveCheckedTasksDown(bool on)
    {
        if (!Persist(MoveCheckedTasksDownKey, on))
        {
            return;
        }
        MoveCheckedTasksDown = on;
        Changed?.Invoke();
    }

    private bool Persist(string key, bool value)
    {
        if (deps.Settings is not { } settings)
        {
            return false;
        }
        try
        {
            settings.Write(key, value ? "true" : "false");
            return true;
        }
        catch (FlashException)
        {
            StatusMessage = "Could not save the setting.";
            Changed?.Invoke();
            return false;
        }
    }

    /// <summary>Opens today's note, titled with the local date (<c>2026-12-12</c>), creating it when no note has that
    /// exact title yet.</summary>
    public void OpenOrCreateDailyNote()
    {
        FlushAutosave();
        ActiveTab = NotesTab.Notes;
        StatusMessage = null;
        var title = Today;
        if (Notes.FirstOrDefault(n => n.Title == title) is { } existing)
        {
            EditorMode = NoteEditorMode.Edit;
            LoadDraft(existing);
            Changed?.Invoke();
            return;
        }
        try
        {
            var id = deps.Core.NotesSave(new NoteDraft("", title, "", IsPinned: false));
            Notes = deps.Core.NotesList();
            EditorMode = NoteEditorMode.Edit;
            if (Notes.FirstOrDefault(n => n.Id == id) is { } created)
            {
                LoadDraft(created);
            }
            else
            {
                SelectedNoteId = id;
                DraftTitle = title;
                DraftBody = "";
                IsDraftPinned = false;
                IsDirty = false;
            }
        }
        catch (FlashException)
        {
            StatusMessage = "Could not create today's note.";
        }
        Changed?.Invoke();
    }
}

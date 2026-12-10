using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>Priority level of a local Flash task (<c>FlashTaskPriority</c>).</summary>
public enum FlashTaskPriorityLevel : uint
{
    /// <summary>No explicit priority.</summary>
    None = (uint)FlashTaskPriority.None,
    /// <summary>Low priority.</summary>
    Low = (uint)FlashTaskPriority.Low,
    /// <summary>Medium priority.</summary>
    Medium = (uint)FlashTaskPriority.Medium,
    /// <summary>High priority.</summary>
    High = (uint)FlashTaskPriority.High,
}

/// <summary>Event raised when first-party local Markdown notes or Flash tasks change.</summary>
public sealed record NotesChangedEvent() : FlashEvent;

/// <summary>One live first-party Markdown note returned by <see cref="Core.NotesList"/>.</summary>
public sealed record FlashNoteItem(
    string Id,
    string Title,
    string Body,
    bool IsPinned,
    long CreatedAtMs,
    long UpdatedAtMs)
{
    internal static FlashNoteItem FromNative(ReadOnlySpan<byte> rec, ReadOnlySpan<byte> block, uint textOffset)
    {
        var raw = MemoryMarshal.Read<FlashNoteRecord>(rec);
        return new FlashNoteItem(
            ListBlock.Text(rec, 24, block, textOffset),
            ListBlock.Text(rec, 32, block, textOffset),
            ListBlock.Text(rec, 40, block, textOffset),
            (raw.flags & NativeMethods.FLASH_NOTE_FLAG_PINNED) != 0,
            raw.created_at,
            raw.updated_at);
    }
}

/// <summary>One live first-party Flash task returned by <see cref="Core.TasksList"/>.</summary>
public sealed record FlashTaskItem(
    string Id,
    string Title,
    string Notes,
    FlashTaskPriorityLevel Priority,
    string DueDate,
    bool IsCompleted,
    long CompletedAtMs,
    long CreatedAtMs,
    long UpdatedAtMs)
{
    internal static FlashTaskItem FromNative(ReadOnlySpan<byte> rec, ReadOnlySpan<byte> block, uint textOffset)
    {
        var raw = MemoryMarshal.Read<FlashTaskRecord>(rec);
        var priority = Enum.IsDefined((FlashTaskPriorityLevel)raw.priority)
            ? (FlashTaskPriorityLevel)raw.priority
            : FlashTaskPriorityLevel.None;
        return new FlashTaskItem(
            ListBlock.Text(rec, 32, block, textOffset),
            ListBlock.Text(rec, 40, block, textOffset),
            ListBlock.Text(rec, 48, block, textOffset),
            priority,
            ListBlock.Text(rec, 56, block, textOffset),
            (raw.flags & NativeMethods.FLASH_TASK_FLAG_COMPLETED) != 0,
            raw.completed_at,
            raw.created_at,
            raw.updated_at);
    }
}

public sealed partial class Core
{
    /// <summary>Lists all live first-party Markdown notes (pinned first, then newest updated).</summary>
    public unsafe List<FlashNoteItem> NotesList()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_notes_list(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(block, FlashListKind.FlashNotes, sizeof(FlashNoteRecord), FlashNoteItem.FromNative);
    }

    /// <summary>Creates a new note (when <paramref name="id"/> is empty) or updates an existing live note.</summary>
    public unsafe string NotesSave(string title, string body, string id = "", bool pinned = false)
    {
        ArgumentNullException.ThrowIfNull(id);
        ArgumentNullException.ThrowIfNull(title);
        ArgumentNullException.ThrowIfNull(body);
        var idBytes = Encoding.UTF8.GetBytes(id);
        var titleBytes = Encoding.UTF8.GetBytes(title);
        var bodyBytes = Encoding.UTF8.GetBytes(body);
        var outId = default(FlashStr);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* idPtr = idBytes)
        fixed (byte* titlePtr = titleBytes)
        fixed (byte* bodyPtr = bodyBytes)
        {
            var input = new FlashNoteInput
            {
                struct_size = (uint)Unsafe.SizeOf<FlashNoteInput>(),
                flags = pinned ? NativeMethods.FLASH_NOTE_FLAG_PINNED : 0u,
                id = new FlashStr { ptr = idBytes.Length > 0 ? idPtr : null, len = (nuint)idBytes.Length },
                title = new FlashStr { ptr = titleBytes.Length > 0 ? titlePtr : null, len = (nuint)titleBytes.Length },
                body = new FlashStr { ptr = bodyBytes.Length > 0 ? bodyPtr : null, len = (nuint)bodyBytes.Length },
            };
            using var lease = Acquire();
            status = NativeMethods.flash_notes_save(lease.Raw, &input, &outId, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return Strings.Read(outId);
        }
        finally
        {
            NativeMethods.flash_string_free(outId);
        }
    }

    /// <summary>Soft-deletes the live note with <paramref name="id"/>.</summary>
    public unsafe void NotesDelete(string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        var idBytes = Encoding.UTF8.GetBytes(id);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* idPtr = idBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_notes_delete(
                lease.Raw,
                idBytes.Length > 0 ? idPtr : null,
                (nuint)idBytes.Length,
                &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Formats one live note as YAML frontmatter plus Markdown body.</summary>
    public unsafe string NotesExportMarkdown(string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        var idBytes = Encoding.UTF8.GetBytes(id);
        var outMd = default(FlashStr);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* idPtr = idBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_notes_export_md(
                lease.Raw,
                idBytes.Length > 0 ? idPtr : null,
                (nuint)idBytes.Length,
                &outMd,
                &error);
        }
        try
        {
            FlashException.Check(status, error);
            return Strings.Read(outMd);
        }
        finally
        {
            NativeMethods.flash_string_free(outMd);
        }
    }

    /// <summary>Lists live first-party tasks (active only unless <paramref name="includeCompleted"/> is true).</summary>
    public unsafe List<FlashTaskItem> TasksList(bool includeCompleted = false)
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        var flags = includeCompleted ? NativeMethods.FLASH_TASKS_LIST_FLAG_INCLUDE_COMPLETED : 0u;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_tasks_list(lease.Raw, flags, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(block, FlashListKind.FlashTasks, sizeof(FlashTaskRecord), FlashTaskItem.FromNative);
    }

    /// <summary>Creates a new task (when <paramref name="id"/> is empty) or updates an existing live task.</summary>
    public unsafe string TasksSave(
        string title,
        string notes = "",
        FlashTaskPriorityLevel priority = FlashTaskPriorityLevel.None,
        string dueDate = "",
        bool completed = false,
        string id = "")
    {
        ArgumentNullException.ThrowIfNull(id);
        ArgumentNullException.ThrowIfNull(title);
        ArgumentNullException.ThrowIfNull(notes);
        ArgumentNullException.ThrowIfNull(dueDate);
        var idBytes = Encoding.UTF8.GetBytes(id);
        var titleBytes = Encoding.UTF8.GetBytes(title);
        var notesBytes = Encoding.UTF8.GetBytes(notes);
        var dueBytes = Encoding.UTF8.GetBytes(dueDate);
        var outId = default(FlashStr);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* idPtr = idBytes)
        fixed (byte* titlePtr = titleBytes)
        fixed (byte* notesPtr = notesBytes)
        fixed (byte* duePtr = dueBytes)
        {
            var input = new FlashTaskInput
            {
                struct_size = (uint)Unsafe.SizeOf<FlashTaskInput>(),
                priority = (uint)priority,
                flags = completed ? NativeMethods.FLASH_TASK_FLAG_COMPLETED : 0u,
                reserved = 0u,
                id = new FlashStr { ptr = idBytes.Length > 0 ? idPtr : null, len = (nuint)idBytes.Length },
                title = new FlashStr { ptr = titleBytes.Length > 0 ? titlePtr : null, len = (nuint)titleBytes.Length },
                notes = new FlashStr { ptr = notesBytes.Length > 0 ? notesPtr : null, len = (nuint)notesBytes.Length },
                due_date = new FlashStr { ptr = dueBytes.Length > 0 ? duePtr : null, len = (nuint)dueBytes.Length },
            };
            using var lease = Acquire();
            status = NativeMethods.flash_tasks_save(lease.Raw, &input, &outId, &error);
        }
        try
        {
            FlashException.Check(status, error);
            return Strings.Read(outId);
        }
        finally
        {
            NativeMethods.flash_string_free(outId);
        }
    }

    /// <summary>Toggles completion of the task with <paramref name="id"/> and returns its new completion state.</summary>
    public unsafe bool TasksToggle(string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        var idBytes = Encoding.UTF8.GetBytes(id);
        uint completed = 0;
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* idPtr = idBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_tasks_toggle(
                lease.Raw,
                idBytes.Length > 0 ? idPtr : null,
                (nuint)idBytes.Length,
                &completed,
                &error);
        }
        FlashException.Check(status, error);
        return completed != 0;
    }

    /// <summary>Soft-deletes the live task with <paramref name="id"/>.</summary>
    public unsafe void TasksDelete(string id)
    {
        ArgumentNullException.ThrowIfNull(id);
        var idBytes = Encoding.UTF8.GetBytes(id);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* idPtr = idBytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_tasks_delete(
                lease.Raw,
                idBytes.Length > 0 ? idPtr : null,
                (nuint)idBytes.Length,
                &error);
        }
        FlashException.Check(status, error);
    }
}

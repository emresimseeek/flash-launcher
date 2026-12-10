using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>One installed app as the Windows app found it.</summary>
/// <param name="StableId">The AUMID on Windows, the bundle id on macOS.</param>
/// <param name="Name">The display name.</param>
/// <param name="AltNames">Other names it is found by.</param>
/// <param name="Launch">What the app opens.</param>
/// <param name="IconKey">The key of its icon in the app's cache; may be empty.</param>
/// <param name="ModifiedMs">Modification time, Unix milliseconds.</param>
/// <param name="RevealPath">The file "Show in File Explorer" selects; empty when the app has none (a packaged
/// app), so its list has no reveal entry and its alternate pick opens it.</param>
public sealed record AppRecord(
    string StableId, string Name, IReadOnlyList<string> AltNames, string Launch, string IconKey, long ModifiedMs,
    string RevealPath = "");

public sealed partial class Core
{
    /// <summary>Replaces the installed apps; invalid input throws and changes nothing. A repeated stable id
    /// keeps its first record, so pass the preferred copy first.</summary>
    public unsafe void AppsSync(IReadOnlyList<AppRecord> apps)
    {
        ArgumentNullException.ThrowIfNull(apps);
        var packed = new Packed(apps, []);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* text = packed.Bytes)
        fixed (FlashStr* alts = packed.AltNames)
        fixed (FlashAppRecordV2* records = packed.Records(text, alts))
        {
            using var lease = Acquire();
            // Each record starts with the FlashAppRecord the signature names; the core strides by the size.
            status = NativeMethods.flash_apps_sync(
                lease.Raw, (FlashAppRecord*)records, (nuint)apps.Count, (nuint)sizeof(FlashAppRecordV2), &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Adds or updates <paramref name="added"/> and removes the <paramref name="removed"/> stable ids, atomically.
    /// A repeated stable id in <paramref name="added"/> keeps its first record.</summary>
    public unsafe void AppsChanged(IReadOnlyList<AppRecord> added, IReadOnlyList<string> removed)
    {
        ArgumentNullException.ThrowIfNull(added);
        ArgumentNullException.ThrowIfNull(removed);
        var packed = new Packed(added, removed);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* text = packed.Bytes)
        fixed (FlashStr* alts = packed.AltNames)
        fixed (FlashAppRecordV2* records = packed.Records(text, alts))
        fixed (FlashStr* gone = packed.Removed(text))
        {
            using var lease = Acquire();
            status = NativeMethods.flash_apps_changed(
                lease.Raw,
                (FlashAppRecord*)records,
                (nuint)added.Count,
                (nuint)sizeof(FlashAppRecordV2),
                gone,
                (nuint)removed.Count,
                &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>All UTF-8 of one call in one array, so a sync costs a few allocations, not one per string.</summary>
    private sealed class Packed
    {
        private readonly List<(int Start, int Length)> _spans = [];
        private readonly IReadOnlyList<AppRecord> _apps;
        private readonly int _removedFirst;
        private readonly int _removedCount;
        private readonly int[] _altFirst;

        public Packed(IReadOnlyList<AppRecord> apps, IReadOnlyList<string> removed)
        {
            _apps = apps;
            var bytes = new List<byte>();
            void Add(string text)
            {
                var start = bytes.Count;
                bytes.AddRange(Encoding.UTF8.GetBytes(text));
                _spans.Add((start, bytes.Count - start));
            }
            // Per app: id, name, launch, icon, reveal path, then its alt names; the removed ids come last.
            var altCount = 0;
            _altFirst = new int[apps.Count];
            for (var i = 0; i < apps.Count; i++)
            {
                var app = apps[i];
                Add(app.StableId);
                Add(app.Name);
                Add(app.Launch);
                Add(app.IconKey);
                Add(app.RevealPath);
                _altFirst[i] = altCount;
                foreach (var alt in app.AltNames)
                {
                    Add(alt);
                }
                altCount += app.AltNames.Count;
            }
            _removedFirst = _spans.Count;
            _removedCount = removed.Count;
            foreach (var id in removed)
            {
                Add(id);
            }
            Bytes = [.. bytes];
            AltNames = new FlashStr[altCount];
        }

        public byte[] Bytes { get; }

        /// <summary>Filled by <see cref="Records"/> once <see cref="Bytes"/> is pinned.</summary>
        public FlashStr[] AltNames { get; }

        private unsafe FlashStr Str(byte* text, int span) =>
            new() { ptr = text + _spans[span].Start, len = (nuint)_spans[span].Length };

        public unsafe FlashAppRecordV2[] Records(byte* text, FlashStr* alts)
        {
            var records = new FlashAppRecordV2[_apps.Count];
            var span = 0;
            for (var i = 0; i < _apps.Count; i++)
            {
                var app = _apps[i];
                records[i] = new FlashAppRecordV2
                {
                    v1 = new FlashAppRecord
                    {
                        stable_id = Str(text, span),
                        name = Str(text, span + 1),
                        launch = Str(text, span + 2),
                        icon_key = Str(text, span + 3),
                        alt_names = app.AltNames.Count == 0 ? null : alts + _altFirst[i],
                        alt_count = (nuint)app.AltNames.Count,
                        modified_ms = app.ModifiedMs,
                    },
                    reveal_path = Str(text, span + 4),
                };
                for (var a = 0; a < app.AltNames.Count; a++)
                {
                    AltNames[_altFirst[i] + a] = Str(text, span + 5 + a);
                }
                span += 5 + app.AltNames.Count;
            }
            return records;
        }

        public unsafe FlashStr[] Removed(byte* text)
        {
            var removed = new FlashStr[_removedCount];
            for (var i = 0; i < _removedCount; i++)
            {
                removed[i] = Str(text, _removedFirst + i);
            }
            return removed;
        }
    }
}

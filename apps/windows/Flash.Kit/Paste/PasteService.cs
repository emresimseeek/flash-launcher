using Flash.Kit.Apps;
using Flash.Kit.Support;

namespace Flash.Kit.Paste;

/// <summary>
/// Copies and pastes into the app in front (clipboard thread). Every wait is a timer step on that
/// thread, never a sleep, so the clipboard listener keeps running while a paste waits for the target.
/// A temporary paste saves the clipboard, writes its text marked as Flash's own, sends Ctrl+V once the
/// target is in front and the user's modifiers are up, and restores the save 300 ms later only if
/// nothing was copied meanwhile. A clip paste and every ordinary copy are the user's own items and stay; a
/// concealed copy is marked like a temporary write and cleared later while the clipboard still holds it.
/// </summary>
public sealed partial class PasteService(IClipboardIo io, IInputInjector input, IForegroundProbe front, IUiTimers timers, Func<TimeSpan> clock, Action checkNow, Action<string> timingLine)
{
    /// <summary>"Flash could not paste: the clipboard is busy".</summary>
    public const string BusyText = "Flash could not paste: the clipboard is busy";
    /// <summary>"Flash could not paste: no app is in front".</summary>
    public const string NoAppText = "Flash could not paste: no app is in front";
    /// <summary>"Flash can't paste into apps running as administrator".</summary>
    public const string ElevatedText = "Flash can't paste into apps running as administrator";
    /// <summary>The text when Windows inserted fewer keys than sent.</summary>
    public const string KeysBlockedText = "Flash could not paste: Windows did not take the keys";
    /// <summary>"Flash could not expand: the clipboard is busy".</summary>
    public const string ExpandBusyText = "Flash could not expand: the clipboard is busy";

    /// <summary>How long the target may take to come to the front.</summary>
    public static readonly TimeSpan FrontLimit = TimeSpan.FromMilliseconds(500);
    /// <summary>The foreground poll.</summary>
    public static readonly TimeSpan FrontPoll = TimeSpan.FromMilliseconds(5);
    /// <summary>How long held modifiers are waited for before they are released in the array.</summary>
    public static readonly TimeSpan ModifierLimit = TimeSpan.FromMilliseconds(250);
    /// <summary>The modifier poll.</summary>
    public static readonly TimeSpan ModifierPoll = TimeSpan.FromMilliseconds(10);
    /// <summary>The delay before the clipboard is given back.</summary>
    public static readonly TimeSpan RestoreDelay = TimeSpan.FromMilliseconds(300);

    private const int WriteTries = 10;
    private static readonly TimeSpan _writeGap = TimeSpan.FromMilliseconds(20);
    private const int RestoreTries = 5;
    private static readonly TimeSpan _restoreGap = TimeSpan.FromMilliseconds(50);

    private ClipFormats? _ids;
    private bool _pending;
    private ClipboardSnapshot? _save;
    private uint _saveFrom;
    private CannotSave _saveReason;
    private IDisposable? _restoreTimer;
    private Trace? _pendingTrace;
    private uint _concealedKept;
    private bool _concealedDue;
    private IDisposable? _concealedTimer;
    private int _concealedRetriesLeft;

    /// <summary>How long a concealed copy stays before it is cleared, the same as on the Mac.</summary>
    public static readonly TimeSpan ConcealedClearAfter = TimeSpan.FromSeconds(90);

    /// <summary>How long a clear that found the clipboard busy waits before it tries again.</summary>
    public static readonly TimeSpan ConcealedRetryAfter = TimeSpan.FromSeconds(5);

    private const int ConcealedRetries = 3;

    /// <summary>The sequence numbers the watcher skips.</summary>
    public OwnWrites Own { get; } = new();

    /// <summary>How many opens ran out of retries since start (a count for the log, never a wait).</summary>
    public int BusyCount { get; private set; }

    /// <summary>The registered formats, registered on first use.</summary>
    public ClipFormats Ids => _ids ??= ClipFormats.Register(io);

    /// <summary>The paste keys the app in front takes (<c>paste.app_shortcuts</c>), asked on the clipboard thread
    /// right before the keys go; null pastes with Ctrl+V everywhere.</summary>
    public Func<AppPasteMode>? ModeResolver { get; set; }

    private AppPasteMode Mode() => ModeResolver?.Invoke() ?? AppPasteMode.CtrlV;

    /// <summary>Pastes text that is not the user's own copy, then gives the clipboard back. An app set to
    /// <see cref="AppPasteMode.Type"/> gets short text typed instead, and the clipboard is never opened.</summary>
    public void PasteTemporary(string text, Action<string?> done)
    {
        var trace = new Trace(TimingProbe.Now());
        if (Mode() == AppPasteMode.Type && AppPasteModes.CanType(text))
        {
            Send(trace, line =>
            {
                End(trace, "0", trace.Target);
                done(line);
            }, typed: text);
            return;
        }
        checkNow();
        OpenThen(WriteTries, _writeGap, () =>
        {
            var ids = Ids;
            bool written;
            try
            {
                if (!_pending)
                {
                    // A paste inside another's restore window keeps the first save: the second save would
                    // only hold Flash's own text.
                    _saveFrom = io.Sequence();
                    _save = ClipboardSnapshot.Take(io, ids, clock, out _saveReason);
                    if (_save is null)
                    {
                        AppLog.Info($"paste save skipped reason={_saveReason}");
                    }
                }
                written = WriteMarked(text, ids);
            }
            finally
            {
                io.Close();
            }
            Own.WriteSeq = io.Sequence();
            if (!written)
            {
                End(trace, "busy", "none");
                if (_save is not null || _pending)
                {
                    // The failed write may have emptied the clipboard already: the save (an earlier
                    // paste's first save included) goes back at once instead of being thrown away.
                    if (_pendingTrace is { } earlier)
                    {
                        End(earlier, "0", earlier.Target);
                        _pendingTrace = null;
                    }
                    _pending = true;
                    _restoreTimer?.Dispose();
                    _restoreTimer = timers.Once(_soon, Restore);
                }
                else
                {
                    Drop();
                }
                done(BusyText);
                return;
            }
            if (_pendingTrace is { } replaced)
            {
                End(replaced, "0", replaced.Target);
            }
            _pending = true;
            trace.Saved = _save is null ? "0" : SizeBuckets.Of(_save.Size);
            _restoreTimer?.Dispose();
            _restoreTimer = null;
            Send(trace, line =>
            {
                if (line is null || line == KeysBlockedText)
                {
                    _pendingTrace = trace;
                    _restoreTimer = timers.Once(RestoreDelay, Restore);
                }
                else
                {
                    // Refused before any key: the text stays for the user to paste by hand.
                    Drop();
                    End(trace, "0", trace.Target);
                }
                done(line);
            });
        }, () =>
        {
            End(trace, "busy", "none");
            done(BusyText);
        });
    }

    /// <summary>Writes the user's clip in all its formats, unmarked, and pastes it; the clip stays.</summary>
    public void PasteFormats(IReadOnlyList<SavedFormat> formats, Action<string?> done)
    {
        var trace = new Trace(TimingProbe.Now());
        checkNow();
        Write(formats, line =>
        {
            if (line is not null)
            {
                done(line);
                return;
            }
            Send(trace, sent =>
            {
                End(trace, "0", trace.Target);
                done(sent);
            });
        });
    }

    /// <summary>Copies formats for the user: no keys, no restore, an ordinary copy for history.</summary>
    public void Copy(IReadOnlyList<SavedFormat> formats, Action<string?> done)
    {
        checkNow();
        Write(formats, done);
    }

    /// <summary>
    /// Copies a secret for the user: plain text with Flash's own mark and the history and cloud exclusions in
    /// one open, recorded as Flash's own so no history keeps it, and cleared after
    /// <see cref="ConcealedClearAfter"/> if the clipboard still holds it. A newer concealed copy replaces the
    /// pending clear.
    /// </summary>
    public void CopyConcealed(string text, Action<string?> done)
    {
        checkNow();
        OpenThen(WriteTries, _writeGap, () =>
        {
            var before = io.Sequence();
            bool written;
            try
            {
                written = WriteMarked(text, Ids);
                if (!written)
                {
                    // A write that stopped after the text went on would leave the secret without its marks.
                    _ = io.Empty();
                }
            }
            finally
            {
                io.Close();
            }
            var after = io.Sequence();
            if (after != before)
            {
                // Whatever an earlier concealed copy left is gone now, and so is its clear.
                Own.ConcealedSeq = after;
                DisarmConcealed();
            }
            if (!written)
            {
                AppLog.Info("concealed copy result=busy");
                done(BusyText);
                return;
            }
            _concealedKept = after;
            _concealedRetriesLeft = ConcealedRetries;
            _concealedTimer = timers.Once(ConcealedClearAfter, ConcealedDue);
            done(null);
        }, () => done(BusyText));
    }

    /// <summary>At quit, after <see cref="FlushPendingRestore"/>: a concealed copy still on the clipboard is
    /// cleared now in one try, since no timer runs after this.</summary>
    public void ClearConcealedOnQuit()
    {
        _concealedTimer?.Dispose();
        _concealedTimer = null;
        if (_concealedKept != 0)
        {
            ClearConcealed(tries: 1, retryLater: false);
        }
    }

    /// <summary>Whether a concealed copy's clear is still to come (armed, or waiting for a restore).</summary>
    public bool ConcealedClearPending => _concealedKept != 0;

    private void DisarmConcealed()
    {
        _concealedTimer?.Dispose();
        _concealedTimer = null;
        _concealedKept = 0;
        _concealedDue = false;
        _concealedRetriesLeft = 0;
    }

    private void ConcealedDue()
    {
        _concealedTimer = null;
        if (_concealedKept == 0)
        {
            return;
        }
        if (SecretInPendingSave(_concealedKept))
        {
            // A temporary paste holds the secret in its save: its restore empties instead of writing it back.
            _concealedDue = true;
            return;
        }
        ClearConcealed(RestoreTries, retryLater: true);
    }

    private void ClearConcealed(int tries, bool retryLater)
    {
        var kept = _concealedKept;
        _concealedTimer?.Dispose();
        _concealedTimer = null;
        if (io.Sequence() != kept)
        {
            // The user copied something else: that copy is theirs.
            DisarmConcealed();
            AppLog.Info("concealed clear result=skipped");
            return;
        }
        // The time is up from here on: a temporary paste that saves the secret while the open is retried
        // empties on its restore instead of writing the secret back.
        _concealedDue = true;
        OpenThen(tries, _restoreGap, () =>
        {
            if (_concealedKept != kept)
            {
                // A restore already emptied it, or a newer concealed copy runs its own clear.
                io.Close();
                return;
            }
            var cleared = false;
            try
            {
                // A copy made while the open was retried wins.
                cleared = io.Sequence() == kept && io.Empty();
            }
            finally
            {
                io.Close();
            }
            if (cleared)
            {
                Own.ConcealedSeq = io.Sequence();
            }
            if (cleared || !SecretInPendingSave(kept))
            {
                DisarmConcealed();
            }
            AppLog.Info($"concealed clear result={(cleared ? "done" : "skipped")}");
        }, () =>
        {
            if (_concealedKept != kept || SecretInPendingSave(kept))
            {
                return;
            }
            // The secret is still there: try again a few times, and the quit clear tries once more.
            if (retryLater && _concealedRetriesLeft > 0)
            {
                _concealedRetriesLeft--;
                _concealedTimer = timers.Once(ConcealedRetryAfter, ConcealedDue);
            }
            AppLog.Info("concealed clear result=busy");
        });
    }

    private bool SecretInPendingSave(uint kept) => _pending && _save is not null && _saveFrom == kept;

    // Called inside a restore's open: whether the save is the concealed copy whose time ran out meanwhile.
    private bool ConcealedExpiredInSave() => _concealedDue && _concealedKept != 0 && _saveFrom == _concealedKept;

    // After a restore wrote the save back: a concealed copy in it is followed to its new sequence number,
    // so the clear still finds it; one whose time ran out was not written back and is done.
    private void ConcealedRestored(uint restored, bool expired)
    {
        if (_concealedKept == 0 || _saveFrom != _concealedKept)
        {
            return;
        }
        if (expired)
        {
            DisarmConcealed();
            Own.ConcealedSeq = restored;
            AppLog.Info("concealed clear result=done");
            return;
        }
        _concealedKept = restored;
        Own.ConcealedSeq = restored;
    }

    /// <summary>At quit: a restore still waiting runs now while the clipboard is still Flash's text,
    /// else it is dropped.</summary>
    public void FlushPendingRestore()
    {
        if (!_pending)
        {
            return;
        }
        _restoreTimer?.Dispose();
        _restoreTimer = null;
        RestoreOnce(tries: 1);
    }

    private void Write(IReadOnlyList<SavedFormat> formats, Action<string?> done) =>
        OpenThen(WriteTries, _writeGap, () =>
        {
            bool written;
            try
            {
                written = io.Empty() && formats.All(f => io.Put(f.Format, f.Data));
            }
            finally
            {
                io.Close();
            }
            done(written ? null : BusyText);
        }, () => done(BusyText));

    private void Send(Trace trace, Action<string?> done, string? typed = null)
    {
        var started = clock();
        void Poll()
        {
            var kind = front.Front();
            if (kind != FrontKind.App)
            {
                if (clock() - started < FrontLimit)
                {
                    _ = timers.Once(FrontPoll, Poll);
                    return;
                }
                trace.Target = kind == FrontKind.Shell ? "shell" : "none";
                done(NoAppText);
                return;
            }
            trace.Front = TimingProbe.Now();
            if (front.Integrity() != TargetIntegrity.Medium)
            {
                trace.Target = "elevated";
                done(ElevatedText);
                return;
            }
            trace.Target = "medium";
            WaitModifiers(trace, done, typed);
        }
        Poll();
    }

    private void WaitModifiers(Trace trace, Action<string?> done, string? typed) =>
        WaitHeld(held =>
        {
            // The wait may have let the user click the desktop or another app: the window that gets
            // the keys is classified again right before they are sent.
            var kind = front.Front();
            if (kind != FrontKind.App)
            {
                trace.Target = kind == FrontKind.Shell ? "shell" : "none";
                done(NoAppText);
                return;
            }
            if (front.Integrity() != TargetIntegrity.Medium)
            {
                trace.Target = "elevated";
                done(ElevatedText);
                return;
            }
            // Keys still held would turn the paste keys into another shortcut, so they are released first.
            var keys = typed is not null ? AppPasteModes.TypeKeys(typed) : AppPasteModes.PasteKeys(Mode());
            var strokes = new List<KeyStroke>(held.Count + keys.Count);
            strokes.AddRange(held.Select(vk => new KeyStroke(vk, Up: true)));
            strokes.AddRange(keys);
            trace.Send = TimingProbe.Now();
            var inserted = input.Send(strokes);
            done(inserted < strokes.Count ? KeysBlockedText : null);
        });

    // Polls the held modifiers up to the limit; those still held are handed on to be released first.
    private void WaitHeld(Action<IReadOnlyList<ushort>> then)
    {
        var started = clock();
        void Poll()
        {
            var held = input.HeldModifiers();
            if (held.Count > 0 && clock() - started < ModifierLimit)
            {
                _ = timers.Once(ModifierPoll, Poll);
                return;
            }
            then(held);
        }
        Poll();
    }

    private bool WriteMarked(string text, ClipFormats ids) =>
        io.Empty()
        && io.Put(StandardFormats.UnicodeText, ClipData.UnicodeText(text).Data)
        && io.Put(ids.Own, ClipFormats.Dword(1))
        && io.Put(ids.Exclude, ClipFormats.Dword(1))
        && io.Put(ids.History, ClipFormats.Dword(0))
        && io.Put(ids.Cloud, ClipFormats.Dword(0));

    /// <summary>
    /// Expands a snippet. The clipboard is saved and the text written marked in one open, so a clipboard
    /// Flash cannot save is never touched and the keyword stays as typed; then held modifiers are waited
    /// for, the keyword is erased and Ctrl+V sent, and the save comes back 300 ms later. The user just
    /// typed into the target, so nothing waits for a foreground change. <paramref name="mayInject"/> runs
    /// right before the first key: false cancels with nothing sent and the save given back at once.
    /// </summary>
    public void Expand(int erase, string text, Func<bool> mayInject, Action<ExpandResult> done)
    {
        checkNow();
        OpenThen(WriteTries, _writeGap, () =>
        {
            var ids = Ids;
            var saved = true;
            var written = false;
            try
            {
                if (!_pending)
                {
                    _saveFrom = io.Sequence();
                    _save = ClipboardSnapshot.Take(io, ids, clock, out _saveReason);
                    saved = _save is not null;
                }
                written = saved && WriteMarked(text, ids);
            }
            finally
            {
                io.Close();
            }
            if (!saved)
            {
                AppLog.Info($"expand save skipped reason={_saveReason}");
                done(new ExpandResult(ExpandOutcome.CannotSave, 0, 0, ExpandBusyText));
                return;
            }
            Own.WriteSeq = io.Sequence();
            if (_pendingTrace is { } replaced)
            {
                End(replaced, "0", replaced.Target);
                _pendingTrace = null;
            }
            _pending = true;
            _restoreTimer?.Dispose();
            _restoreTimer = null;
            if (!written)
            {
                // A failed write may have emptied the clipboard already: the save goes back at once.
                _restoreTimer = timers.Once(_soon, Restore);
                done(new ExpandResult(ExpandOutcome.Busy, 0, 0, ExpandBusyText));
                return;
            }
            WaitHeld(held =>
            {
                if (!mayInject())
                {
                    _restoreTimer = timers.Once(_soon, Restore);
                    done(new ExpandResult(ExpandOutcome.Cancelled, 0, 0, null));
                    return;
                }
                var strokes = new List<KeyStroke>(held.Count + (erase * 2));
                strokes.AddRange(held.Select(vk => new KeyStroke(vk, Up: true)));
                for (var i = 0; i < erase; i++)
                {
                    strokes.Add(new(VirtualKeys.Back, false));
                    strokes.Add(new(VirtualKeys.Back, true));
                }
                var eraseStamp = TimingProbe.Now();
                if (strokes.Count > 0 && input.Send(strokes) < strokes.Count)
                {
                    // Nothing more is sent after a short erase; the text written is given back.
                    _restoreTimer = timers.Once(RestoreDelay, Restore);
                    done(new ExpandResult(ExpandOutcome.KeysBlocked, eraseStamp, 0, null));
                    return;
                }
                var ctrlV = new[]
                {
                    new KeyStroke(VirtualKeys.Control, false),
                    new KeyStroke(VirtualKeys.V, false),
                    new KeyStroke(VirtualKeys.V, true),
                    new KeyStroke(VirtualKeys.Control, true),
                };
                var ctrlVStamp = TimingProbe.Now();
                var sent = input.Send(ctrlV);
                _restoreTimer = timers.Once(RestoreDelay, Restore);
                done(new ExpandResult(sent < ctrlV.Length ? ExpandOutcome.KeysBlocked : ExpandOutcome.Done, eraseStamp, ctrlVStamp, null));
            });
        }, () => done(new ExpandResult(ExpandOutcome.Busy, 0, 0, ExpandBusyText)));
    }

    private static readonly TimeSpan _soon = TimeSpan.FromMilliseconds(1);

    private void Restore()
    {
        _restoreTimer = null;
        RestoreOnce(RestoreTries);
    }

    private void RestoreOnce(int tries)
    {
        var trace = _pendingTrace;
        if (io.Sequence() != Own.WriteSeq)
        {
            // The user copied meanwhile: their copy wins.
            Drop();
            End(trace, "0", trace?.Target);
            return;
        }
        if (_save is not { } save)
        {
            Drop();
            End(trace, "0", trace?.Target);
            return;
        }
        OpenThen(tries, _restoreGap, () =>
        {
            if (io.Sequence() != Own.WriteSeq)
            {
                // An open that failed first usually means another app was writing: a copy made during
                // the retries wins as one made before them.
                io.Close();
                Drop();
                End(trace, "0", trace?.Target);
                return;
            }
            var ids = Ids;
            var expired = ConcealedExpiredInSave();
            try
            {
                if (io.Empty() && !save.Marked && !expired)
                {
                    foreach (var f in save.Formats)
                    {
                        _ = io.Put(f.Format, f.Data);
                    }
                    // The user's item is already in history; the restore must not log it twice.
                    if (!save.Formats.Any(f => f.Format == ids.Own))
                    {
                        _ = io.Put(ids.Own, ClipFormats.Dword(1));
                    }
                    if (!save.Formats.Any(f => f.Format == ids.Exclude))
                    {
                        _ = io.Put(ids.Exclude, ClipFormats.Dword(1));
                    }
                }
            }
            finally
            {
                io.Close();
            }
            Own.RestoreSeq = io.Sequence();
            ConcealedRestored(Own.RestoreSeq, expired);
            Drop();
            End(trace, save.Marked || expired ? "marked" : "1", trace?.Target);
        }, () =>
        {
            AppLog.Info("paste restore dropped: the clipboard stayed busy");
            Drop();
            End(trace, "busy", trace?.Target);
        });
    }

    private void Drop()
    {
        if (_concealedDue && _saveFrom == _concealedKept)
        {
            // The save that held the expired secret is thrown away, so nothing is left to clear.
            DisarmConcealed();
        }
        _pending = false;
        _save = null;
        _pendingTrace = null;
    }

    private void OpenThen(int tries, TimeSpan gap, Action opened, Action failed)
    {
        if (io.Open())
        {
            opened();
            return;
        }
        if (tries > 1)
        {
            _ = timers.Once(gap, () => OpenThen(tries - 1, gap, opened, failed));
            return;
        }
        BusyCount++;
        AppLog.Info($"clipboard busy count={BusyCount}");
        failed();
    }

    private void End(Trace? trace, string restored, string? target)
    {
        if (trace is null || trace.Ended)
        {
            return;
        }
        trace.Ended = true;
        timingLine($"paste t_enter={trace.Enter} t_front={trace.Front} t_send={trace.Send} saved={trace.Saved} restored={restored} target={target ?? "none"}");
    }

    private sealed class Trace(long enter)
    {
        public long Enter { get; } = enter;
        public long Front { get; set; }
        public long Send { get; set; }
        public string Saved { get; set; } = "0";
        public string Target { get; set; } = "none";
        public bool Ended { get; set; }
    }
}

/// <summary>How an expansion's clipboard part ended.</summary>
public enum ExpandOutcome
{
    /// <summary>Erased and pasted.</summary>
    Done,
    /// <summary>Cancelled before any key was sent.</summary>
    Cancelled,
    /// <summary>The clipboard could not be saved: nothing was touched.</summary>
    CannotSave,
    /// <summary>The clipboard stayed busy.</summary>
    Busy,
    /// <summary>Windows took fewer keys than sent.</summary>
    KeysBlocked,
}

/// <summary>An expansion's clipboard part: the outcome, its clocks and the status line, if any.</summary>
public readonly record struct ExpandResult(ExpandOutcome Outcome, long EraseStamp, long CtrlVStamp, string? Line);

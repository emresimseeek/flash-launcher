using System.Buffers;
using System.Text;
using System.Text.Json;

namespace Flash.Kit.DesktopShell;

/// <summary>The next calendar event as the shell helper's bar shows it. The title is shown, never logged.</summary>
/// <param name="Title">The event's title.</param>
/// <param name="StartsMs">When it starts, in Unix milliseconds.</param>
/// <param name="EndsMs">When it ends, in Unix milliseconds.</param>
public sealed record ShellCalendarEvent(string Title, long StartsMs, long EndsMs);

/// <summary>
/// The <c>activity</c> object the shell helper's island and bar read: dictation, the floating timer, the followed
/// track, the next calendar event. Every key is always written; <c>null</c> tells the helper the part ended. A level
/// update carries the dictation part alone, so the frequent level stream stays small.
/// </summary>
public static class ShellActivityJson
{
    /// <summary>The whole snapshot without a weather reading.</summary>
    public static string Full(ShellDictationPhase dictation, double level, ShellTimer timer, ShellMedia media, string? artPath, ShellCalendarEvent? next) =>
        Full(dictation, level, timer, media, artPath, next, weather: null);

    /// <summary>The whole snapshot.</summary>
    public static string Full(ShellDictationPhase dictation, double level, ShellTimer timer, ShellMedia media, string? artPath, ShellCalendarEvent? next, ShellWeather? weather)
    {
        ArgumentNullException.ThrowIfNull(media);
        return Write(w =>
        {
            Dictation(w, dictation, level);
            if (timer.IsActive)
            {
                w.WriteStartObject("timer");
                w.WriteBoolean("running", timer.IsRunning);
                w.WriteNumber("shown_ms", Math.Max(0L, timer.ShownMs));
                if (timer.TotalMs > 0)
                {
                    w.WriteNumber("total_ms", timer.TotalMs);
                }
                w.WriteString("mode", ModeKey(timer.Mode));
                w.WriteEndObject();
            }
            else
            {
                w.WriteNull("timer");
            }
            if (media.HasTrack)
            {
                w.WriteStartObject("media");
                w.WriteString("title", media.Title);
                w.WriteString("artist", media.Artist);
                w.WriteString("app", media.AppName);
                w.WriteBoolean("playing", media.IsPlaying);
                if (artPath is { Length: > 0 })
                {
                    w.WriteString("art", artPath);
                }
                w.WriteEndObject();
            }
            else
            {
                w.WriteNull("media");
            }
            if (next is not null)
            {
                w.WriteStartObject("calendar");
                w.WriteString("title", next.Title);
                w.WriteNumber("starts_ms", next.StartsMs);
                w.WriteNumber("ends_ms", next.EndsMs);
                w.WriteEndObject();
            }
            else
            {
                w.WriteNull("calendar");
            }
            if (weather is not null)
            {
                w.WriteStartObject("weather");
                w.WriteNumber("temp_c", weather.TempC);
                w.WriteString("condition", weather.Condition);
                w.WriteString("city", weather.City);
                if (weather is { HighC: { } high, LowC: { } low })
                {
                    w.WriteNumber("high_c", high);
                    w.WriteNumber("low_c", low);
                }
                w.WriteEndObject();
            }
            else
            {
                w.WriteNull("weather");
            }
        });
    }

    /// <summary>The dictation part alone (the live level while it listens).</summary>
    public static string Level(ShellDictationPhase dictation, double level) => Write(w => Dictation(w, dictation, level));

    /// <summary>The helper's key for a timer kind.</summary>
    public static string ModeKey(ShellTimerMode mode) => mode switch
    {
        ShellTimerMode.Focus => "focus",
        ShellTimerMode.Break => "break",
        ShellTimerMode.Stopwatch => "stopwatch",
        _ => "timer",
    };

    private static void Dictation(Utf8JsonWriter w, ShellDictationPhase phase, double level)
    {
        if (phase == ShellDictationPhase.Idle)
        {
            w.WriteNull("dictation");
            return;
        }
        w.WriteStartObject("dictation");
        w.WriteString("phase", phase == ShellDictationPhase.Transcribing ? "transcribing" : "listening");
        w.WriteNumber("level", Math.Round(Math.Clamp(double.IsFinite(level) ? level : 0, 0, 1), 3));
        w.WriteEndObject();
    }

    private static string Write(Action<Utf8JsonWriter> body)
    {
        var buffer = new ArrayBufferWriter<byte>(256);
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            body(writer);
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }
}

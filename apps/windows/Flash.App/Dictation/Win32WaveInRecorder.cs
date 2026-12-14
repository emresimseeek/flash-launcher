using System.Runtime.InteropServices;
using Flash.Kit.Dictation;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Media.Audio;

namespace Flash.App.Dictation;

/// <summary>
/// Records the default microphone with the waveform-audio API straight into whisper.cpp's format (16 kHz mono
/// 16-bit PCM), so no resampling is needed. A thread of its own owns the device: it waits on the driver's event,
/// writes each finished buffer to the file and hands it back, and on stop resets the device, unprepares and frees
/// every buffer, closes the device and completes the WAV header. The samples go only to the temporary file.
/// </summary>
internal sealed class Win32WaveInRecorder(Microsoft.UI.Dispatching.DispatcherQueue queue) : IWavRecorder
{
    private const int BufferCount = 4;
    private const int BufferMs = 100;
    private const int WaitMs = 200;

    private Thread? _thread;
    private volatile bool _stopping;
    private TaskCompletionSource? _stopped;

    /// <inheritdoc />
    public Task<bool> StartAsync(string path, Action<double> level, CancellationToken ct = default)
    {
        if (_thread is not null)
        {
            return Task.FromResult(false);
        }
        var opened = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        _stopped = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        _stopping = false;
        var stopped = _stopped;
        // The pill lives on the UI thread; the level is posted there.
        void Post(double value) => _ = queue.TryEnqueue(() => level(value));
        _thread = new Thread(() => Record(path, Post, opened, stopped)) { IsBackground = true, Name = "dictation recorder" };
        _thread.Start();
        return opened.Task;
    }

    /// <inheritdoc />
    public async Task StopAsync()
    {
        if (_thread is null || _stopped is not { } stopped)
        {
            return;
        }
        _stopping = true;
        await stopped.Task.ConfigureAwait(true);
        _thread = null;
        _stopped = null;
    }

    private unsafe void Record(string path, Action<double> level, TaskCompletionSource<bool> opened, TaskCompletionSource stopped)
    {
        HWAVEIN device = default;
        var headers = (WAVEHDR*)NativeMemory.AllocZeroed((nuint)(sizeof(WAVEHDR) * BufferCount));
        const int bytesPerBuffer = WavFile.SampleRate * WavFile.BitsPerSample / 8 * BufferMs / 1000;
        var data = (byte*)NativeMemory.Alloc((nuint)(bytesPerBuffer * BufferCount));
        var prepared = 0;
        FileStream? file = null;
        using var ready = new AutoResetEvent(false);
        try
        {
            file = new FileStream(path, FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None);
            WavFile.WriteHeader(file, 0);
            var format = new WAVEFORMATEX
            {
                wFormatTag = (ushort)PInvoke.WAVE_FORMAT_PCM,
                nChannels = (ushort)WavFile.Channels,
                nSamplesPerSec = WavFile.SampleRate,
                wBitsPerSample = (ushort)WavFile.BitsPerSample,
                nBlockAlign = (ushort)(WavFile.Channels * WavFile.BitsPerSample / 8),
                nAvgBytesPerSec = (uint)(WavFile.SampleRate * WavFile.Channels * WavFile.BitsPerSample / 8),
            };
            var result = PInvoke.waveInOpen(&device, PInvoke.WAVE_MAPPER, &format,
                (nuint)ready.SafeWaitHandle.DangerousGetHandle(), 0, MIDI_WAVE_OPEN_TYPE.CALLBACK_EVENT);
            if (result != 0)
            {
                AppLog.Warn($"dictation microphone not opened mmresult={result}");
                opened.TrySetResult(false);
                return;
            }
            for (var i = 0; i < BufferCount; i++)
            {
                headers[i].lpData = new Windows.Win32.Foundation.PSTR(data + (i * bytesPerBuffer));
                headers[i].dwBufferLength = bytesPerBuffer;
                if (PInvoke.waveInPrepareHeader(device, &headers[i], (uint)sizeof(WAVEHDR)) != 0)
                {
                    break;
                }
                prepared++;
                _ = PInvoke.waveInAddBuffer(device, &headers[i], (uint)sizeof(WAVEHDR));
            }
            if (prepared == 0 || PInvoke.waveInStart(device) != 0)
            {
                opened.TrySetResult(false);
                return;
            }
            opened.TrySetResult(true);
            while (!_stopping)
            {
                _ = ready.WaitOne(WaitMs);
                Drain(device, headers, prepared, file, level, requeue: true);
            }
            // Reset returns every queued buffer as done, so the last partial one is written too.
            _ = PInvoke.waveInReset(device);
            Drain(device, headers, prepared, file, level, requeue: false);
            WavFile.Finish(file);
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            AppLog.Warn($"dictation recording failed type={e.GetType().Name}");
            opened.TrySetResult(false);
        }
        finally
        {
            if (!device.IsNull)
            {
                _ = PInvoke.waveInReset(device);
                for (var i = 0; i < prepared; i++)
                {
                    _ = PInvoke.waveInUnprepareHeader(device, &headers[i], (uint)sizeof(WAVEHDR));
                }
                _ = PInvoke.waveInClose(device);
            }
            NativeMemory.Free(data);
            NativeMemory.Free(headers);
            file?.Dispose();
            stopped.TrySetResult();
        }
    }

    private static unsafe void Drain(HWAVEIN device, WAVEHDR* headers, int count, FileStream file, Action<double> level, bool requeue)
    {
        for (var i = 0; i < count; i++)
        {
            ref var header = ref headers[i];
            if ((header.dwFlags & PInvoke.WHDR_DONE) == 0)
            {
                continue;
            }
            var recorded = new ReadOnlySpan<byte>(header.lpData.Value, (int)header.dwBytesRecorded);
            if (recorded.Length > 0)
            {
                file.Write(recorded);
                level(WavFile.Level(recorded));
            }
            header.dwFlags &= ~PInvoke.WHDR_DONE;
            header.dwBytesRecorded = 0;
            if (requeue)
            {
                _ = PInvoke.waveInAddBuffer(device, &headers[i], (uint)sizeof(WAVEHDR));
            }
        }
    }
}

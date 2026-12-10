using System.Runtime.InteropServices;
using Flash.Kit.Audio;

namespace Flash.App.Audio;

/// <summary>
/// NativeAOT Win32 <c>winmm.dll</c> double-buffered 44.1 kHz 16-bit PCM waveOut audio driver.
/// Opens the audio device strictly while playing and immediately calls <c>waveOutReset</c> +
/// <c>waveOutClose</c> when paused, stopped, or disposed (0 audio handles, 0 threads, 0 CPU when idle).
/// </summary>
internal sealed unsafe partial class Win32AmbientNoiseDriver : IDisposable
{
    private const uint WaveMapper = 0xFFFF_FFFFu;
    private const ushort WaveFormatPcm = 1;
    private const uint WhdrDone = 0x0000_0001u;
    private const uint MmSysErrNoError = 0;

    private readonly AmbientDspEngine _dsp = new();
    private readonly Func<(double Master, double Brown, double Pink, double Rain, double White)> _readMix;
    private readonly object _gate = new();
    private nint _hWaveOut;
    private short[]? _buf0;
    private short[]? _buf1;
    private GCHandle _pin0;
    private GCHandle _pin1;
    private WaveHdr* _hdr0;
    private WaveHdr* _hdr1;
    private Thread? _pumpThread;
    private volatile bool _running;
    private bool _disposed;

    public Win32AmbientNoiseDriver(Func<(double Master, double Brown, double Pink, double Rain, double White)> readMix)
    {
        _readMix = readMix;
    }

    /// <summary>Opens <c>waveOut</c> and begins double-buffered PCM synthesis.</summary>
    public bool Start()
    {
        lock (_gate)
        {
            if (_disposed)
            {
                return false;
            }
            if (_running)
            {
                return true;
            }

            var fmt = new WaveFormatEx
            {
                WFormatTag = WaveFormatPcm,
                NChannels = AmbientNoiseMetrics.Channels,
                NSamplesPerSec = AmbientNoiseMetrics.SampleRate,
                WBitsPerSample = AmbientNoiseMetrics.BitsPerSample,
                NBlockAlign = AmbientNoiseMetrics.Channels * (AmbientNoiseMetrics.BitsPerSample / 8),
                NAvgBytesPerSec = AmbientNoiseMetrics.SampleRate * AmbientNoiseMetrics.Channels * (AmbientNoiseMetrics.BitsPerSample / 8),
                CbSize = 0,
            };

            nint handle = 0;
            var res = WaveOutOpen(&handle, WaveMapper, &fmt, 0, 0, 0);
            if (res != MmSysErrNoError || handle == 0)
            {
                return false;
            }

            _hWaveOut = handle;
            _dsp.Reset();
            _buf0 = new short[AmbientNoiseMetrics.BufferSamples];
            _buf1 = new short[AmbientNoiseMetrics.BufferSamples];
            _pin0 = GCHandle.Alloc(_buf0, GCHandleType.Pinned);
            _pin1 = GCHandle.Alloc(_buf1, GCHandleType.Pinned);
            _hdr0 = (WaveHdr*)NativeMemory.AllocZeroed((nuint)sizeof(WaveHdr));
            _hdr1 = (WaveHdr*)NativeMemory.AllocZeroed((nuint)sizeof(WaveHdr));

            var byteLen = (uint)(AmbientNoiseMetrics.BufferSamples * sizeof(short));
            _hdr0->LpData = (byte*)_pin0.AddrOfPinnedObject();
            _hdr0->DwBufferLength = byteLen;
            _hdr1->LpData = (byte*)_pin1.AddrOfPinnedObject();
            _hdr1->DwBufferLength = byteLen;

            if (WaveOutPrepareHeader(_hWaveOut, _hdr0, (uint)sizeof(WaveHdr)) != MmSysErrNoError
                || WaveOutPrepareHeader(_hWaveOut, _hdr1, (uint)sizeof(WaveHdr)) != MmSysErrNoError)
            {
                StopLocked();
                return false;
            }

            FillAndWrite(_buf0, _hdr0);
            FillAndWrite(_buf1, _hdr1);

            _running = true;
            _pumpThread = new Thread(PumpLoop)
            {
                Name = "Flash.AmbientNoise.AudioPump",
                IsBackground = true,
            };
            _pumpThread.Start();
            return true;
        }
    }

    /// <summary>Immediately stops playback, resets and closes <c>waveOut</c>, and frees all buffers.</summary>
    public void Stop()
    {
        Thread? thread;
        lock (_gate)
        {
            _running = false;
            thread = _pumpThread;
            _pumpThread = null;
        }
        thread?.Join(TimeSpan.FromMilliseconds(500));
        lock (_gate)
        {
            StopLocked();
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        Stop();
    }

    private void PumpLoop()
    {
        while (_running)
        {
            var wroteAny = false;
            lock (_gate)
            {
                if (!_running || _hWaveOut == 0)
                {
                    break;
                }
                if (_hdr0 != null && (_hdr0->DwFlags & WhdrDone) != 0 && _buf0 is not null)
                {
                    FillAndWrite(_buf0, _hdr0);
                    wroteAny = true;
                }
                if (_hdr1 != null && (_hdr1->DwFlags & WhdrDone) != 0 && _buf1 is not null)
                {
                    FillAndWrite(_buf1, _hdr1);
                    wroteAny = true;
                }
            }
            if (!wroteAny)
            {
                Thread.Sleep(20);
            }
        }
    }

    private void FillAndWrite(short[] buffer, WaveHdr* header)
    {
        var (master, brown, pink, rain, white) = _readMix();
        _dsp.FillPcm16(buffer, master, brown, pink, rain, white);
        _ = WaveOutWrite(_hWaveOut, header, (uint)sizeof(WaveHdr));
    }

    private void StopLocked()
    {
        _running = false;
        if (_hWaveOut != 0)
        {
            _ = WaveOutReset(_hWaveOut);
            if (_hdr0 != null)
            {
                _ = WaveOutUnprepareHeader(_hWaveOut, _hdr0, (uint)sizeof(WaveHdr));
            }
            if (_hdr1 != null)
            {
                _ = WaveOutUnprepareHeader(_hWaveOut, _hdr1, (uint)sizeof(WaveHdr));
            }
            _ = WaveOutClose(_hWaveOut);
            _hWaveOut = 0;
        }
        if (_hdr0 != null)
        {
            NativeMemory.Free(_hdr0);
            _hdr0 = null;
        }
        if (_hdr1 != null)
        {
            NativeMemory.Free(_hdr1);
            _hdr1 = null;
        }
        if (_pin0.IsAllocated)
        {
            _pin0.Free();
        }
        if (_pin1.IsAllocated)
        {
            _pin1.Free();
        }
        _buf0 = null;
        _buf1 = null;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct WaveFormatEx
    {
        public ushort WFormatTag;
        public ushort NChannels;
        public uint NSamplesPerSec;
        public uint NAvgBytesPerSec;
        public ushort NBlockAlign;
        public ushort WBitsPerSample;
        public ushort CbSize;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct WaveHdr
    {
        public byte* LpData;
        public uint DwBufferLength;
        public uint DwBytesRecorded;
        public nuint DwUser;
        public uint DwFlags;
        public uint DwLoops;
        public WaveHdr* LpNext;
        public nuint Reserved;
    }

    [LibraryImport("winmm.dll", EntryPoint = "waveOutOpen")]
    private static partial uint WaveOutOpen(
        nint* phwo,
        uint uDeviceID,
        WaveFormatEx* pwfx,
        nuint dwCallback,
        nuint dwInstance,
        uint fdwOpen);

    [LibraryImport("winmm.dll", EntryPoint = "waveOutPrepareHeader")]
    private static partial uint WaveOutPrepareHeader(nint hwo, WaveHdr* pwh, uint cbwh);

    [LibraryImport("winmm.dll", EntryPoint = "waveOutWrite")]
    private static partial uint WaveOutWrite(nint hwo, WaveHdr* pwh, uint cbwh);

    [LibraryImport("winmm.dll", EntryPoint = "waveOutReset")]
    private static partial uint WaveOutReset(nint hwo);

    [LibraryImport("winmm.dll", EntryPoint = "waveOutUnprepareHeader")]
    private static partial uint WaveOutUnprepareHeader(nint hwo, WaveHdr* pwh, uint cbwh);

    [LibraryImport("winmm.dll", EntryPoint = "waveOutClose")]
    private static partial uint WaveOutClose(nint hwo);
}

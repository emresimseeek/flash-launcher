using System.Runtime.InteropServices;
using Flash.Kit.Apps;
using Windows.Win32;
using Windows.Win32.Data.Xml.XmlLite;
using Windows.Win32.Foundation;
using Windows.Win32.System.Com;

namespace Flash.App.Platform;

/// <summary>
/// A package manifest read with the system's XmlLite. System.Xml would do the same job but adds about
/// 3 MB to the NativeAOT executable; XmlLite is part of Windows and costs about 11 KB.
/// </summary>
internal sealed unsafe partial class XmlLiteManifest : IManifestElements
{
    private const int SOk = 0;

    private IStream* _stream;
    private IXmlReader* _reader;

    private XmlLiteManifest()
    {
    }

    public int Depth { get; private set; }

    /// <summary>Opens a manifest file for reading; a file that cannot be opened throws COMException.</summary>
    public static XmlLiteManifest Open(string path)
    {
        var manifest = new XmlLiteManifest();
        try
        {
            IStream* stream;
            // Read-only, and nobody may write the file while it is parsed; STGM_FAILIFTHERE (0) with
            // fCreate false opens an existing file and fails on a missing one.
            Check(PInvoke.SHCreateStreamOnFileEx(path, (uint)(STGM.STGM_READ | STGM.STGM_SHARE_DENY_WRITE), 0, false, null, &stream));
            manifest._stream = stream;
            IXmlReader* reader;
            var iid = IXmlReader.IID_Guid;
            Check(PInvoke.CreateXmlReader(&iid, (void**)&reader, null));
            manifest._reader = reader;
            // Prohibit is XmlLite's default; set anyway so a manifest with a DTD fails whatever the default
            // becomes, as an entity could otherwise change the names.
            Check(reader->SetProperty((uint)XmlReaderProperty.XmlReaderProperty_DtdProcessing, (nint)DtdProcessing.DtdProcessing_Prohibit));
            Check(reader->SetInput((IUnknown*)stream));
            return manifest;
        }
        catch
        {
            manifest.Dispose();
            throw;
        }
    }

    public bool Next()
    {
        while (true)
        {
            XmlNodeType type;
            var hr = _reader->Read(&type);
            Check(hr);
            // S_FALSE is the end of the input.
            if (hr.Value != SOk)
            {
                return false;
            }
            if (type == XmlNodeType.XmlNodeType_Element)
            {
                uint depth;
                Check(_reader->GetDepth(&depth));
                Depth = (int)depth;
                return true;
            }
        }
    }

    public bool Is(string localName)
    {
        PCWSTR name;
        uint length;
        Check(_reader->GetLocalName(&name, &length));
        return new ReadOnlySpan<char>(name.Value, (int)length).SequenceEqual(localName);
    }

    public string? Attribute(string name)
    {
        HRESULT hr;
        fixed (char* local = name)
        {
            // A null namespace matches only attributes without one, as the manifest's own attributes are.
            hr = _reader->MoveToAttributeByName(local, default);
        }
        Check(hr);
        // S_FALSE: no such attribute, and the reader stays on the element.
        if (hr.Value != SOk)
        {
            return null;
        }
        PCWSTR value;
        uint length;
        Check(_reader->GetValue(&value, &length));
        // Copied before the reader moves, which may reuse the buffer.
        var text = new string(value.Value, 0, (int)length);
        Check(_reader->MoveToElement());
        return text;
    }

    public void Dispose()
    {
        if (_reader is not null)
        {
            _reader->Release();
            _reader = null;
        }
        if (_stream is not null)
        {
            _stream->Release();
            _stream = null;
        }
    }

    private static void Check(HRESULT hr)
    {
        if (hr.Failed)
        {
            throw new COMException("The package manifest could not be read.", hr.Value);
        }
    }
}

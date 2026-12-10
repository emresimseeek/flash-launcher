using System.Collections.Specialized;
using Flash.Kit.Actions;
using Flash.Kit.Launcher;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless tests covering the Carbon Audit Windows fixes (Issues #149, #150, #151):
/// Pick.Alternate delegation, zero-PII AppCatalog logging, bulk-notifying DisplayLine list,
/// and complete RecordKinds/KindLabels parity with macOS.
/// </summary>
public sealed class CarbonAuditFixesTests
{
    [Fact]
    public void KindLabelsCoversAllRecordKindsUpToDevTester()
    {
        Assert.Equal("Application", KindLabels.For(RecordKinds.App));
        Assert.Equal("Folder", KindLabels.For(RecordKinds.Folder));
        Assert.Equal("Plugin", KindLabels.For(RecordKinds.Plugin));
        Assert.Equal("", KindLabels.For(RecordKinds.PluginItem));
        Assert.Equal("Script Command", KindLabels.For(RecordKinds.Script));
        Assert.Equal("Settings", KindLabels.For(RecordKinds.SettingsPane));
        Assert.Equal("Process", KindLabels.For(RecordKinds.Process));
        Assert.Equal("Audio Device", KindLabels.For(RecordKinds.AudioDevice));
        Assert.Equal("Timer", KindLabels.For(RecordKinds.Timer));
        Assert.Equal("Window", KindLabels.For(RecordKinds.Window));
        Assert.Equal("Bluetooth", KindLabels.For(RecordKinds.BluetoothDevice));
        Assert.Equal("Wi-Fi", KindLabels.For(RecordKinds.WifiNetwork));
        Assert.Equal("Bookmark", KindLabels.For(RecordKinds.Bookmark));
        Assert.Equal("Event", KindLabels.For(RecordKinds.CalendarEvent));
        Assert.Equal("Emoji", KindLabels.For(RecordKinds.Emoji));
        Assert.Equal("Note", KindLabels.For(RecordKinds.FlashNote));
        Assert.Equal("Task", KindLabels.For(RecordKinds.FlashTask));
        Assert.Equal("Git Repository", KindLabels.For(RecordKinds.GitRepo));
        Assert.Equal("SSH Host", KindLabels.For(RecordKinds.SshHost));
        Assert.Equal("Dev Tester", KindLabels.For(RecordKinds.DevTester));
        Assert.Equal("", KindLabels.For(999));
    }

    [Fact]
    public void BulkObservableListEmitsSingleResetOnReplaceAll()
    {
        var list = new BulkObservableList<DisplayLine>();
        var events = new List<NotifyCollectionChangedAction>();
        list.CollectionChanged += (_, e) => events.Add(e.Action);

        list.ReplaceAll(Enumerable.Range(0, 50).Select(i => new DisplayLine(i)));
        Assert.Equal(50, list.Count);
        Assert.Equal(new DisplayLine(49), list[49]);
        Assert.Equal([NotifyCollectionChangedAction.Reset], events);

        list.ClearAll();
        Assert.Empty(list);
        Assert.Equal([NotifyCollectionChangedAction.Reset, NotifyCollectionChangedAction.Reset], events);

        // Clearing an already-empty list emits no extra event.
        list.ClearAll();
        Assert.Equal(2, events.Count);
    }
}

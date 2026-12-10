using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Quick Video Compressor, Trimmer, and Audio Extractor HUD wiring and shutdown cleanup.</summary>
public partial class App
{
    private VideoToolsController? _videoTools;

    private void AppendVideoToolsActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(VideoToolsAction.CreateRowActions());
    }

    private bool TryRunVideoToolsShortcut(Shortcut shortcut)
    {
        if (VideoToolsAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunVideoToolsAction(VideoToolsActionKind.ToggleHud);
        return true;
    }

    private bool TryRunVideoToolsAction(RowAction action)
    {
        if (VideoToolsAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunVideoToolsAction(kind);
        return true;
    }

    private void RunVideoToolsAction(VideoToolsActionKind kind)
    {
        _videoTools ??= new VideoToolsController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case VideoToolsActionKind.ToggleHud:
                _videoTools.ToggleHud();
                break;
            case VideoToolsActionKind.CompressVideo:
                _videoTools.OpenInMode(VideoToolMode.Compress);
                break;
            case VideoToolsActionKind.TrimVideo:
                _videoTools.OpenInMode(VideoToolMode.Trim);
                break;
            case VideoToolsActionKind.ExtractAudio:
                _videoTools.OpenInMode(VideoToolMode.ExtractAudio);
                break;
        }
    }

    private void ApplyVideoToolsAppearance(string? appearance) =>
        _videoTools?.ApplyAppearance(appearance);

    private void DisposeVideoTools()
    {
        _videoTools?.Dispose();
        _videoTools = null;
    }
}

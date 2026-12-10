using Flash.Core;

namespace Flash.Bridge.Tests;

internal sealed partial class ScenarioPlayer
{
    private void RunTextInputSet(Dictionary<string, object?> step, int l)
    {
        var text = step.TryGetValue("text", out var raw) && raw is not null ? Str(raw) : "";
        var source = (step.GetValueOrDefault("source") as string) switch
        {
            "selection" => TextSource.Selection,
            "clipboard_history" => TextSource.ClipboardHistory,
            var other => throw new InvalidOperationException($"unknown text source {other}"),
        };
        var flags = TextInputFlags.None;
        if (step.GetValueOrDefault("turkish") as bool? == true)
        {
            flags |= TextInputFlags.Turkish;
        }
        if (step.GetValueOrDefault("not_editable") as bool? == true)
        {
            flags |= TextInputFlags.NotEditable;
        }
        CheckStatus(step, Call(() => CoreOf(l).SetTextInput(text, source, flags)));
    }
}

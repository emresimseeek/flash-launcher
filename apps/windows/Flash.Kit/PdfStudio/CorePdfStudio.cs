using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Support;

namespace Flash.Kit.PdfStudio;

/// <summary>The studio's core calls on the real core, with the tool rows found in the session's shown block.</summary>
public sealed class CorePdfStudio(ICoreClient core, Func<IRowBlock?> block) : IPdfStudioCore
{
    /// <inheritdoc />
    public bool IsBlockShown => block() is { Count: > 0 };

    /// <inheritdoc />
    public PdfToolRow? FindToolRow(string toolId)
    {
        if (block() is not { } shown)
        {
            return null;
        }
        // A plugin row's item key ends with its row id after a hash, which is the stable name of the tool.
        var suffix = "#" + toolId;
        for (var row = 0; row < shown.Count; row++)
        {
            try
            {
                if (core.RowItemKey(shown.QueryNo, shown.BlockNo, (uint)row).EndsWith(suffix, StringComparison.Ordinal))
                {
                    return new PdfToolRow(shown.QueryNo, shown.BlockNo, (uint)row);
                }
            }
            catch (FlashException e)
            {
                AppLog.Info($"pdf studio row key failed kind={e.Kind}");
                return null;
            }
        }
        return null;
    }

    /// <inheritdoc />
    public FlashAction ActivateRow(PdfToolRow row, uint actionIndex) =>
        core.ActivatePluginAction(row.QueryNo, row.BlockNo, row.Row, actionIndex);

    /// <inheritdoc />
    public IReadOnlyCollection<string> FormFieldIds(string plugin, uint pageNo) =>
        core.PageGet(plugin, pageNo).Form.Select(r => r.Id).Where(id => id.Length > 0).ToHashSet(StringComparer.Ordinal);

    /// <inheritdoc />
    public void FormSubmit(string plugin, uint pageNo, IReadOnlyDictionary<string, string> values) =>
        core.FormSubmit(plugin, pageNo, values);

    /// <inheritdoc />
    public IReadOnlyList<PageStateRecord> PageState(string plugin, uint pageNo) => core.PageState(plugin, pageNo);

    /// <inheritdoc />
    public FlashAction PageActivate(string plugin, uint pageNo, uint pick) => core.PageActivate(plugin, pageNo, pick);

    /// <inheritdoc />
    public void PageClose(string plugin, uint pageNo) => _ = core.PageClose(plugin, pageNo);
}

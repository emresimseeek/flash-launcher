using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Shortcuts &amp; Behavior: the launcher (Tab asks AI, the <c>? </c> prefix, Quick AI inline or floating), Selection
/// AI (its hotkey, Quick Fix's hotkey and the copy fallback), and Chat &amp; MCP (Keep on Top, the send key,
/// automatic MCP tools, the approval policy and a way to the MCP servers).
/// </summary>
internal sealed partial class AiPage
{
    private static readonly (string Value, string Label)[] _surfaces = [("inline", "Inline in Launcher"), ("floating", "Floating Window")];
    private static readonly (string Value, string Label)[] _sendKeys = [("enter", "Enter"), ("ctrl", "Ctrl+Enter")];
    private static readonly (string Value, string Label)[] _policies = [("ask", "Ask Every Time"), ("readonly", "Allow Read-Only in Chats")];

    private ToggleButton? _tabSwitch;
    private ToggleButton? _prefixSwitch;
    private StackPanel? _surface;
    private ToggleButton? _fallbackSwitch;
    private ToggleButton? _pinSwitch;
    private StackPanel? _sendKey;
    private ToggleButton? _mcpSwitch;
    private StackPanel? _policy;
    private TextBlock? _behaviorLine;
    private readonly List<(string Command, ShortcutRecorderControl Recorder)> _commandRecorders = [];

    private void BuildBehavior(StackPanel panel)
    {
        var r = _model.Routing;
        _tabSwitch = Switch(_model.State.QuickAiTab, "Tab Asks AI", _model.SetQuickAiTab, "flash.settings.ai.tab");
        _prefixSwitch = Switch(r.QuickPrefixEnabled, "Question Mark Prefix", _model.SetQuickPrefixEnabled, "flash.settings.ai.prefix");
        _surface = Segments("aiSurface", _surfaces, r.QuickInlineMode ? "inline" : "floating", v => _model.SetQuickInlineMode(v == "inline"), "flash.settings.ai.surface");
        panel.Children.Add(Heading("Launcher"));
        panel.Children.Add(Card(
            Row("Tab Asks AI", _tabSwitch, Note("Tab on a typed root search asks the AI. With nothing typed, Tab still opens the clipboard history.")),
            Row("? Prefix", _prefixSwitch, Note("Typing \"? \" first in the launcher turns the search into a question.")),
            Row("Quick AI Surface", _surface, Note("Inline answers under the search field; Floating opens the Quick AI window."))));

        _fallbackSwitch = Switch(_model.CopyFallback, "Copy Fallback", _model.SetCopyFallback, "flash.settings.ai.copy-fallback");
        panel.Children.Add(Heading("Selection AI"));
        panel.Children.Add(Card(
            Row("Selection AI Palette", CommandRecorder(AiPageModel.SelectionPaletteCommand, "Selection AI hotkey"),
                Note("Select text in any app and press it: presets, an instruction, Replace or Insert Below.")),
            Row("Quick Fix", CommandRecorder("ai.quick_fix", "Quick Fix hotkey"),
                Note("Fixes spelling and grammar of the selection in place, with no window.")),
            Row("Copy Fallback", _fallbackSwitch,
                Note("When an app does not share its selection, copy it with Ctrl+C and put your clipboard back. Off by default."))));

        _pinSwitch = Switch(r.ChatPinned, "Keep AI Chat on Top", _model.SetChatPinned, "flash.settings.ai.chat-pinned");
        _sendKey = Segments("aiSendKey", _sendKeys, r.ChatSendOnEnter ? "enter" : "ctrl", v => _model.SetChatSendOnEnter(v == "enter"), "flash.settings.ai.send-key");
        _mcpSwitch = Switch(r.AutoMcpTools, "Offer MCP Tools", _model.SetAutoMcpTools, "flash.settings.ai.mcp-auto");
        _policy = Segments("aiPolicy", _policies, r.McpAllowReadonlySession ? "readonly" : "ask", v => _model.SetMcpAllowReadonlySession(v == "readonly"), "flash.settings.ai.mcp-policy");
        var configure = Link("Configure MCP Servers →", () => _openMcpHub?.Invoke());
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(configure, "flash.settings.ai.mcp-configure");
        _behaviorLine = StatusLine();
        panel.Children.Add(Heading("Chat & MCP"));
        panel.Children.Add(Card(
            Row("Keep AI Chat on Top", _pinSwitch, Note("Off by default; the chat's own pin changes it for one session.")),
            Row("Send With", _sendKey, Note("The other key adds a new line.")),
            Row("Offer MCP Tools", _mcpSwitch, Note("Connected MCP Hub tools are offered in AI Chat without typing @mcp.")),
            Row("MCP Approval", _policy, Note("A tool that changes data always asks first, whatever this says.")),
            Row("MCP Servers", configure, _behaviorLine)));
    }

    private ShortcutRecorderControl CommandRecorder(string command, string label)
    {
        var recorder = new ShortcutRecorderControl(_recorder, _model.CommandHotkey(command), $"flash.settings.ai.hotkey.{command}", label, isClearable: true)
        {
            Taken = combo => _model.SetCommandHotkey(command, combo),
            Cleared = () => _model.ClearCommandHotkey(command),
        };
        _commandRecorders.Add((command, recorder));
        return recorder;
    }

    private void RefreshBehavior()
    {
        if (_tabSwitch is null)
        {
            return;
        }
        var r = _model.Routing;
        SetSwitch(_tabSwitch, _model.State.QuickAiTab);
        foreach (var (command, recorder) in _commandRecorders.Where(r => !r.Recorder.IsRecording))
        {
            recorder.Show(_model.CommandHotkey(command));
        }
        SetSwitch(_prefixSwitch!, r.QuickPrefixEnabled);
        SetChoice(_surface!, _surfaces, r.QuickInlineMode ? "inline" : "floating");
        SetSwitch(_fallbackSwitch!, _model.CopyFallback);
        SetSwitch(_pinSwitch!, r.ChatPinned);
        SetChoice(_sendKey!, _sendKeys, r.ChatSendOnEnter ? "enter" : "ctrl");
        SetSwitch(_mcpSwitch!, r.AutoMcpTools);
        SetChoice(_policy!, _policies, r.McpAllowReadonlySession ? "readonly" : "ask");
        var error = new[] { "tab", "prefix", "inline", "copy-fallback", "pinned", "send", "mcp-auto", "mcp-readonly" }
            .Select(_model.ErrorOf).FirstOrDefault(e => e is not null);
        SetLine(_behaviorLine!, error ?? "The servers, their tools and who may call them live in the MCP Hub.",
            error is null ? "FlashTextSecondaryBrush" : "FlashStatusDangerBrush");
    }
}

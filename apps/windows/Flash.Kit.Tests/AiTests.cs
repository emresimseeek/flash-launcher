using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.AI;
using Flash.Kit.App;
using Flash.Kit.Dictation;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Secrets;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>The desktop as the AI sees it: a set selection, and every paste, copy and capture recorded.</summary>
internal sealed class FakeAiHost : IAiHost
{
    public string? Selection { get; set; }

    public AiImage? Screen { get; set; }

    public List<string> Pasted { get; } = [];

    public List<string> Copied { get; } = [];

    public void ReadSelection(Action<string?> answer) => answer(Selection);

    public void Paste(string text, Action<string?> done)
    {
        Pasted.Add(text);
        done(null);
    }

    public void Copy(string text, Action<string?> done)
    {
        Copied.Add(text);
        done(null);
    }

    public void CaptureScreen(Action<AiImage?> done) => done(Screen);
}

/// <summary>A scripted AI core: a set state and stream, every command recorded.</summary>
internal sealed class ScriptedAi : IAiCore
{
    public string StateJson { get; set; } = """{"enabled":true,"stream":{"stream_id":0,"status":"idle"}}""";

    public string StreamJson { get; set; } = """{"stream_id":0,"status":"idle"}""";

    public List<string> Sent { get; } = [];

    public Func<string, string?>? Answer { get; set; }

    public string State() => StateJson;

    public string Command(string json)
    {
        Sent.Add(json);
        if (Answer?.Invoke(json) is { } answer)
        {
            return answer;
        }
        return json.Contains("\"op\":\"ask\"", StringComparison.Ordinal) || json.Contains("stream_snapshot", StringComparison.Ordinal)
            || json.Contains("\"op\":\"cancel\"", StringComparison.Ordinal)
            ? StreamJson
            : "{}";
    }

    public static string Stream(ulong id, string status, string text = "", string error = "") =>
        $$"""{"stream_id":{{id}},"status":"{{status}}","mode":"command","text":"{{text}}","error":"{{error}}"}""";
}

/// <summary>Flash AI on Windows: the controller and the settings page over the real core where they can be, the
/// Quick Fix paste and the stream handling over a scripted one, the Tab opt-in, the row symbols and Dictate to AI.</summary>
public sealed class AiTests
{
    private const string SecretKey = "sk-flash-test-0123456789";

    // A loopback port nothing listens on, so an ask fails at once instead of reaching a local server.
    private const string DeadServer = "\"http://127.0.0.1:9\"";

    private static (Flash.Core.Core Core, CoreClient Client) RealCore(Scratch scratch)
    {
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Error);
        var core = start.Core!;
        return (core, new CoreClient(core));
    }

    private static (AiController Ai, FakeAiHost Host, List<string> Lines) Controller(IAiCore core)
    {
        var host = new FakeAiHost();
        var lines = new List<string>();
        var ai = new AiController(core, host, lines.Add);
        _ = ai.Refresh();
        return (ai, host, lines);
    }

    // State, providers and models.

    [Fact]
    public void TheStateListsEveryProviderAndModelsThatJoinThem()
    {
        using var scratch = new Scratch("ai-state");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (ai, _, _) = Controller(new CoreAi(client));
            var state = ai.Current;

            Assert.True(state.Enabled);
            Assert.False(state.QuickAiTab);
            Assert.Equal("ollama", state.DefaultProvider);
            Assert.Equal("0.7", state.Temperature);
            Assert.Equal(["ollama", "lmstudio", "mlx"], state.Providers.Where(p => p.IsLocal).Select(p => p.Id));
            Assert.All(state.Providers.Where(p => p.IsLocal || p.IsCli), p => Assert.True(p.HasKey));
            Assert.All(state.Providers.Where(p => !p.IsLocal && !p.IsCli), p => Assert.False(p.HasKey));
            Assert.NotEmpty(state.Models);
            // The model list spells providers in snake case; each still names a listed provider.
            Assert.All(state.Models, m => Assert.NotNull(state.ProviderOf(m.ProviderId)));
            Assert.Contains(state.Models, m => m.Provider == "lm_studio" && m.ProviderId == "lmstudio");
            Assert.NotEmpty(state.ModelsOf("lmstudio"));
            Assert.Equal(AiStream.Idle.Status, state.Stream.Status);
        }
    }

    [Fact]
    public void AKeyIsSavedAndDeletedAndNeverAppearsInTheState()
    {
        using var scratch = new Scratch("ai-keys");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (ai, _, lines) = Controller(new CoreAi(client));
            var cloud = ai.Current.Providers.First(p => !p.IsLocal && !p.IsCli).Id;

            Assert.True(ai.SetApiKey(cloud, "  " + SecretKey + "  "));
            Assert.True(ai.Current.ProviderOf(cloud)!.HasKey);
            Assert.Equal("Key saved in Credential Manager", lines[^1]);
            Assert.DoesNotContain(SecretKey, client.AiStateJson(), StringComparison.Ordinal);
            Assert.DoesNotContain(SecretKey, client.AiCommandJson(AiJson.Op("list_models")), StringComparison.Ordinal);
            Assert.DoesNotContain(lines, l => l.Contains(SecretKey, StringComparison.Ordinal));

            Assert.True(ai.DeleteApiKey(cloud));
            Assert.False(ai.Current.ProviderOf(cloud)!.HasKey);

            // A local provider takes no key, and a blank key is not sent.
            Assert.False(ai.SetApiKey("ollama", SecretKey));
            var sentBefore = lines.Count;
            Assert.False(ai.SetApiKey(cloud, "   "));
            Assert.Equal("Paste a key first", lines[^1]);
            Assert.Equal(sentBefore + 1, lines.Count);
        }
    }

    // Chats.

    [Fact]
    public void ChatsAreCreatedRenamedPinnedArchivedSearchedAndDeleted()
    {
        using var scratch = new Scratch("ai-chats");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (ai, _, _) = Controller(new CoreAi(client));
            var first = ai.CreateChat("Trip plans")!;
            var second = ai.CreateChat("Code review")!;
            Assert.Equal("Trip plans", first.Title);
            Assert.Equal(2, ai.Chats().Count);

            Assert.Equal("Holiday plans", ai.RenameChat(first.Id, "  Holiday plans ")!.Title);
            Assert.Null(ai.RenameChat(first.Id, "   "));

            Assert.True(ai.PinChat(first.Id, pinned: true)!.Pinned);
            Assert.Equal(first.Id, ai.Chats()[0].Id);

            Assert.True(ai.ArchiveChat(second.Id, archived: true)!.Archived);
            Assert.Equal([first.Id], ai.Chats().Select(c => c.Id));
            Assert.Equal(2, ai.Chats(includeArchived: true).Count);

            Assert.Equal([first.Id], ai.Chats(includeArchived: true, query: "holiday").Select(c => c.Id));
            Assert.Empty(ai.Chats(includeArchived: true, query: "nothing like this"));

            Assert.True(ai.DeleteChat(second.Id));
            Assert.Null(ai.Chat(second.Id));
            Assert.Single(ai.Chats(includeArchived: true));
            Assert.Equal(first.Id, ai.Chat(first.Id)!.Chat.Id);
        }
    }

    [Fact]
    public void AQuickAnswerMovesIntoANewChat()
    {
        using var scratch = new Scratch("ai-promote");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            client.SetSetting("ai.ollama_url", DeadServer);
            var (ai, _, _) = Controller(new CoreAi(client));
            Assert.Null(ai.PromoteQuickToChat());

            // Nothing listens on the port, so the answer fails; the exchange still moves with its prompt.
            var stream = ai.Ask(new AiAsk { Prompt = "what is a monad @clipboard" })!;
            Assert.Equal(AiValues.StatusStreaming, stream.Status);
            Assert.Equal("quick", stream.Mode);
            Assert.Contains("@clipboard", stream.ContextTags);

            var chat = ai.PromoteQuickToChat()!;
            Assert.Equal("what is a monad @clipboard", chat.Title);
            var detail = ai.Chat(chat.Id)!;
            var message = detail.Messages[0];
            Assert.True(message.IsUser);
            Assert.Equal("what is a monad @clipboard", message.Content);
            Assert.Contains(chat.Id, ai.Chats().Select(c => c.Id));
            ai.Cancel();
        }
    }

    [Fact]
    public void AChatTurnWithNoChatStartsOne()
    {
        using var scratch = new Scratch("ai-chat-send");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            client.SetSetting("ai.ollama_url", DeadServer);
            var (ai, _, _) = Controller(new CoreAi(client));
            var stream = ai.SendChat("", new AiAsk { Prompt = "Plan a sprint" })!;

            Assert.Equal("chat", stream.Mode);
            var chat = Assert.Single(ai.Chats());
            Assert.Equal(chat.Id, stream.ChatId);
            Assert.Equal("Plan a sprint", chat.Title);
            Assert.Null(ai.SendChat(chat.Id, new AiAsk { Prompt = "  " }));
            ai.Cancel();
        }
    }

    // Commands, memories and history.

    [Fact]
    public void CustomCommandsAreSavedExportedDeletedAndImported()
    {
        using var scratch = new Scratch("ai-commands");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (ai, _, lines) = Controller(new CoreAi(client));
            var builtins = ai.Commands();
            Assert.Equal(9, builtins.Count);
            Assert.All(builtins, c => Assert.True(c.IsBuiltin));
            foreach (var name in new[] { "ai_improve_writing", "ai_summarize", "ai_explain", "ai_find_bugs", "ai_quick_fix" })
            {
                Assert.Contains(builtins, c => c.Id == AiValues.BuiltinCommandFor(name));
            }

            Assert.Null(ai.SaveCommand(new AiCommand { Title = "Haiku", Prompt = " " }));
            Assert.Equal("A command needs a title and a prompt", lines[^1]);
            var saved = ai.SaveCommand(new AiCommand { Title = "Haiku", Prompt = "Write a haiku about {selection}", Temperature = "0.9" })!;
            Assert.False(saved.IsBuiltin);
            Assert.Equal("0.9", saved.Temperature);
            Assert.Contains(ai.Commands(), c => c.Id == saved.Id);

            var export = ai.ExportCommands()!;
            Assert.Contains("Haiku", export, StringComparison.Ordinal);
            Assert.DoesNotContain("builtin.", export, StringComparison.Ordinal);

            Assert.False(ai.DeleteCommand("builtin.summarize"));
            Assert.True(ai.DeleteCommand(saved.Id));
            Assert.DoesNotContain(ai.Commands(), c => c.Id == saved.Id);

            Assert.Equal(1, ai.ImportCommands(export));
            Assert.Contains(ai.Commands(), c => c.Title == "Haiku" && !c.IsBuiltin);
            Assert.Null(ai.ImportCommands("not json"));
        }
    }

    [Fact]
    public void MemoriesAndTheQuickHistoryAreKeptAndCleared()
    {
        using var scratch = new Scratch("ai-memories");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (ai, _, _) = Controller(new CoreAi(client));
            Assert.Null(ai.AddMemory("  "));
            var tea = ai.AddMemory("I prefer short answers")!;
            _ = ai.AddMemory("I write C# and Rust");
            Assert.Equal(["I write C# and Rust", "I prefer short answers"], ai.Memories().Select(m => m.Content));

            Assert.True(ai.DeleteMemory(tea.Id));
            Assert.Single(ai.Memories());
            Assert.True(ai.ClearMemories());
            Assert.Empty(ai.Memories());

            Assert.Empty(ai.QuickHistory());
            Assert.True(ai.ClearQuickHistory());
            Assert.Empty(ai.QuickHistory());
        }
    }

    [Fact]
    public void ContextTagsAreResolvedFromThePromptAndTheChips()
    {
        using var scratch = new Scratch("ai-context");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            var (ai, _, _) = Controller(new CoreAi(client));
            var resolved = ai.ResolveContext("summarize @notes and @screen", ["@calendar"]);
            Assert.Contains("@notes", resolved.Tags);
            Assert.Contains("@calendar", resolved.Tags);
            Assert.True(resolved.WantsScreen);
            Assert.Contains("@mcp", AiValues.ContextTags);
            Assert.DoesNotContain("@browser", AiValues.ContextTags);
            Assert.Contains("@window", AiValues.ContextTags);
            Assert.Equal(8, AiValues.ContextTags.Count);
        }
    }

    // The stream, Quick Fix and the screenshot, over a scripted core.

    [Fact]
    public void QuickFixPastesOnlyAFinishedAnswer()
    {
        var core = new ScriptedAi { StreamJson = ScriptedAi.Stream(4, "streaming") };
        var (ai, host, lines) = Controller(core);
        host.Selection = "teh quick brwon fox";

        ai.QuickFix();
        Assert.True(ai.IsFixing);
        Assert.Contains("builtin.fix_spelling", core.Sent[^1], StringComparison.Ordinal);
        Assert.Contains("teh quick brwon fox", core.Sent[^1], StringComparison.Ordinal);
        Assert.Empty(host.Pasted);

        core.StreamJson = ScriptedAi.Stream(4, "streaming", "the quick");
        _ = ai.OnCoreChanged();
        Assert.Empty(host.Pasted);

        core.StreamJson = ScriptedAi.Stream(4, "done", "the quick brown fox");
        _ = ai.OnCoreChanged();
        Assert.Equal(["the quick brown fox"], host.Pasted);
        Assert.False(ai.IsFixing);
        Assert.Equal("Fixed text pasted", lines[^1]);
    }

    [Fact]
    public void AFailedOrEmptyQuickFixLeavesTheSelectionAlone()
    {
        var core = new ScriptedAi { StreamJson = ScriptedAi.Stream(7, "streaming") };
        var (ai, host, lines) = Controller(core);

        host.Selection = "  ";
        ai.QuickFix();
        Assert.Equal("Select some text to fix first", lines[^1]);
        Assert.DoesNotContain(core.Sent, s => s.Contains("\"op\":\"ask\"", StringComparison.Ordinal));

        host.Selection = "some txt";
        ai.QuickFix();
        core.StreamJson = ScriptedAi.Stream(7, "error", error: "network error: connection failed");
        _ = ai.OnCoreChanged();
        Assert.Empty(host.Pasted);
        Assert.Equal("network error: connection failed", lines[^1]);

        ai.QuickFix();
        core.StreamJson = ScriptedAi.Stream(7, "streaming");
        ai.Cancel();
        core.StreamJson = ScriptedAi.Stream(7, "done", "late text");
        _ = ai.OnCoreChanged();
        Assert.Empty(host.Pasted);
    }

    [Fact]
    public void WhileStreamingOnlyTheStreamIsReadAndTheSettingsDoNotRedraw()
    {
        var core = new ScriptedAi { StreamJson = ScriptedAi.Stream(2, "streaming") };
        var (ai, _, _) = Controller(core);
        var changed = 0;
        var streamed = 0;
        ai.Changed += () => changed++;
        ai.StreamChanged += () => streamed++;

        _ = ai.Ask(new AiAsk { Prompt = "hello" });
        Assert.Equal(1, streamed);
        for (var i = 1; i <= 3; i++)
        {
            core.StreamJson = ScriptedAi.Stream(2, "streaming", new string('a', i));
            Assert.False(ai.OnCoreChanged());
        }
        Assert.Equal(4, streamed);
        Assert.Equal(0, changed);
        Assert.Equal(3, core.Sent.Count(s => s.Contains("stream_snapshot", StringComparison.Ordinal)));

        // The end reads the whole state once; only a real change there raises Changed.
        core.StreamJson = ScriptedAi.Stream(2, "done", "aaa");
        core.StateJson = """{"enabled":true,"counts":{"quick_history":1},"stream":{"stream_id":2,"status":"done","text":"aaa"}}""";
        Assert.True(ai.OnCoreChanged());
        Assert.Equal(1, changed);
        Assert.False(ai.OnCoreChanged());
        Assert.Equal(1, changed);
    }

    [Fact]
    public void AScreenshotGoesWithTheNextRequestOnly()
    {
        var core = new ScriptedAi { StreamJson = ScriptedAi.Stream(1, "streaming") };
        var (ai, host, lines) = Controller(core);
        host.Screen = new AiImage("iVBORw0KGgo=");
        var attached = false;

        ai.CaptureScreen(ok => attached = ok);
        Assert.True(attached);
        Assert.Equal("Screen attached", lines[^1]);
        _ = ai.Ask(new AiAsk { Prompt = "what is on @screen", ContextTags = ["@screen"] });
        Assert.Contains("\"image_base64\":\"iVBORw0KGgo=\"", core.Sent[^1], StringComparison.Ordinal);
        Assert.Contains("\"image_mime\":\"image/png\"", core.Sent[^1], StringComparison.Ordinal);
        Assert.Null(ai.PendingImage);

        _ = ai.Ask(new AiAsk { Prompt = "and now?" });
        Assert.DoesNotContain("image_base64", core.Sent[^1], StringComparison.Ordinal);

        host.Screen = null;
        ai.CaptureScreen(ok => attached = ok);
        Assert.False(attached);
        Assert.Equal("The screen could not be captured", lines[^1]);
    }

    [Fact]
    public void AnAiThatIsOffOrAnEmptyPromptAsksNothing()
    {
        var core = new ScriptedAi { StateJson = """{"enabled":false}""" };
        var (ai, _, lines) = Controller(core);

        Assert.Null(ai.Ask(new AiAsk { Prompt = "hello" }));
        Assert.Equal("Flash AI is off. Turn it on in Settings › AI.", lines[^1]);
        Assert.Null(ai.SendChat("", new AiAsk { Prompt = "hello" }));

        core.StateJson = """{"enabled":true}""";
        _ = ai.Refresh();
        Assert.Null(ai.Ask(new AiAsk { Prompt = "   " }));
        Assert.Equal("Type a question first", lines[^1]);
        Assert.Empty(core.Sent);
    }

    [Fact]
    public void ARefusedCommandShowsTheCoresLine()
    {
        var core = new ScriptedAi { Answer = _ => throw new FlashException(FlashErrorKind.NotFound, "ai chat not found", "") };
        var (ai, _, lines) = Controller(core);

        Assert.Null(ai.RenameChat("chat-1", "New name"));
        Assert.Equal("ai chat not found", lines[^1]);
        Assert.Empty(ai.Chats());
    }

    [Fact]
    public void ACommandRunsOverTheSelectionInFront()
    {
        var core = new ScriptedAi { StreamJson = ScriptedAi.Stream(3, "streaming") };
        var (ai, host, _) = Controller(core);
        host.Selection = "fn main() {}";
        AiStream? started = null;

        ai.RunCommand(AiValues.BuiltinCommandFor("ai_find_bugs")!, s => started = s);

        Assert.Equal(3ul, started!.StreamId);
        Assert.Contains("\"command_id\":\"builtin.find_bugs\"", core.Sent[^1], StringComparison.Ordinal);
        Assert.Contains("\"selection\":\"fn main() {}\"", core.Sent[^1], StringComparison.Ordinal);
        Assert.Null(AiValues.BuiltinCommandFor("ai_chat"));
    }

    [Fact]
    public async Task LocalModelsAreProbedOffTheCallersThread()
    {
        var probedOn = -1;
        var core = new ScriptedAi
        {
            Answer = json => json.Contains("discover_local_models", StringComparison.Ordinal) && (probedOn = Environment.CurrentManagedThreadId) > 0
                ? """{"reachable":["ollama"],"models":[{"id":"phi4","name":"phi4","provider":"ollama","local_discovered":true},{"id":"gpt-4o","name":"GPT-4o","provider":"open_ai"}]}"""
                : null,
        };
        var (ai, _, lines) = Controller(core);
        // The caller is a dedicated thread, as the app's UI thread is: a pool thread would take back the work
        // item it queued from its own local queue once it awaits, and the probe would run on the caller's id.
        var callers = -1;
        AiDiscovery? discovered = null;
        var caller = new Thread(() =>
        {
            callers = Environment.CurrentManagedThreadId;
            discovered = ai.DiscoverLocalModelsAsync().GetAwaiter().GetResult();
        });
        caller.Start();
        caller.Join();
        var found = discovered!;

        Assert.Equal(["ollama"], found.Reachable);
        Assert.Equal(1, found.LocalCount);
        Assert.Equal("open_ai", found.Models[1].Provider);
        Assert.Equal("openai", found.Models[1].ProviderId);
        Assert.Equal("Found 1 local model", lines[^1]);
        // The core probes the servers inside the call, so it never runs on the caller's (UI) thread.
        Assert.NotEqual(callers, probedOn);

        core.Answer = json => json.Contains("discover_local_models", StringComparison.Ordinal) ? """{"reachable":[],"models":[]}""" : null;
        _ = await ai.DiscoverLocalModelsAsync("lmstudio");
        Assert.Contains("\"provider\":\"lmstudio\"", core.Sent[^1], StringComparison.Ordinal);
        Assert.Equal("No local model server answered", lines[^1]);
    }

    [Fact]
    public void TheQuickHistoryIsReadNewestFirst()
    {
        var core = new ScriptedAi
        {
            Answer = json => json.Contains("quick_history_list", StringComparison.Ordinal)
                ? """{"history":[{"id":"q2","prompt":"second","response":"**two**","provider":"ollama","model":"llama3.2","created_at":2},{"id":"q1","prompt":"first","response":"one","provider":"ollama","model":"llama3.2","created_at":1}]}"""
                : null,
        };
        var (ai, _, _) = Controller(core);

        var history = ai.QuickHistory();

        Assert.Equal(["second", "first"], history.Select(h => h.Prompt));
        Assert.Equal("**two**", history[0].Response);
        Assert.Equal("llama3.2", history[0].Model);
    }

    // Dictate to AI.

    [Fact]
    public void ADictationForTheAiGoesToTheOpenWindowElseItIsAsked()
    {
        var core = new ScriptedAi { StreamJson = ScriptedAi.Stream(5, "streaming") };
        var (ai, _, _) = Controller(core);

        ai.DictationArrived("  what time is it in Tokyo  ");
        Assert.Contains("\"prompt\":\"what time is it in Tokyo\"", core.Sent[^1], StringComparison.Ordinal);

        var heard = new List<string>();
        ai.Dictated += heard.Add;
        var sent = core.Sent.Count;
        ai.DictationArrived("summarize my notes");
        Assert.Equal(["summarize my notes"], heard);
        Assert.Equal(sent, core.Sent.Count);
    }

    [Fact]
    public async Task DictateToAiHandsTheTranscriptToTheAi()
    {
        var engine = new FakeEngine { Transcript = "explain closures" };
        var surface = new FakeSurface();
        var toAi = new List<string>();
        var lines = new List<string>();
        var controller = new DictationController(engine, new MediaOutputDucker(new FakeOutput()), surface,
            _ => """{"text":"explain closures","style":"raw"}""", (_, _) => "", () => null, () => new DictationSettings(), lines.Add,
            aiSink: toAi.Add);

        Assert.True(await controller.StartAsync(DictationTarget.Ai));
        Assert.Equal("Dictating to AI…", lines[0]);
        await controller.StopAsync();

        Assert.Equal(["explain closures"], toAi);
        Assert.Empty(surface.Inserted);
        Assert.Contains("Dictation sent to AI", lines);
    }

    // The Tab opt-in.

    private static SurfaceKeyState Keys(bool quickAiTab, bool shift = false) => new(shift, false, false, false, false, quickAiTab);

    [Fact]
    public void TabOnATypedRootQueryAsksTheAiOnlyWhenOptedIn()
    {
        var session = new SearchSession(new FakeCore(), new FakeTimers(), _ => { });
        session.TextChanged("what is a monad");

        Assert.Equal(SurfaceKeyAction.OpenQuickAi, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(quickAiTab: true), session));
        Assert.Equal(SurfaceKeyAction.OpenClipboard, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(quickAiTab: false), session));
        Assert.Equal(SurfaceKeyAction.OpenClipboard, SurfaceKeys.Decide(SurfaceKeyName.Tab, new SurfaceKeyState(false, false, false, false, false), session));
        // A modifier still swallows Tab, opted in or not.
        Assert.Equal(SurfaceKeyAction.Swallow, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(quickAiTab: true, shift: true), session));
    }

    [Theory]
    [InlineData("")]
    [InlineData("   ")]
    public void TabOnAnEmptyRootQueryOpensTheClipboardEvenWhenOptedIn(string text)
    {
        var session = new SearchSession(new FakeCore(), new FakeTimers(), _ => { });
        session.TextChanged(text);

        Assert.Equal(SurfaceKeyAction.OpenClipboard, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(quickAiTab: true), session));
    }

    // The row symbols.

    public static TheoryData<string> AiIconKeys => new(
        "ai.quick", "ai.chat", "ai.commands", "ai.quick_fix", "ai.models", "ai.dictate", "ai.improve_writing", "ai.summarize", "ai.explain", "ai.find_bugs",
        "ai.translate", "ai.professional_tone", "ai.friendly_tone", "ai.make_concise", "ai.selection_palette");

    [Theory]
    [MemberData(nameof(AiIconKeys))]
    public void EveryAiCommandHasItsOwnSymbol(string key)
    {
        Assert.True(RowGlyphs.ByIconKey.TryGetValue(key, out var symbol), $"{key} is not mapped");
        Assert.NotEqual(RowGlyphs.CommandFallback, symbol);
        Assert.Contains(symbol, RowGlyphs.AllNames);
        Assert.Equal(symbol, RowGlyphs.For(RecordKinds.Command, key));
    }

    [Fact]
    public void LocalCliProvidersAreExposedAndSeparatedFromCloudApiKeyProviders()
    {
        using var scratch = new Scratch("ai-cli-providers");
        var (core, client) = RealCore(scratch);
        using (core)
        {
            using var page = new AiPageModel(client);
            page.Reload();

            Assert.Equal("claude_cli", AiValues.ProviderId("claude_cli"));
            Assert.Equal("codex_cli", AiValues.ProviderId("codex_cli"));
            Assert.Equal("agy_cli", AiValues.ProviderId("agy_cli"));
            Assert.Equal("openai", AiValues.ProviderId("open_ai"));
            Assert.Equal("lmstudio", AiValues.ProviderId("lm_studio"));

            var cliIds = page.CliProviders.Select(p => p.Id).ToHashSet(StringComparer.Ordinal);
            Assert.Contains("claude_cli", cliIds);
            Assert.Contains("codex_cli", cliIds);
            Assert.Contains("agy_cli", cliIds);
            Assert.All(page.CloudProviders, p => Assert.False(p.IsCli));
            Assert.All(page.LocalProviders, p => Assert.False(p.IsCli));

            Assert.True(page.SelectCliProvider("claude_cli"));
            Assert.Equal("claude_cli", page.State.DefaultProvider);
            Assert.NotEmpty(page.DefaultProviderModels);

            var blocks = Flash.Kit.Notes.NotesText.Blocks("```rust\nfn main() {}\n```");
            var code = Assert.Single(blocks);
            Assert.Equal(Flash.Kit.Notes.MarkdownBlockKind.Code, code.Kind);
            Assert.Equal("rust", code.Language);
            Assert.Equal("fn main() {}", code.Text);
        }
    }

    [Fact]
    public void TheCoreListsEveryAiCommandWithThoseIcons()
    {
        using var scratch = new Scratch("ai-icons");
        var (core, _) = RealCore(scratch);
        using (core)
        {
            var keys = core.CommandList().Select(c => c.IconKey).Where(k => k.StartsWith("ai.", StringComparison.Ordinal)).Order().ToList();
            Assert.Equal(AiIconKeys.Select(r => (string)r.Data).Order(), keys);
        }
    }

    // The settings page.

    [Fact]
    public void ThePageWritesTheSettingsAndChecksThemFirst()
    {
        using var scratch = new Scratch("ai-page");
        var (core, client) = RealCore(scratch);
        using (core)
        using (var page = new AiPageModel(client))
        {
            page.Reload();
            Assert.Equal(["ai", "ai_routing", "text"], AiPageModel.Sections);
            Assert.Equal(9, page.BuiltinCommands.Count);
            Assert.Equal(3, page.LocalProviders.Count);
            Assert.NotEmpty(page.CloudProviders);

            page.SetQuickAiTab(true);
            Assert.True(page.State.QuickAiTab);
            Assert.Equal("true", client.GetSetting("ai.quick_ai_tab"));

            Assert.False(page.SetTemperature("hot"));
            Assert.NotNull(page.ErrorOf("temperature"));
            Assert.False(page.SetTemperature("2.5"));
            Assert.True(page.SetTemperature("1,2"));
            Assert.Null(page.ErrorOf("temperature"));
            Assert.Equal("1.2", page.State.Temperature);

            // A provider whose models do not include the default model brings its own first model.
            Assert.True(page.SetDefaultProvider("lmstudio"));
            Assert.Equal("lmstudio", page.State.DefaultProvider);
            Assert.Contains(page.DefaultProviderModels, m => m.Id == page.State.DefaultModel);
            Assert.False(page.SetDefaultProvider("nobody"));
            Assert.NotNull(page.ErrorOf("provider"));
            Assert.True(page.SetDefaultModel("my-model:7b"));
            Assert.Equal("my-model:7b", page.State.DefaultModel);

            Assert.False(page.SetLocalUrl("ollama", "http://example.com:11434"));
            Assert.NotNull(page.ErrorOf("url.ollama"));
            Assert.True(page.SetLocalUrl("ollama", "http://127.0.0.1:11500/"));
            Assert.Equal("http://127.0.0.1:11500", page.State.ProviderOf("ollama")!.BaseUrl);

            page.SetReasoningEffort("high");
            Assert.Equal("high", page.State.ReasoningEffort);
            Assert.True(page.SetProfile("I am a backend developer.\nI like short answers."));
            Assert.Equal("I am a backend developer.\nI like short answers.", page.State.Profile);
            page.SetMemoryEnabled(true);
            Assert.True(page.State.MemoryEnabled);
            Assert.True(page.SetSystemPrompt("Answer in English."));
            Assert.Equal("Answer in English.", page.State.SystemPrompt);
            page.SetEnabled(false);
            Assert.False(page.State.Enabled);
        }
    }

    [Fact]
    public void ThePageKeepsKeysCommandsAndMemories()
    {
        using var scratch = new Scratch("ai-page-lists");
        var (core, client) = RealCore(scratch);
        using (core)
        using (var page = new AiPageModel(client))
        {
            page.Reload();
            var cloud = page.CloudProviders[0].Id;
            Assert.True(page.SaveApiKey(cloud, SecretKey));
            Assert.True(page.State.ProviderOf(cloud)!.HasKey);
            Assert.DoesNotContain(SecretKey, client.AiStateJson(), StringComparison.Ordinal);
            Assert.True(page.DeleteApiKey(cloud));
            Assert.False(page.State.ProviderOf(cloud)!.HasKey);

            Assert.False(page.SaveCommand("", "Shout", "Say {selection} loudly", temperature: "warm"));
            Assert.NotNull(page.ErrorOf("commands"));
            Assert.True(page.SaveCommand("", "Shout", "Say {selection} loudly", temperature: "1"));
            var shout = Assert.Single(page.CustomCommands);
            Assert.Equal("1.0", shout.Temperature);
            Assert.False(page.DeleteCommand("builtin.summarize"));
            var export = page.ExportCommands()!;
            Assert.True(page.DeleteCommand(shout.Id));
            Assert.Empty(page.CustomCommands);
            Assert.Equal(1, page.ImportCommands(export));
            Assert.Single(page.CustomCommands);
            Assert.Null(page.ImportCommands("{"));
            Assert.NotNull(page.ErrorOf("transfer"));

            Assert.True(page.AddMemory("Uses Windows 11"));
            Assert.Single(page.Memories);
            Assert.True(page.DeleteMemory(page.Memories[0].Id));
            Assert.True(page.AddMemory("Likes tea"));
            Assert.True(page.ClearMemories());
            Assert.Empty(page.Memories);
        }
    }

    [Fact]
    public void ThePageReloadsOnAChangeMadeElsewhereButNotOnAStreamTick()
    {
        using var scratch = new Scratch("ai-page-live");
        var (core, client) = RealCore(scratch);
        using (core)
        using (var page = new AiPageModel(client))
        {
            page.Reload();
            var redraws = 0;
            page.Changed += () => redraws++;
            Assert.False(page.OnAiChanged());
            Assert.Equal(0, redraws);

            var (other, _, _) = Controller(new CoreAi(client));
            _ = other.AddMemory("Changed in another window");
            Assert.True(page.OnAiChanged());
            Assert.Single(page.Memories);
            Assert.True(redraws > 0);

            client.SetSetting("ai.quick_ai_tab", "true");
            Assert.True(page.OnAiChanged());
            Assert.True(page.State.QuickAiTab);
        }
    }

    [Theory]
    [InlineData("0.7", "0.7")]
    [InlineData(" 1 ", "1.0")]
    [InlineData("0,25", "0.25")]
    [InlineData("2", "2.0")]
    [InlineData("-0.1", null)]
    [InlineData("2.01", null)]
    [InlineData("NaN", null)]
    [InlineData("", null)]
    public void ATemperatureIsReadInvariantly(string typed, string? expected) => Assert.Equal(expected, AiValues.Temperature(typed));

    [Theory]
    [InlineData("http://127.0.0.1:11434", true)]
    [InlineData("http://localhost:1234", true)]
    [InlineData("https://[::1]:8080", true)]
    [InlineData("http://192.168.1.20:11434", false)]
    [InlineData("ftp://127.0.0.1", false)]
    [InlineData("127.0.0.1:11434", false)]
    public void OnlyALoopbackAddressIsALocalServer(string url, bool loopback) => Assert.Equal(loopback, AiValues.IsLoopbackUrl(url));

    [Theory]
    [InlineData("what is on @screen", true)]
    [InlineData("@SCREEN please", true)]
    [InlineData("look (@screen)", true)]
    [InlineData("an @screenshot", false)]
    [InlineData("mail@screen.com", false)]
    [InlineData("@screen_2", false)]
    [InlineData("no tag", false)]
    public void AMentionIsReadAsTheCoreReadsIt(string prompt, bool mentioned) => Assert.Equal(mentioned, AiValues.Mentions(prompt, "@screen"));

    [Fact]
    public void AScreenIsCapturedOnlyWhenAskedForAndNotYetAttached()
    {
        var (ai, host, _) = Controller(new ScriptedAi());
        Assert.False(ai.NeedsScreen("hello", []));
        Assert.True(ai.NeedsScreen("what is on @screen", []));
        Assert.True(ai.NeedsScreen("hello", ["@screen"]));
        host.Screen = new AiImage("iVBORw0KGgo=");
        ai.CaptureScreen(_ => { });
        Assert.False(ai.NeedsScreen("what is on @screen", ["@screen"]));
    }

    [Theory]
    [InlineData(1280, 800, 1280, 800)]
    [InlineData(1568, 1000, 1568, 1000)]
    [InlineData(3840, 2160, 1568, 882)]
    [InlineData(2160, 3840, 882, 1568)]
    [InlineData(10000, 1, 1568, 1)]
    public void AScreenshotIsSentNoLargerThanTheModelsUse(int width, int height, int fitWidth, int fitHeight) =>
        Assert.Equal((fitWidth, fitHeight), AiValues.FitScreen(width, height));
}

using System.Globalization;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class KeyVisualizerShieldTests
{
    [Theory]
    [InlineData("Amazon Sign-In")]
    [InlineData("Facebook – log in or sign up")]
    [InlineData("Log-in | Example")]
    [InlineData("SIGN  IN")]
    [InlineData("Giriş yap - e-Devlet Kapısı")]
    [InlineData("GİRİŞ YAP")]
    [InlineData("Giris Yap")]
    [InlineData("Oturum aç")]
    [InlineData("OTURUM AÇ")]
    [InlineData("Şifre")]
    [InlineData("ŞİFREMİ UNUTTUM")]
    [InlineData("Parola değiştir")]
    [InlineData("Anmelden - Konto")]
    [InlineData("Kennwort ändern")]
    [InlineData("Connexion")]
    [InlineData("Mot de passe oublié")]
    [InlineData("Iniciar sesión")]
    [InlineData("Contraseña")]
    [InlineData("1Password - Vault")]
    public void SignInAndPasswordTitlesAreSensitiveInEveryLanguage(string title) =>
        Assert.True(KeyVisualizerModel.IsSensitiveWindowTitle(title));

    [Theory]
    [InlineData("Visual Studio Code - README.md")]
    [InlineData("Notepad")]
    [InlineData("Hava durumu")]
    [InlineData("")]
    [InlineData(null)]
    public void OrdinaryTitlesAreNotSensitive(string? title) =>
        Assert.False(KeyVisualizerModel.IsSensitiveWindowTitle(title));

    [Fact]
    public void TitlesFoldTheSameUnderTheTurkishCulture()
    {
        var before = CultureInfo.CurrentCulture;
        try
        {
            CultureInfo.CurrentCulture = new CultureInfo("tr-TR");
            Assert.True(KeyVisualizerModel.IsSensitiveWindowTitle("LOGIN PAGE"));
            Assert.True(KeyVisualizerModel.IsSensitiveWindowTitle("SIGN-IN"));
            Assert.Equal("sign in", SensitiveTitles.Fold("SIGN-IN"));
        }
        finally
        {
            CultureInfo.CurrentCulture = before;
        }
    }

    [Fact]
    public void FoldJoinsSeparatorRunsIntoOneSpace() =>
        Assert.Equal("log in sign up", SensitiveTitles.Fold("  Log--in – Sign_up!  "));

    [Fact]
    public void ShieldIsProtectedUntilTheProbeAnswers()
    {
        var guard = new KeyVisualizerFocusGuard();
        Assert.True(guard.IsProtected);

        var probe = new HeldProbe();
        guard.Start(probe);
        Assert.True(guard.IsProtected);
        Assert.Equal(1, probe.Asked);

        probe.Answer(isPassword: false, title: "Notepad");
        Assert.False(guard.IsProtected);
    }

    [Theory]
    [InlineData(true, "Notepad")]
    [InlineData(null, "Notepad")]
    [InlineData(false, "Amazon Sign-In")]
    [InlineData(false, "Oturum aç")]
    public void PasswordFieldsUnknownAnswersAndSensitiveTitlesStayProtected(bool? isPassword, string title)
    {
        var guard = new KeyVisualizerFocusGuard();
        var probe = new HeldProbe();
        guard.Start(probe);
        probe.Answer(isPassword, title);
        Assert.True(guard.IsProtected);
    }

    [Fact]
    public void ProbeThatCannotAskLeavesTheShieldUp()
    {
        var guard = new KeyVisualizerFocusGuard();
        guard.Start(new RefusingProbe());
        Assert.True(guard.IsProtected);
        guard.FocusChanged();
        Assert.True(guard.IsProtected);
    }

    [Fact]
    public void AnswerForAnOldFocusIsDroppedAndTheNewFocusIsAsked()
    {
        var guard = new KeyVisualizerFocusGuard();
        var probe = new HeldProbe();
        guard.Start(probe);

        // The user tabs into the password field before the first answer arrives.
        guard.FocusChanged();
        Assert.Equal(1, probe.Asked);

        probe.Answer(isPassword: false, title: "Example");
        Assert.True(guard.IsProtected);
        Assert.Equal(2, probe.Asked);

        probe.Answer(isPassword: true, title: "Example");
        Assert.True(guard.IsProtected);

        guard.FocusChanged();
        probe.Answer(isPassword: false, title: "Example");
        Assert.False(guard.IsProtected);
    }

    [Fact]
    public void FocusChangeRaisesTheShieldAtOnce()
    {
        var guard = new KeyVisualizerFocusGuard();
        var probe = new HeldProbe();
        guard.Start(probe);
        probe.Answer(isPassword: false, title: "Notepad");
        Assert.False(guard.IsProtected);

        guard.FocusChanged();
        Assert.True(guard.IsProtected);
    }

    [Fact]
    public void StoppedShieldDropsLateAnswersAndAsksNoMore()
    {
        var guard = new KeyVisualizerFocusGuard();
        var probe = new HeldProbe();
        guard.Start(probe);
        guard.Stop();

        probe.Answer(isPassword: false, title: "Notepad");
        Assert.True(guard.IsProtected);
        Assert.Equal(1, probe.Asked);

        guard.FocusChanged();
        Assert.Equal(1, probe.Asked);
    }

    [Fact]
    public void ProtectedKeysShowOnlyTheBadge()
    {
        var model = new KeyVisualizerModel();
        Assert.True(model.Enable(new NullDriver()));
        _ = model.ToggleMode();
        var bareP = KeyVisualizerKeys.Decode('P', HeldModifiers.None)!.Value;

        Assert.True(model.RecordKey(bareP, isProtected: true, nowMs: 1_000));
        Assert.Empty(model.Capsules);
        Assert.True(model.IsProtectedActive);
    }

    [Fact]
    public void AltGrIsTextNotAShortcut()
    {
        var altGrQ = KeyVisualizerKeys.Decode('Q', HeldModifiers.LeftCtrl | HeldModifiers.RightAlt)!.Value;
        Assert.True(altGrQ.AltGr);
        Assert.False(altGrQ.Ctrl);
        Assert.False(altGrQ.Alt);

        var model = new KeyVisualizerModel();
        Assert.True(model.Enable(new NullDriver()));
        Assert.Equal(KeyVisualizerMode.ShortcutsOnly, model.Mode);
        Assert.False(model.RecordKey(altGrQ, isProtected: false, nowMs: 1_000));
        Assert.False(model.RecordKey(KeyVisualizerKeys.Decode('3', HeldModifiers.LeftCtrl | HeldModifiers.RightAlt)!.Value, isProtected: false, nowMs: 1_100));
        Assert.Empty(model.Capsules);

        _ = model.ToggleMode();
        Assert.True(model.RecordKey(altGrQ, isProtected: false, nowMs: 1_200));
        Assert.Equal("AltGr+Q", model.Capsules[0].FormatDisplay());
    }

    [Fact]
    public void LeftCtrlAltAndRightAltAloneStayShortcuts()
    {
        var model = new KeyVisualizerModel();
        Assert.True(model.Enable(new NullDriver()));

        var ctrlAltQ = KeyVisualizerKeys.Decode('Q', HeldModifiers.LeftCtrl | HeldModifiers.LeftAlt)!.Value;
        Assert.False(ctrlAltQ.AltGr);
        Assert.True(model.RecordKey(ctrlAltQ, isProtected: false, nowMs: 1_000));
        Assert.Equal("Ctrl+Alt+Q", model.Capsules[^1].FormatDisplay());

        var rightAltF = KeyVisualizerKeys.Decode('F', HeldModifiers.RightAlt)!.Value;
        Assert.True(model.RecordKey(rightAltF, isProtected: false, nowMs: 1_100));
        Assert.Equal("Alt+F", model.Capsules[^1].FormatDisplay());

        var rightCtrlC = KeyVisualizerKeys.Decode('C', HeldModifiers.RightCtrl)!.Value;
        Assert.True(model.RecordKey(rightCtrlC, isProtected: false, nowMs: 1_200));
        Assert.Equal("Ctrl+C", model.Capsules[^1].FormatDisplay());
    }

    [Fact]
    public void ModifierPressedAloneIsIgnored()
    {
        Assert.Null(KeyVisualizerKeys.Decode(0xA2, HeldModifiers.None));
        Assert.Null(KeyVisualizerKeys.Decode(0xA5, HeldModifiers.LeftCtrl));
    }

    [Theory]
    [InlineData(HeldModifiers.None, false)]
    [InlineData(HeldModifiers.LeftCtrl | HeldModifiers.RightAlt | HeldModifiers.Shift | HeldModifiers.Win, true)]
    [InlineData(HeldModifiers.RightCtrl | HeldModifiers.LeftAlt, false)]
    public void HookMessageCarriesModifiersAndShield(HeldModifiers held, bool isProtected) =>
        Assert.Equal((held, isProtected), KeyVisualizerKeys.Unpack(KeyVisualizerKeys.Pack(held, isProtected)));

    private sealed class HeldProbe : IFocusedFieldProbe
    {
        private readonly Queue<Action<bool?, string?>> _pending = new();

        public int Asked { get; private set; }

        public bool Ask(Action<bool?, string?> answer)
        {
            Asked++;
            _pending.Enqueue(answer);
            return true;
        }

        public void Answer(bool? isPassword, string? title) => _pending.Dequeue()(isPassword, title);
    }

    private sealed class RefusingProbe : IFocusedFieldProbe
    {
        public bool Ask(Action<bool?, string?> answer) => false;
    }

    private sealed class NullDriver : IKeyVisualizerDriver
    {
        public bool StartHook() => true;

        public void RefreshHud()
        {
        }

        public void StopHook()
        {
        }
    }
}

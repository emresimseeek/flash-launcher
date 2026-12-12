using Flash.Kit.HotKey;

namespace Flash.Kit.Tests;

public sealed class HyperKeyMapperTests
{
    [Fact]
    public void DisabledByDefaultPassesThroughEverything()
    {
        var mapper = new HyperKeyMapper();
        Assert.False(mapper.IsEnabled);
        Assert.Equal(HyperKeyOutcome.PassThrough, mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 100).Outcome);
        Assert.Equal(HyperKeyOutcome.PassThrough, mapper.ProcessKey('G', true, 120).Outcome);
        Assert.False(mapper.IsCapsHeld);
    }

    [Fact]
    public void QuickCapsLockTapEmitsNormalCapsLockToggle()
    {
        var mapper = new HyperKeyMapper(tapThresholdMs: 250) { TapAction = HyperTapAction.CapsLock };
        mapper.IsEnabled = true;

        var down = mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 1000);
        Assert.Equal(HyperKeyOutcome.Suppress, down.Outcome);
        Assert.True(mapper.IsCapsHeld);

        var up = mapper.ProcessKey(HyperKeyMapper.VkCapital, false, 1120);
        Assert.Equal(HyperKeyOutcome.EmitCapsLockTap, up.Outcome);
        Assert.False(mapper.IsCapsHeld);
    }

    [Fact]
    public void LongCapsLockHoldWithoutChordSuppressesWithoutToggling()
    {
        var mapper = new HyperKeyMapper(tapThresholdMs: 250);
        mapper.IsEnabled = true;

        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 1000).Outcome);
        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(HyperKeyMapper.VkCapital, false, 1500).Outcome);
        Assert.False(mapper.IsCapsHeld);
    }

    [Fact]
    public void CapsLockHoldPlusAlphanumericTriggersChordAndSuppressesCapsTap()
    {
        var mapper = new HyperKeyMapper(tapThresholdMs: 250);
        mapper.IsEnabled = true;

        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 1000).Outcome);

        var chordDown = mapper.ProcessKey('G', true, 1050);
        Assert.Equal(HyperKeyOutcome.TriggerChord, chordDown.Outcome);
        Assert.Equal('G', chordDown.ChordKey);

        var chordUp = mapper.ProcessKey('G', false, 1090);
        Assert.Equal(HyperKeyOutcome.Suppress, chordUp.Outcome);

        // Even though total hold was < 250ms, a chord was used so Caps Lock must NOT toggle.
        var capsUp = mapper.ProcessKey(HyperKeyMapper.VkCapital, false, 1120);
        Assert.Equal(HyperKeyOutcome.Suppress, capsUp.Outcome);
        Assert.False(mapper.IsCapsHeld);
    }

    [Fact]
    public void DisablingMidHoldResetsStateCleanly()
    {
        var mapper = new HyperKeyMapper();
        mapper.IsEnabled = true;
        mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 1000);
        Assert.True(mapper.IsCapsHeld);

        mapper.IsEnabled = false;
        Assert.False(mapper.IsCapsHeld);
        Assert.Equal(HyperKeyOutcome.PassThrough, mapper.ProcessKey(HyperKeyMapper.VkCapital, false, 1050).Outcome);
    }
}

using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>Which loads run a second of silence through the recognizer first (<see cref="WarmUp.Worth"/>). What it saves is seen with
/// the model only: scripts/ci/live-host-whisper-check.py --provider cpu.</summary>
public sealed class WarmUpTests
{
    [Theory]
    [InlineData("metal")]
    [InlineData("vulkan")]
    public void On_a_graphics_card_every_model_is_warmed_up(string provider)
    {
        Assert.True(WarmUp.Worth(provider, whisper: true));
        Assert.True(WarmUp.Worth(provider, whisper: false));
    }

    [Fact]
    public void On_the_processor_Whisper_is_loaded_without_it()
        => Assert.False(WarmUp.Worth("cpu", whisper: true));

    [Fact]
    public void On_the_processor_every_other_model_is_warmed_up_as_before()
        => Assert.True(WarmUp.Worth("cpu", whisper: false));
}

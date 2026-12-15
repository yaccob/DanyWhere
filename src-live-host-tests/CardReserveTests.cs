using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>How much of a card's memory a load keeps free beside the model (<see cref="CardReserve.Bytes"/>).</summary>
public sealed class CardReserveTests
{
    private const long MiB = 1024 * 1024;

    [Fact]
    public void A_Vulkan_card_with_memory_of_its_own_keeps_512_MiB_free()
        => Assert.Equal(512 * MiB, CardReserve.Bytes("vulkan", ownMemory: true));

    /// <summary>An integrated GPU shares the system's memory, and llvmpipe computes on the CPU.</summary>
    [Fact]
    public void A_Vulkan_device_without_memory_of_its_own_is_left_to_Sharplight()
        => Assert.Null(CardReserve.Bytes("vulkan", ownMemory: false));

    /// <summary>Metal reports a reserve of its own where it knows better than Sharplight's 1 GiB.</summary>
    [Theory]
    [InlineData("metal")]
    [InlineData("cpu")]
    public void Another_provider_is_left_to_Sharplight(string provider)
    {
        Assert.Null(CardReserve.Bytes(provider, ownMemory: true));
        Assert.Null(CardReserve.Bytes(provider, ownMemory: false));
    }
}

using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>Which of a provider's devices a load may try (<see cref="DeviceChoice.Candidates"/>).</summary>
public sealed class DeviceChoiceTests
{
    /// <summary>A device as a provider lists it; <c>Software</c> is what Sharplight calls the device kind "Cpu".</summary>
    private sealed record Device(string Name, bool Software);

    /// <summary>Mesa's software renderer: the only Vulkan device of a Linux system without a graphics driver.</summary>
    private static readonly Device Llvmpipe = new("llvmpipe (LLVM 20.1.2, 256 bits)", Software: true);

    private static readonly Device Discrete = new("AMD Radeon RX 7600", Software: false);

    private static readonly Device Integrated = new("Intel(R) UHD Graphics 770", Software: false);

    /// <summary>The CPU provider's one device.</summary>
    private static readonly Device Processor = new("X64 CPU", Software: true);

    private static string[] Tried(string wanted, string provider, params Device[] devices)
        => [.. DeviceChoice.Candidates(wanted, provider, devices, device => device.Software).Select(device => device.Name)];

    [Fact]
    public void Auto_leaves_a_system_whose_only_Vulkan_device_is_a_software_renderer_to_the_CPU_provider()
        => Assert.Empty(Tried("auto", "vulkan", Llvmpipe));

    [Fact]
    public void Auto_keeps_the_graphics_cards_in_their_order_and_passes_over_a_software_renderer_among_them()
        => Assert.Equal([Discrete.Name, Integrated.Name], Tried("auto", "vulkan", Discrete, Llvmpipe, Integrated));

    [Fact]
    public void A_GPU_provider_asked_for_by_name_may_use_its_software_renderer()
    {
        Assert.Equal([Llvmpipe.Name], Tried("vulkan", "vulkan", Llvmpipe));
        Assert.Equal([Discrete.Name, Llvmpipe.Name], Tried("vulkan", "vulkan", Discrete, Llvmpipe));
    }

    [Fact]
    public void The_CPU_provider_keeps_its_device_under_auto_and_by_name()
    {
        Assert.Equal([Processor.Name], Tried("auto", "cpu", Processor));
        Assert.Equal([Processor.Name], Tried("cpu", "cpu", Processor));
    }

    [Fact]
    public void A_provider_without_a_device_has_none_to_try()
    {
        Assert.Empty(Tried("auto", "vulkan"));
        Assert.Empty(Tried("metal", "metal"));
    }
}

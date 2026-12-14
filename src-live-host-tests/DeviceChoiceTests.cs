using System.Text.Json;
using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>Which of a provider's devices a load may try (<see cref="DeviceChoice.Candidates"/>).</summary>
public sealed class DeviceChoiceTests
{
    /// <summary>A device as a provider lists it; <c>Software</c> is what Sharplight calls the device kind "Cpu".</summary>
    private sealed record Device(string Name, bool Software, int Index = 0);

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

    // A device the load names by its index in the GPU provider's list ("device"): the choice "Hardware Acceleration" of
    // DanyWhere's Debug page, and its --device-index.

    private static readonly Device First = Integrated with { Index = 0 };

    private static readonly Device Second = Discrete with { Index = 1 };

    private static readonly Device Renderer = Llvmpipe with { Index = 2 };

    private static string[] TriedOn(int? device, string wanted, string provider, params Device[] devices)
        => [.. DeviceChoice.Candidates(wanted, provider, devices, d => d.Software, d => d.Index, device).Select(d => d.Name)];

    [Fact]
    public void A_named_device_is_the_only_one_of_the_GPU_provider_a_load_tries()
    {
        // Discrete before integrated is DevicePreference's order; the named one comes alone, whatever its kind.
        Assert.Equal([First.Name], TriedOn(0, "auto", "vulkan", Second, First));
        Assert.Equal([Second.Name], TriedOn(1, "auto", "vulkan", Second, First));
        Assert.Equal([First.Name], TriedOn(0, "vulkan", "vulkan", Second, First));
    }

    [Fact]
    public void A_named_device_is_tried_even_when_it_is_a_software_renderer()
        => Assert.Equal([Renderer.Name], TriedOn(2, "auto", "vulkan", Second, First, Renderer));

    [Fact]
    public void A_named_device_the_GPU_provider_does_not_list_leaves_it_none_to_try()
        => Assert.Empty(TriedOn(5, "auto", "vulkan", Second, First));

    [Fact]
    public void The_CPU_provider_keeps_its_device_whatever_device_the_load_names()
    {
        // Under "auto" the CPU stands in for a named GPU that fails, as it does for any GPU.
        Assert.Equal([Processor.Name], TriedOn(1, "auto", "cpu", Processor));
        Assert.Equal([Processor.Name], TriedOn(1, "cpu", "cpu", Processor));
    }

    [Fact]
    public void Without_a_named_device_the_choice_is_the_one_before()
    {
        Assert.Equal([Second.Name, First.Name], TriedOn(null, "auto", "vulkan", Second, Renderer, First));
        Assert.Equal([Second.Name, Renderer.Name], TriedOn(null, "vulkan", "vulkan", Second, Renderer));
    }

    private static int? Asked(string load)
    {
        using var request = JsonDocument.Parse(load);
        return DeviceChoice.Asked(request.RootElement);
    }

    [Fact]
    public void A_load_names_a_device_by_its_index_or_none()
    {
        Assert.Equal(1, Asked("""{"model":"m.gguf","provider":"auto","device":1}"""));
        Assert.Null(Asked("""{"model":"m.gguf","provider":"auto"}"""));
        Assert.Null(Asked("""{"model":"m.gguf","provider":"auto","device":null}"""));
    }

    [Fact]
    public void A_device_that_is_no_index_fails_the_load()
    {
        Assert.ThrowsAny<Exception>(() => Asked("""{"model":"m.gguf","device":"vulkan:1"}"""));
        Assert.ThrowsAny<Exception>(() => Asked("""{"model":"m.gguf","device":-1}"""));
    }
}

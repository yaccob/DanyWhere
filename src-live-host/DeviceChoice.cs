namespace DanyWhere.LiveHost;

/// <summary>Which of a provider's devices a load may try.</summary>
internal static class DeviceChoice
{
    /// <summary>
    /// The devices of <paramref name="provider"/> that a load asked for as <paramref name="wanted"/> ("auto" or a provider's name)
    /// may try, in the order given. <paramref name="isSoftware"/> tells a device that computes on the CPU (Sharplight's device
    /// kind "Cpu"): the CPU provider's own device, or a software renderer a GPU provider lists.
    /// <para>
    /// "auto" passes over a GPU provider's software devices. On a system without a graphics driver Vulkan lists llvmpipe, Mesa's
    /// renderer on the CPU, and Sharplight's own CPU provider is far faster than Vulkan on top of it. Measured on GitHub's
    /// runners (4 cores, Nemotron Streaming 3.5, 11 s of speech at a microphone's pace): on llvmpipe of Mesa 25 the first words
    /// came after 3.2 to 6.1 s and the stream ended 4.6 to 5.9 s after its audio, the first load took 49 s; on the CPU provider
    /// 1.4 s, 0.1 s and 0.9 s. On llvmpipe of Mesa 23 the load failed, and the CPU provider that took over in the same process
    /// needed twice the memory and nearly all cores. So "auto" leaves such a system to the CPU provider without trying.
    /// </para>
    /// <para>A provider asked for by name keeps every device: who names Vulkan gets its software renderer too.</para>
    /// </summary>
    public static IReadOnlyList<T> Candidates<T>(string wanted, string provider, IEnumerable<T> devices, Func<T, bool> isSoftware)
        => wanted == "auto" && provider != "cpu" ? [.. devices.Where(device => !isSoftware(device))] : [.. devices];
}

namespace DanyWhere.LiveHost;

/// <summary>How much of a card's memory a load keeps free beside the model (Sharplight's <c>TaskLoadOptions.DeviceReserveBytes</c>).</summary>
internal static class CardReserve
{
    /// <summary>
    /// What a Vulkan card with memory of its own keeps free: 512 MiB. Sharplight asks for 1 GiB where a provider reports no reserve,
    /// and Vulkan reports none, so that a model went to the CPU while the card still had room for it.
    /// <para>
    /// Measured on an NVIDIA RTX PRO 4000 Blackwell under Linux (driver 580.196.07, Sharplight 0.6.0-alpha.1721): Parakeet Ultra
    /// takes 1.1 GiB and went to the card from 2088 MiB of free memory on with 1 GiB, from 1570 MiB on with 512 MiB. Just above
    /// that, 20 runs each of a sentence, 2 minutes and 10 minutes ended with their text, also while another process took every
    /// MiB that was left once the model was loaded. With 256 MiB the same runs ended well too; the larger value leaves room for
    /// what other cards and drivers allocate beyond Sharplight's plan.
    /// </para>
    /// </summary>
    private const long VulkanCardBytes = 512L * 1024 * 1024;

    /// <summary>The reserve in bytes for a load on a device of <paramref name="provider"/>; null leaves it to Sharplight, as on
    /// Metal, which reports a reserve of its own. <paramref name="ownMemory"/>: the device is a card with memory of its own
    /// (Sharplight's device kind "DiscreteGpu"), not an integrated GPU, which shares the system's, nor a software renderer.</summary>
    public static long? Bytes(string provider, bool ownMemory) => provider == "vulkan" && ownMemory ? VulkanCardBytes : null;
}

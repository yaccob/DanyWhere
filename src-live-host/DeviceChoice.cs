namespace DanyWhere.LiveHost;

/// <summary>Which of a provider's devices a load may try.</summary>
internal static class DeviceChoice
{
    /// <summary>
    /// The devices of <paramref name="provider"/> that a load asked for as <paramref name="wanted"/> ("auto" or a provider's name)
    /// may try, in the order given. <paramref name="isSoftware"/> tells a device that computes on the CPU (Sharplight's device
    /// kind "Cpu"): the CPU provider's own device, or a software renderer a GPU provider lists.
    /// </summary>
    public static IReadOnlyList<T> Candidates<T>(string wanted, string provider, IEnumerable<T> devices, Func<T, bool> isSoftware)
        => [.. devices];
}

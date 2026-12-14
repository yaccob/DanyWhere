using System.Text.Json;

namespace DanyWhere.LiveHost;

/// <summary>A device as <c>--info</c> lists it: Sharplight's <c>DeviceInfo</c> without what the app doesn't read.</summary>
/// <param name="Provider">The provider that lists it ("metal", "vulkan", "cpu"), the name a load asks for.</param>
/// <param name="Index">Its position in that provider's list, as the provider lists it.</param>
/// <param name="Name">The name its driver gives it.</param>
/// <param name="Kind">Sharplight's device kind: DiscreteGpu, IntegratedGpu, VirtualGpu, Cpu or Other.</param>
/// <param name="TotalMemory">Its own memory in bytes (the system's memory for a CPU).</param>
internal sealed record ListedDevice(string Provider, int Index, string Name, string Kind, long TotalMemory);

/// <summary>
/// The devices of <c>--info</c> as the app reads them: one object per device, so that the app needs no parser of
/// Sharplight's text for a device (the strings under "providers", which the package checks read, stay as they are).
/// </summary>
internal static class DeviceList
{
    /// <summary>Writes <paramref name="devices"/> as the array "devices" of the object <paramref name="w"/> is in.</summary>
    public static void Write(Utf8JsonWriter w, IEnumerable<ListedDevice> devices)
    {
        w.WriteStartArray("devices");
        foreach (var device in devices)
        {
            w.WriteStartObject();
            w.WriteString("provider", device.Provider);
            w.WriteNumber("index", device.Index);
            w.WriteString("name", device.Name);
            w.WriteString("kind", device.Kind);
            w.WriteNumber("memory_mb", device.TotalMemory / (1024 * 1024));
            w.WriteEndObject();
        }

        w.WriteEndArray();
    }
}

using System.Text;
using System.Text.Json;
using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>The devices of <c>--info</c> as the app reads them (<see cref="DeviceList.Write"/>).</summary>
public sealed class DeviceListTests
{
    private static JsonElement Written(params ListedDevice[] devices)
    {
        using var buffer = new MemoryStream();
        using (var w = new Utf8JsonWriter(buffer))
        {
            w.WriteStartObject();
            DeviceList.Write(w, devices);
            w.WriteEndObject();
        }

        return JsonDocument.Parse(Encoding.UTF8.GetString(buffer.ToArray())).RootElement.GetProperty("devices");
    }

    [Fact]
    public void Each_device_is_an_object_with_its_provider_index_name_kind_and_memory_in_MiB()
    {
        var devices = Written(
            new ListedDevice("metal", 0, "Apple M1 Pro", "IntegratedGpu", 22_906_503_168),
            new ListedDevice("cpu", 0, "Arm64 CPU", "Cpu", 17_179_869_184));

        Assert.Equal(2, devices.GetArrayLength());
        var gpu = devices[0];
        Assert.Equal("metal", gpu.GetProperty("provider").GetString());
        Assert.Equal(0, gpu.GetProperty("index").GetInt32());
        Assert.Equal("Apple M1 Pro", gpu.GetProperty("name").GetString());
        Assert.Equal("IntegratedGpu", gpu.GetProperty("kind").GetString());
        Assert.Equal(21_845, gpu.GetProperty("memory_mb").GetInt64());
        Assert.Equal("cpu", devices[1].GetProperty("provider").GetString());
        Assert.Equal(16_384, devices[1].GetProperty("memory_mb").GetInt64());
    }

    [Fact]
    public void The_devices_keep_the_order_they_are_given_in()
    {
        var devices = Written(
            new ListedDevice("vulkan", 0, "Intel(R) UHD Graphics 770", "IntegratedGpu", 0),
            new ListedDevice("vulkan", 1, "AMD Radeon RX 7600", "DiscreteGpu", 8_589_934_592),
            new ListedDevice("vulkan", 2, "llvmpipe (LLVM 20.1.2, 256 bits)", "VirtualGpu", 0));

        Assert.Equal([0, 1, 2], devices.EnumerateArray().Select(device => device.GetProperty("index").GetInt32()));
        Assert.Equal("DiscreteGpu", devices[1].GetProperty("kind").GetString());
    }

    [Fact]
    public void Without_a_device_the_array_is_there_and_empty()
        => Assert.Equal(0, Written().GetArrayLength());
}

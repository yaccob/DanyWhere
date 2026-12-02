using System.Text;
using System.Text.Json;
using Microsoft.Extensions.DependencyInjection;
using Sharplight.Hosting;
using Sharplight.Llm;
using Sharplight.Models;
using Sharplight.Runtime;
using Sharplight.Storage;
using Sharplight.Tensors;

namespace DanyWhere.LlmHost;

/// <summary>The Sharplight services this helper uses, where they keep their files, and the fit check.</summary>
internal static class Engine
{
    /// <summary>
    /// Points every Sharplight path (configuration, compiled kernels, logs) at one root: <c>SHARPLIGHT_HOME</c>, else a per-user folder
    /// of this helper. Since Sharplight 0.5 the devices hosting opens take the layout registered with <c>AddSharplightStorage</c>
    /// (#644); the variable is still set in this process, and a relocated compilation cache from the environment still dropped,
    /// because code that is given no layout falls back to the process's own (Metal's temporary archive files, the extracted shader
    /// sources), which would otherwise follow the <c>storage.json</c> of an installed Sharplight Studio.
    /// </summary>
    public static StorageLayout UseOwnStorage()
    {
        string? root = Environment.GetEnvironmentVariable(StorageLayout.HomeVariable);
        if (string.IsNullOrWhiteSpace(root))
        {
            root = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "danywhere-llm-host");
        }

        root = Path.GetFullPath(root);
        Directory.CreateDirectory(root);
        Environment.SetEnvironmentVariable(StorageLayout.HomeVariable, root);
        Environment.SetEnvironmentVariable(FileCompilationCache.EnvironmentVariable, null);
        return StorageLayout.Create(StorageMode.Custom, root, StorageEnvironment.Process);
    }

    /// <summary>The GGUF importer, the providers and the task layer; nothing for other model formats, audio or video.</summary>
    public static IServiceCollection AddEngine(this IServiceCollection services, StorageLayout storage)
    {
        services.AddSharplightStorage(storage).AddBuiltinArchitectures().AddGgufImporter().AddSharplightTasks();

        // "auto" places the model on the GPU with the most free memory, else on the CPU. One GPU provider per platform: Metal on
        // macOS (Vulkan there would need MoltenVK and offer the same GPU a second time), Vulkan elsewhere. No CUDA for now.
        if (OperatingSystem.IsMacOS())
        {
            services.AddMetalProvider();
        }
        else
        {
            services.AddVulkanProvider();
        }

        return services.AddCpuProvider();
    }

    /// <summary>
    /// The engine plus hosting with this helper's one model. The server and <c>--prepare</c> both load through it, so that a preparation
    /// compiles exactly the kernels the server needs later: the kernels depend on the device and on every load option.
    /// </summary>
    public static IServiceCollection AddHostedModel(this IServiceCollection services, StorageLayout storage, HostArguments args)
        => services.AddEngine(storage).AddSharplightHosting(hosting => Configure(hosting, args));

    /// <summary>Loads the model now: the server before it listens, <c>--prepare</c> before it unloads again.</summary>
    /// <exception cref="Sharplight.Llm.Serving.Hosting.ModelDoesNotFitException">It does not fit the device's free memory.</exception>
    public static Task LoadModelAsync(IServiceProvider services, HostArguments args, CancellationToken cancellationToken)
        => services.GetRequiredService<IModelHostManager>().LoadAsync(args.ModelName, cancellationToken);

    /// <summary>One chat model, loaded by the caller before the server listens, unloaded after <c>--idle-timeout</c>.</summary>
    private static void Configure(ModelHostingOptions hosting, HostArguments args)
    {
        hosting.LoadStartupModels = false;
        hosting.IdleTimeoutSeconds = args.IdleTimeoutSeconds > 0 ? args.IdleTimeoutSeconds : null;
        hosting.Log = Console.Error.WriteLine;
        hosting.ConfigureLoad = (_, load) => load.Log = Console.Error.WriteLine;
        var defaults = hosting.Defaults;
        defaults.Device = args.Device;
        defaults.ContextLength = args.Context;
        defaults.Slots = args.Slots;
        defaults.KvCacheTokens = args.KvTokens;
        defaults.KvCacheType = args.KvType;
        defaults.CpuOffload = args.CpuOffload;
        hosting.Models.Add(new HostedModelOptions { Name = args.ModelName, Path = args.Model });
    }

    /// <summary>
    /// <c>--plan-fit</c>: estimates the model's footprint from its file (weights, the paged KV cache, activations; nothing goes to a
    /// device) and asks hosting whether it fits the device <c>auto</c> (or <c>--provider</c>) picks, against its free memory now, with
    /// the CPU offload serving would use: the verdict <c>NeedsOffload</c> loads only with it (<c>loads</c>).
    /// </summary>
    public static async Task<int> PlanFitAsync(HostArguments args, StorageLayout storage)
    {
        var services = new ServiceCollection().AddLogging().AddEngine(storage);
        services.AddSharplightHosting(hosting => hosting.Defaults.Device = args.Device);
        await using var provider = services.BuildServiceProvider();

        var options = new LlmLoadOptions
        {
            Devices = [],
            ContextLength = args.Context,
            Sequences = args.Slots,
            KvCacheType = DataType.Get(args.KvType),
        };
        using var model = LlmModel.Load(provider.GetRequiredService<ModelLoader>(), args.Model, options);
        var footprint = model.EstimateFootprint(args.Slots, args.Context, args.KvTokens);
        var report = provider.GetRequiredService<IModelHostManager>().PlanFit(footprint, args.Device, args.CpuOffload);
        var device = report.Devices.FirstOrDefault()?.Device;

        using var buffer = new MemoryStream();
        using (var json = new Utf8JsonWriter(buffer))
        {
            json.WriteStartObject();
            json.WriteString("verdict", report.Verdict.ToString());
            json.WriteString("provider", device?.Id.Split(':')[0] ?? "");
            json.WriteString("device", device?.Name ?? "");
            json.WriteNumber("required_bytes", footprint.Total);
            json.WriteNumber("free_bytes", device?.FreeBytes ?? 0);
            json.WriteBoolean("loads", report.LoadsAsConfigured);
            json.WriteNumber("cpu_share", Math.Round(report.CpuShare, 3));
            json.WriteEndObject();
        }

        Console.Out.WriteLine(Encoding.UTF8.GetString(buffer.ToArray()));
        return 0;
    }
}

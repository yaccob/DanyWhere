using System.Text;
using System.Text.Json;
using Microsoft.Extensions.DependencyInjection;
using Sharplight.Hosting;
using Sharplight.Hosting.Fit;
using Sharplight.Runtime;
using Sharplight.Storage;

namespace DanyWhere.LlmHost;

/// <summary>The Sharplight services this helper uses, where they keep their files, and the fit check.</summary>
internal static class Engine
{
    private const string CompilationCacheVariable = "SHARPLIGHT_COMPILATION_CACHE";

    /// <summary>Rows of one forward pass (see <see cref="Configure"/>).</summary>
    internal const int BatchTokens = 512;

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
        // Sharplight's process override of the kernel store; its name is no longer public since 0.6, where it is read as a feature
        // toggle (code first, else the environment) the first time a kernel is stored, which is after this.
        Environment.SetEnvironmentVariable(CompilationCacheVariable, null);
        return StorageLayout.Create(StorageMode.Custom, root, StorageEnvironment.Process);
    }

    /// <summary>The GGUF importer, the providers and the task layer; nothing for other model formats. Since Sharplight 0.6 the
    /// task layer also registers Sharplight's WAV and video codecs, which this helper never uses.</summary>
    public static IServiceCollection AddEngine(this IServiceCollection services, StorageLayout storage)
    {
        services.AddSharplightStorage(storage).AddSharplightArchitectures().AddGgufImporter().AddSharplightTasks();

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

    /// <summary>
    /// One chat model, loaded by the caller before the server listens, unloaded after <c>--idle-timeout</c>: lazy, so that the hosted
    /// service doesn't load it at its own start (since Sharplight 0.6 every model that is not lazy loads then). <c>auto</c> picks the GPU by
    /// the memory it could give the model once this helper's own models are unloaded (<see cref="FitMemoryMode.Installed"/>), not by
    /// what other programs leave free this moment (#642). That is Sharplight's default; it is set here so that <c>--plan-fit</c>, the
    /// preparation and the server keep choosing the same device should the default change. Whether the model fits is still judged
    /// against the memory free now, in every mode.
    /// <para>
    /// The rows of one forward pass are fixed at <see cref="BatchTokens"/> instead of Sharplight's automatic choice. Since Sharplight
    /// #1153 estimates the activations from the arena it really allocates, the automatic choice takes 2048 rows for Gemma 4 12B on a
    /// 16 GB Mac where it took 512 before. That holds 0.7 GB more GPU memory (the window caches grow from 166 blocks in 2 windows to
    /// 262 in 3) and gains nothing measurable on an M1 Pro: Sharplight's bench read a 2048-token prompt in passes of 2048 rows no
    /// faster per token (125 t/s) than a 512-token prompt in one of 512 (132 t/s), and DanyWhere's longest requests add fewer than 512
    /// new tokens. Every measurement and check of the helper so far ran with 512 rows.
    /// </para>
    /// </summary>
    private static void Configure(SharplightHostingOptions hosting, HostArguments args)
    {
        hosting.FitMemory = FitMemoryMode.Installed;
        hosting.Log = Console.Error.WriteLine;
        hosting.ConfigureLoad = (_, load) => load.Log = Console.Error.WriteLine;
        var defaults = hosting.Defaults;
        defaults.Lazy = true;
        defaults.IdleTimeout = args.IdleTimeoutSeconds > 0 ? TimeSpan.FromSeconds(args.IdleTimeoutSeconds) : null;
        defaults.Device = args.Device;
        defaults.ContextLength = args.Context;
        defaults.BatchTokens = BatchTokens;
        defaults.Slots = args.Slots;
        defaults.KvCacheTokens = args.KvTokens;
        defaults.KvCacheType = args.KvType;
        defaults.CpuOffload = args.CpuOffload;
        hosting.Models.Add(new HostedModelOptions { Name = args.ModelName, Path = args.Model });
    }

    /// <summary>
    /// <c>--plan-fit</c>: asks hosting, configured exactly as the server and <c>--prepare</c> load (<see cref="AddHostedModel"/>), whether
    /// the model fits the device <c>auto</c> (or <c>--provider</c>) picks, with the CPU offload serving would use: the verdict
    /// <c>NeedsOffload</c> loads only with it (<c>loads</c>). The footprint (weights, the paged KV cache, activations) comes from the
    /// file's header (#641); nothing is loaded and nothing goes to a device.
    /// </summary>
    public static async Task<int> PlanFitAsync(HostArguments args, StorageLayout storage)
    {
        await using var provider = new ServiceCollection().AddLogging().AddHostedModel(storage, args).BuildServiceProvider();
        var report = provider.GetRequiredService<IModelHostManager>().PlanFit(new HostedModelOptions { Name = args.ModelName, Path = args.Model });
        var footprint = report.Footprint;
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

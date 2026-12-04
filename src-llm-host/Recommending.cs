using System.Text;
using System.Text.Json;
using Microsoft.Extensions.DependencyInjection;
using Sharplight.Hosting;
using Sharplight.Hosting.Fit;
using Sharplight.Hosting.Recommendation;
using Sharplight.Runtime;
using Sharplight.Storage;

namespace DanyWhere.LlmHost;

/// <summary>
/// <c>--recommend</c>: which of DanyWhere's candidate models fit this computer, as Sharplight's recommendation
/// (<see cref="MachineProfile"/>, <see cref="ModelRecommender"/>) judges it. Nothing is loaded, opened on a device or downloaded: the
/// devices are listed, their free memory read the way hosting reads it for a device not yet opened, and the free disk space measured
/// at the models folder.
/// <para>
/// Every candidate is judged on its own (<see cref="ModelRecommender.Recommend"/> with that one candidate), so Sharplight's ranking of
/// families (<see cref="RecommendationRole.Prefer"/>, which picks the largest model that fits) plays no part: which model to suggest
/// among those that fit is DanyWhere's choice, by its own measurements.
/// </para>
/// </summary>
internal static class Recommending
{
    /// <summary>The kind every candidate is: a chat model.</summary>
    private const string Kind = "text-generation";

    /// <summary>One role, a chat model that keeps a KV cache: a memory figure without the context gets room for it.</summary>
    private static readonly RecommendationRole Chat = new() { Name = "chat", Kind = Kind, ContextHeadroom = true };

    /// <summary>
    /// Sharplight's defaults (90 % of the GPU memory, on the CPU 40 % of the system memory up to 3 GiB, 2 GiB of disk kept free), except
    /// the download limit: DanyWhere offers only models it measured, so their size is DanyWhere's decision.
    /// </summary>
    private static readonly RecommendationPreferences Preferences = new() { Roles = [Chat], MaxDownloadMiB = 0 };

    public static async Task<int> RunAsync(HostArguments args, StorageLayout storage, string sharplight)
    {
        IReadOnlyList<ModelCandidate> candidates;
        try
        {
            candidates = ParseCandidates(args.Candidates ?? await Console.In.ReadToEndAsync());
        }
        catch (Exception error) when (error is JsonException or FormatException)
        {
            Console.Error.WriteLine($"danywhere-llm-host: invalid candidates: {error.Message}");
            return 2;
        }

        // The engine's providers (Metal on macOS, Vulkan elsewhere, the CPU) as hosting lists them; no model is registered.
        await using var provider = new ServiceCollection()
            .AddLogging()
            .AddEngine(storage)
            .AddSharplightHosting(hosting =>
            {
                hosting.FitMemory = FitMemoryMode.Installed;
                hosting.Log = Console.Error.WriteLine;
            })
            .BuildServiceProvider();
        var devices = provider.GetRequiredService<IModelHostManager>().Devices.Devices
            .Where(device => Considered(device, args.Device))
            .ToList();
        var memory = devices.ToDictionary(device => device.Id, LiveMemory, StringComparer.Ordinal);
        string folder = Path.GetFullPath(args.ModelsDir);
        var machine = MachineProfile.Describe(
            [.. devices.Select(MachineDevice.From)],
            [.. memory.Values.Select(live => live.Memory)],
            MachineProfile.FreeDiskSpace(folder));

        var recommender = new ModelRecommender(Preferences);
        // Without candidates the recommender still sizes the budget and says whether only the CPU counts.
        var whole = recommender.Recommend([], machine);
        var judged = candidates.Select(candidate => Judge(recommender, candidate, machine)).ToList();

        using var buffer = new MemoryStream();
        using (var json = new Utf8JsonWriter(buffer))
        {
            json.WriteStartObject();
            json.WriteString("sharplight", sharplight);
            json.WriteString("models_dir", folder);
            json.WriteStartObject("machine");
            if (machine.HasGpu)
            {
                json.WriteStartObject("gpu");
                json.WriteString("id", machine.GpuDeviceId ?? "");
                json.WriteString("name", machine.GpuName ?? "");
                json.WriteNumber("total_bytes", machine.GpuMemoryBytes);
                json.WriteNumber("usable_bytes", machine.GpuUsableBytes > 0 ? Math.Min(machine.GpuUsableBytes, machine.GpuMemoryBytes) : machine.GpuMemoryBytes);
                json.WriteNumber("free_bytes", machine.GpuAvailableBytes);
                NumberOrNull(json, "free_now_bytes", machine.GpuDeviceId is { } id && memory.TryGetValue(id, out var live) ? live.FreeNow : null);
                json.WriteBoolean("unified", machine.GpuIsUnified);
                json.WriteEndObject();
            }
            else
            {
                json.WriteNull("gpu");
            }

            json.WriteNumber("gpu_count", machine.GpuCount);
            json.WriteNumber("system_memory_bytes", machine.SystemMemoryBytes);
            NumberOrNull(json, "system_free_bytes", machine.SystemFreeBytes);
            NumberOrNull(json, "disk_free_bytes", machine.FreeDiskBytes);
            json.WriteNumber("disk_reserve_bytes", Preferences.DiskReserveMiB << 20);
            json.WriteNumber("memory_budget_bytes", whole.MemoryBudgetBytes);
            json.WriteBoolean("cpu_only", whole.CpuOnly);
            json.WriteEndObject();
            json.WriteStartArray("candidates");
            foreach (var judgement in judged)
            {
                json.WriteStartObject();
                json.WriteString("id", judgement.Candidate.Id);
                json.WriteBoolean("fits", judgement.Fits);
                json.WriteString("device", judgement.Device);
                if (judgement.Reason is { } reason)
                {
                    json.WriteString("reason", reason);
                }
                else
                {
                    json.WriteNull("reason");
                }

                json.WriteNumber("need_bytes", judgement.NeedBytes);
                json.WriteNumber("download_bytes", judgement.Candidate.DownloadBytes);
                json.WriteString("message", judgement.Message);
                json.WriteEndObject();
            }

            json.WriteEndArray();
            json.WriteEndObject();
        }

        Console.Out.WriteLine(Encoding.UTF8.GetString(buffer.ToArray()));
        return 0;
    }

    /// <summary>What Sharplight says about one candidate.</summary>
    private sealed record Judgement(ModelCandidate Candidate, bool Fits, string Device, string? Reason, long NeedBytes, string Message);

    /// <summary>
    /// Judges <paramref name="candidate"/> alone: fits (on the GPU or the CPU), or not, and why. Sharplight names the disk only for a
    /// recommendation with nothing at all, and also when a model would fit the memory only by its bare figure; asking again without a disk
    /// figure tells exactly which limit stops this one.
    /// </summary>
    private static Judgement Judge(ModelRecommender recommender, ModelCandidate candidate, MachineProfile machine)
    {
        var alone = recommender.Recommend([candidate], machine);
        if (alone.Outcome == RecommendationOutcome.Recommended && alone.Models is { Count: > 0 } models)
        {
            var model = models[0];
            return new Judgement(candidate, true, model.OnGpu ? "gpu" : "cpu", null, model.MemoryBytes, alone.Reason ?? "");
        }

        bool fitsWithoutDisk = machine.FreeDiskBytes is not null
            && recommender.Recommend([candidate], machine with { FreeDiskBytes = null }).Outcome == RecommendationOutcome.Recommended;
        return new Judgement(candidate, false, "none", fitsWithoutDisk ? "disk" : "memory", recommender.NeedOf(Chat, candidate), alone.Message ?? "");
    }

    /// <summary>
    /// The devices that count: every one for <c>auto</c>, the CPU alone for <c>cpu</c>, else the named provider's and the CPU (whose
    /// memory is the system memory).
    /// </summary>
    private static bool Considered(HostDevice device, string spec) => spec switch
    {
        "auto" => true,
        "cpu" => !device.IsGpu,
        _ => !device.IsGpu || ProviderOf(device.Id) == ProviderOf(spec),
    };

    private static string ProviderOf(string id) => id.Split(':')[0];

    /// <summary>
    /// A device's memory as hosting reads it for a device it has not opened (<c>ModelHostManager.CurrentMemory</c>): the provider's live
    /// figures (the GPU driver's free memory, on Apple silicon Metal's working set; the system's available memory for the CPU), else the
    /// installed memory. Free is the figure a load is planned against (<see cref="DeviceMemoryInfo.PlanningAvailable"/>): on unified memory
    /// the working set less this process's use, not the host's free pages of the moment, which the file cache and other applications move
    /// and the system reclaims for a load (#1263); <see cref="MachineProfile.Describe"/> would otherwise take the momentary figure.
    /// <c>FreeNow</c> is that momentary figure, for the report only.
    /// </summary>
    private static (DeviceMemory Memory, long? FreeNow) LiveMemory(HostDevice device)
    {
        long installed = device.Info.TotalMemory;
        DeviceMemoryInfo? live = null;
        try
        {
            live = device.Provider.QueryMemory(device.Info);
        }
        catch (Exception error) when (error is not OutOfMemoryException)
        {
            Console.Error.WriteLine($"danywhere-llm-host: no live memory figures for {device.Id}: {error.Message}");
        }

        if (live is not { } info)
        {
            return (new DeviceMemory(device.Id, device.Name, device.IsGpu, installed, installed, false).In(FitMemoryMode.Installed), null);
        }

        long total = info.Total > 0 ? info.Total : installed;
        var memory = new DeviceMemory(device.Id, device.Name, device.IsGpu, total, Math.Min(total, info.PlanningAvailable), info.IsExact)
        {
            StableFreeBytes = info.StableAvailable,
        };
        return (memory.In(FitMemoryMode.Installed), Math.Min(total, info.Available));
    }

    /// <summary>
    /// The candidates from their JSON array: <c>id</c> (unique, not blank) and <c>download_bytes</c> (at least 1) are required;
    /// <c>family</c>, <c>memory_bytes</c> (0: the download size counts) and <c>memory_includes_context</c> (false) may be left out.
    /// </summary>
    /// <exception cref="JsonException">Not JSON.</exception>
    /// <exception cref="FormatException">JSON, but not a list of candidates.</exception>
    internal static IReadOnlyList<ModelCandidate> ParseCandidates(string text)
    {
        using var document = JsonDocument.Parse(text);
        if (document.RootElement.ValueKind != JsonValueKind.Array)
        {
            throw new FormatException("the candidates must be a JSON array");
        }

        var ids = new HashSet<string>(StringComparer.Ordinal);
        var candidates = new List<ModelCandidate>();
        foreach (var item in document.RootElement.EnumerateArray())
        {
            if (item.ValueKind != JsonValueKind.Object)
            {
                throw new FormatException("every candidate must be a JSON object");
            }

            string id = Text(item, "id") ?? "";
            if (id.Trim().Length == 0)
            {
                throw new FormatException("a candidate has no id");
            }

            if (!ids.Add(id))
            {
                throw new FormatException($"the candidate '{id}' is listed twice");
            }

            long download = Bytes(item, "download_bytes", id) ?? throw new FormatException($"the candidate '{id}' has no download_bytes");
            if (download < 1)
            {
                throw new FormatException($"the candidate '{id}' downloads nothing");
            }

            candidates.Add(new ModelCandidate(id, Kind)
            {
                Family = Text(item, "family"),
                Name = id,
                DownloadBytes = download,
                MemoryBytes = Bytes(item, "memory_bytes", id) ?? 0,
                MemoryIncludesContext = Flag(item, "memory_includes_context", id),
            });
        }

        return candidates;
    }

    private static string? Text(JsonElement item, string name)
        => !item.TryGetProperty(name, out var value) || value.ValueKind == JsonValueKind.Null ? null
            : value.ValueKind == JsonValueKind.String ? value.GetString()
            : throw new FormatException($"{name} must be a string");

    private static long? Bytes(JsonElement item, string name, string id)
        => !item.TryGetProperty(name, out var value) || value.ValueKind == JsonValueKind.Null ? null
            : value.ValueKind == JsonValueKind.Number && value.TryGetInt64(out long bytes) && bytes >= 0 ? bytes
            : throw new FormatException($"{name} of '{id}' must be a whole number of bytes, at least 0");

    private static bool Flag(JsonElement item, string name, string id)
        => !item.TryGetProperty(name, out var value) ? false
            : value.ValueKind switch
            {
                JsonValueKind.True => true,
                JsonValueKind.False or JsonValueKind.Null => false,
                _ => throw new FormatException($"{name} of '{id}' must be true or false"),
            };

    private static void NumberOrNull(Utf8JsonWriter json, string name, long? value)
    {
        if (value is { } number)
        {
            json.WriteNumber(name, number);
        }
        else
        {
            json.WriteNull(name);
        }
    }
}

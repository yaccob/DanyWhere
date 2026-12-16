using System.Globalization;

namespace DanyWhere.LlmHost;

/// <summary>The command line of danywhere-llm-host (see <see cref="Usage"/>). Defaults are the values DanyWhere starts it with.</summary>
internal sealed record HostArguments
{
    public const string Usage = """
        Usage:
          danywhere-llm-host --model <file.gguf> --listen http://127.0.0.1:0 < key
                             [--ctx 8192] [--slots 2] [--kv-tokens 8192] [--kv-type q8_0]
                             [--idle-timeout 1800] [--provider auto|metal|vulkan|cpu] [--cpu-offload on|off]
                             [--exit-on-stdin-eof]
          danywhere-llm-host --prepare --model <file.gguf> [--ctx …] [--slots …] [--kv-tokens …] [--kv-type …] [--provider …]
                             [--cpu-offload …] [--exit-on-stdin-eof]
          danywhere-llm-host --plan-fit --model <file.gguf> [--ctx …] [--slots …] [--kv-tokens …] [--kv-type …] [--provider …]
                             [--cpu-offload …]
          danywhere-llm-host --recommend --models-dir <folder> [--candidates <json>] [--provider …]
          danywhere-llm-host --version

        Serving: reads the API key as the first line of stdin (never an argument: every account can read those; an empty or missing
        line exits 2), loads the model, then listens. With port 0 it takes a free port and names it on stdout in exactly one line,
        "danywhere-llm-host port <port>", once it listens. GET /danywhere/ready answers 200 only with the key as bearer token, which
        means ready. OpenAI API at /v1/chat/completions (Bearer key required), Prometheus counters at /metrics. --idle-timeout unloads the model after that many idle seconds
        (0: never); the next request loads it again. --exit-on-stdin-eof exits when standard input closes (the parent is gone).
        Storage (compiled kernels, logs): $SHARPLIGHT_HOME, else a per-user folder of this helper.
        --cpu-offload on lets a model too large for the GPU's free memory run its remaining layers on the CPU (slower) instead of
        failing to load; default on, except on macOS, where the GPU shares the system's memory and offloading would gain nothing.
        Exit codes: 0 stopped (or stdin closed), 1 the model could not be loaded or served, 2 invalid command line or no key.

        --prepare loads the model exactly as serving does (same options, same device), so that the kernels it compiles are kept
        (in the storage, and in the GPU driver's cache of this program), then unloads it and exits. It opens no port and reads no key;
        --listen and --idle-timeout are accepted and ignored. Run it in the background after the model's download, after an
        update of this helper and after an OS update: serving then loads without compiling. SIGTERM, SIGINT and, with
        --exit-on-stdin-eof, a closed stdin end it at once (an interrupted compilation leaves no partial cache entry). Every line
        on stderr starts with "prepare: "; stdout gets exactly one JSON line, at the end:
          {"ok":true,"seconds":<load time>,"provider":"metal|vulkan|cpu","device":<device name>,"sharplight":<version>}
          {"ok":false,"error":"usage|model_unreadable|does_not_fit|load_failed","message":<text>}
        Exit codes: 0 prepared, 1 failed or stopped, 2 invalid command line, 3 model file missing or unreadable, 4 the model does
        not fit or no usable device.

        --plan-fit prints one JSON line: {"verdict":"Fits|FitsAfterUnloading|NeedsOffload|DoesNotFit","provider":…,"device":…,
        "required_bytes":…,"free_bytes":…,"loads":true|false,"cpu_share":0..1} and exits 0. "loads": a load with these options
        (--cpu-offload included) succeeds now; NeedsOffload loads only with --cpu-offload on, "cpu_share" of it then runs on the CPU.

        --recommend says which of the candidate models fit this computer, as Sharplight's recommendation judges it, without loading or
        downloading anything. The candidates are a JSON array, given with --candidates or else on stdin:
          [{"id":<text>,"family":<text>,"download_bytes":<n>,"memory_bytes":<n>,"memory_includes_context":true|false},…]
        ("family", "memory_bytes" (0: the download size counts) and "memory_includes_context" (false: room for the context is added)
        may be left out). --models-dir is the folder the models go to, whose disk's free space counts; --provider cpu leaves the GPUs
        out. stdout gets one JSON line, exit 0:
          {"sharplight":…,"models_dir":…,"machine":{"gpu":{"id":…,"name":…,"total_bytes":…,"usable_bytes":…,"free_bytes":…,
           "free_now_bytes":…|null,"unified":true|false}|null,"gpu_count":…,"system_memory_bytes":…,"system_free_bytes":…|null,
           "disk_free_bytes":…|null,"disk_reserve_bytes":…,"memory_budget_bytes":…,"cpu_only":true|false},
           "candidates":[{"id":…,"fits":true|false,"device":"gpu|cpu|none","reason":"memory|disk"|null,"need_bytes":…,
           "download_bytes":…,"message":<Sharplight's sentence>},…]}
        Exit codes: 1 the devices could not be described, 2 invalid command line or candidates.
        """;

    private static readonly string[] KvTypes = ["f16", "f32", "q8_0", "q4_0"];
    private static readonly string[] Providers = ["auto", "metal", "vulkan", "cpu"];
    private static readonly string[] Switch = ["on", "off"];

    public string Model { get; private init; } = "";
    public string? Listen { get; private init; }
    public int Context { get; private init; } = 8192;
    public int Slots { get; private init; } = 2;
    public long KvTokens { get; private init; } = 8192;
    public string KvType { get; private init; } = "q8_0";
    public double IdleTimeoutSeconds { get; private init; } = 1800;

    /// <summary>
    /// Sharplight's device specification: <c>auto</c> (the GPU with the most free memory, else the CPU), <c>cpu</c>, or the first device
    /// of a GPU provider (<c>metal:0</c>, <c>vulkan:0</c>).
    /// </summary>
    public string Device { get; private init; } = "auto";

    /// <summary>
    /// Layers that do not fit the GPU run on the CPU instead of the load failing (Sharplight's <c>CpuOffload</c>). On by default where a
    /// GPU has memory of its own (Windows, Linux: a graphics card with 4 to 8 GB is common, and the model needs about 8 GB); off on
    /// macOS, where Metal and the CPU share one memory.
    /// </summary>
    public bool CpuOffload { get; private init; } = !OperatingSystem.IsMacOS();

    public bool ExitOnStdinEof { get; private init; }
    public bool Prepare { get; private init; }
    public bool PlanFit { get; private init; }
    public bool Recommend { get; private init; }
    public bool Version { get; private init; }

    /// <summary><c>--recommend</c>: the folder the models go to (its disk's free space counts).</summary>
    public string ModelsDir { get; private init; } = "";

    /// <summary><c>--recommend</c>: the candidates as a JSON array, or null to read them from stdin.</summary>
    public string? Candidates { get; private init; }

    /// <summary>The name the model is served under; requests may name any model, a single chat model answers them all.</summary>
    public string ModelName => Path.GetFileNameWithoutExtension(Model);

    /// <exception cref="ArgumentException">An unknown option, a missing or invalid value, or a missing required option.</exception>
    public static HostArguments Parse(IReadOnlyList<string> args)
    {
        var parsed = new HostArguments();
        for (int i = 0; i < args.Count; i++)
        {
            string name = args[i];
            parsed = name switch
            {
                "--model" => parsed with { Model = Value(args, ref i) },
                "--listen" => parsed with { Listen = Value(args, ref i) },
                "--ctx" => parsed with { Context = (int)Number(args, ref i, 256, 1 << 20) },
                "--slots" => parsed with { Slots = (int)Number(args, ref i, 1, 64) },
                "--kv-tokens" => parsed with { KvTokens = Number(args, ref i, 0, 1L << 24) },
                "--kv-type" => parsed with { KvType = OneOf(args, ref i, KvTypes) },
                "--idle-timeout" => parsed with { IdleTimeoutSeconds = Number(args, ref i, 0, 1L << 31) },
                "--provider" => parsed with { Device = DeviceOf(OneOf(args, ref i, Providers)) },
                "--cpu-offload" => parsed with { CpuOffload = OneOf(args, ref i, Switch) == "on" },
                "--exit-on-stdin-eof" => parsed with { ExitOnStdinEof = true },
                "--prepare" => parsed with { Prepare = true },
                "--plan-fit" => parsed with { PlanFit = true },
                "--recommend" => parsed with { Recommend = true },
                "--models-dir" => parsed with { ModelsDir = Value(args, ref i) },
                "--candidates" => parsed with { Candidates = Value(args, ref i) },
                "--version" => parsed with { Version = true },
                _ => throw new ArgumentException($"unknown option '{name}'"),
            };
        }

        if (new[] { parsed.Prepare, parsed.PlanFit, parsed.Recommend, parsed.Version }.Count(mode => mode) > 1)
        {
            throw new ArgumentException("--prepare, --plan-fit, --recommend and --version exclude each other");
        }

        if (parsed.Version)
        {
            return parsed;
        }

        // A recommendation judges candidates, not a model file.
        if (parsed.Recommend)
        {
            return parsed.ModelsDir.Length > 0 ? parsed : throw new ArgumentException("--recommend needs --models-dir");
        }

        if (parsed.Model.Length == 0)
        {
            throw new ArgumentException("--model is required");
        }

        // A missing model is no command line error for --prepare: it has an exit code of its own (Preparation.ModelUnreadable).
        if (!parsed.Prepare && !File.Exists(parsed.Model))
        {
            throw new ArgumentException($"model file not found: {parsed.Model}");
        }

        if (!parsed.PlanFit && !parsed.Prepare && string.IsNullOrEmpty(parsed.Listen))
        {
            throw new ArgumentException("--listen is required to serve");
        }

        return parsed;
    }

    private static string Value(IReadOnlyList<string> args, ref int i)
    {
        string name = args[i];
        if (++i >= args.Count)
        {
            throw new ArgumentException($"{name} needs a value");
        }

        return args[i];
    }

    private static long Number(IReadOnlyList<string> args, ref int i, long min, long max)
    {
        string name = args[i];
        string text = Value(args, ref i);
        return long.TryParse(text, NumberStyles.None, CultureInfo.InvariantCulture, out long value) && value >= min && value <= max
            ? value
            : throw new ArgumentException($"{name} needs a whole number from {min} to {max}, got '{text}'");
    }

    /// <summary>
    /// The device specification for a <c>--provider</c> value: hosting takes <c>auto</c> and <c>cpu</c> as they are, but names a GPU by
    /// its device id (<c>metal:0</c>), and rejects a bare provider name.
    /// </summary>
    private static string DeviceOf(string provider) => provider is "auto" or "cpu" ? provider : $"{provider}:0";

    private static string OneOf(IReadOnlyList<string> args, ref int i, string[] allowed)
    {
        string name = args[i];
        string text = Value(args, ref i);
        return allowed.Contains(text) ? text : throw new ArgumentException($"{name} must be one of {string.Join(", ", allowed)}, got '{text}'");
    }
}

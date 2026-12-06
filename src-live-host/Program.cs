// danywhere-live-host (a trial): the live preview's speech model in a process of its own.
//
//   danywhere-live-host --model <gguf> [--provider metal|vulkan|cpu] [--update-ms 320]
//   danywhere-live-host --info        the Sharplight build and each provider's devices, as one JSON line, without a model
//
// Loads the streaming speech model once (Sharplight warms it up at load), then serves one live transcription at a time.
//
// Standard input, binary frames, little-endian: one byte tag, a 32-bit length, the payload.
//   'B'  begin a stream; payload: the language as UTF-8 ("de", "en"; empty: the model's default)
//   'A'  audio of the stream; payload: 32-bit float samples, 16 kHz mono
//   'E'  the audio ended: the rest is confirmed, then the stream ends
//   'X'  drop the stream without confirming the rest
// The end of standard input ends the process, so it never outlives the app that started it.
//
// Standard output, one JSON object per line:
//   {"event":"ready", …}                         the model is loaded and warm
//   {"event":"begun","stream":n}
//   {"event":"update","stream":n,"kind":"partial"|"final","text":…,"end_s":…,"received_s":…}
//       final: confirmed text, to append; partial: the whole text after the last final one, which may still change
//   {"event":"end","stream":n,…} | {"event":"cancelled","stream":n}
//   {"event":"error","message":…}
// Logs go to standard error.
using System.Buffers.Binary;
using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Threading.Channels;
using Microsoft.Extensions.DependencyInjection;
using Sharplight.Audio;
using Sharplight.Models;
using Sharplight.Runtime;
using Sharplight.Speech;
using Sharplight.Tasks;

namespace DanyWhere.LiveHost;

internal static class Program
{
    /// <summary>The rate of the audio frames ('A'): what DanyWhere's recorder hands out.</summary>
    private const int SampleRate = 16000;

    /// <summary>The longest payload taken: ten minutes of audio in one frame is never sent, so more is a broken stream.</summary>
    private const int MaxPayload = SampleRate * sizeof(float) * 600;

    private static readonly Stopwatch Clock = Stopwatch.StartNew();
    private static readonly Stream Out = Console.OpenStandardOutput();

    /// <summary>The GPU provider of this system: Metal on macOS, Vulkan elsewhere (as in src-llm-host).</summary>
    private static string GpuProvider => OperatingSystem.IsMacOS() ? "metal" : "vulkan";

    /// <summary>The importer, the task layer and the providers: one GPU provider per system, and the CPU.</summary>
    private static ServiceProvider BuildServices()
    {
        var services = new ServiceCollection().AddSharplightStorage().AddSharplightArchitectures().AddGgufImporter().AddSharplightTasks();
        if (OperatingSystem.IsMacOS())
        {
            services.AddMetalProvider();
        }
        else
        {
            services.AddVulkanProvider();
        }

        return services.AddCpuProvider().BuildServiceProvider();
    }

    /// <summary>--info: the Sharplight build and each provider's devices as one JSON line, without a model. What a package
    /// check starts to see that the helper runs on the system it was built for.</summary>
    private static int Info()
    {
        using var services = BuildServices();
        var catalog = services.GetRequiredService<ExecutionProviderCatalog>();
        Emit("info", w =>
        {
            w.WriteString("sharplight", SharplightVersion());
            w.WriteString("os", RuntimeInformation.RuntimeIdentifier);
            w.WriteStartObject("providers");
            foreach (string name in new[] { GpuProvider, "cpu" })
            {
                try
                {
                    if (!catalog.TryFind(name, out var provider))
                    {
                        w.WriteString(name, "not registered");
                        continue;
                    }

                    w.WriteStartArray(name);
                    foreach (var info in provider.GetDevices())
                    {
                        w.WriteStringValue(info.ToString());
                    }

                    w.WriteEndArray();
                }
                catch (Exception e)
                {
                    // A system without a Vulkan loader or driver (a CI runner): the provider is there, its devices are not.
                    w.WriteString(name + "_error", e.GetType().Name + ": " + e.Message);
                }
            }

            w.WriteEndObject();
        });
        return 0;
    }

    private static async Task<int> Main(string[] args)
    {
        if (args.Length == 1 && args[0] == "--info")
        {
            return Info();
        }

        var opts = Parse(args);
        if (!opts.TryGetValue("--model", out string? model))
        {
            Console.Error.WriteLine("usage: danywhere-live-host --model <gguf> [--provider metal|vulkan|cpu] [--update-ms 320] | --info");
            return 2;
        }

        string providerName = opts.GetValueOrDefault("--provider", GpuProvider);
        double updateMs = double.Parse(opts.GetValueOrDefault("--update-ms", "320"), CultureInfo.InvariantCulture);
        var live = new LiveTranscriptionOptions { UpdateInterval = TimeSpan.FromMilliseconds(updateMs) };

        try
        {
            var started = Clock.Elapsed;
            using var services = BuildServices();
            if (!services.GetRequiredService<ExecutionProviderCatalog>().TryFind(providerName, out var provider))
            {
                throw new InvalidOperationException($"provider {providerName} is not available");
            }

            var deviceInfo = DevicePreference.Order(provider.GetDevices())[0];
            using var device = provider.OpenDevice(deviceInfo);
            using var taskModel = await TaskModel.LoadAsync(services.GetRequiredService<ModelLoader>(), new TaskLoadOptions
            {
                ModelPath = model,
                Devices = [new DeviceSlot { Device = device }],
            });
            var loaded = Clock.Elapsed;

            // CreateAsync warms the recognizer up (one second of silence), so the first stream compiles nothing.
            using var recognizer = await services.GetRequiredService<TaskClientProvider>().CreateAsync<ISpeechRecognizer>(taskModel);
            var ready = Clock.Elapsed;
            Emit("ready", w =>
            {
                w.WriteString("sharplight", SharplightVersion());
                w.WriteString("model", model);
                w.WriteString("device", deviceInfo.ToString());
                w.WriteString("recognizer", recognizer.GetType().Name);
                w.WriteNumber("load_ms", Math.Round((loaded - started).TotalMilliseconds, 1));
                w.WriteNumber("prepare_ms", Math.Round((ready - loaded).TotalMilliseconds, 1));
                w.WriteNumber("update_ms", updateMs);
                w.WriteNumber("footprint_mb", FootprintMb());
            });

            await ServeAsync(recognizer, live);
            return 0;
        }
        catch (Exception e)
        {
            Emit("error", w => w.WriteString("message", e.ToString()));
            return 1;
        }
    }

    /// <summary>One stream in progress: where its audio goes, and the task that turns it into updates.</summary>
    private sealed record Running(int Id, ChannelWriter<AudioBuffer> Audio, CancellationTokenSource Stop, Task Pump);

    /// <summary>Reads frames until standard input ends; a stream still running then is dropped.</summary>
    private static async Task ServeAsync(ISpeechRecognizer recognizer, LiveTranscriptionOptions live)
    {
        using var input = Console.OpenStandardInput();
        byte[] header = new byte[5];
        Running? running = null;
        int streams = 0;
        while (await ReadExactlyAsync(input, header))
        {
            char tag = (char)header[0];
            int length = BinaryPrimitives.ReadInt32LittleEndian(header.AsSpan(1));
            if (length < 0 || length > MaxPayload)
            {
                throw new InvalidDataException($"frame '{tag}' with length {length}");
            }

            byte[] payload = new byte[length];
            if (!await ReadExactlyAsync(input, payload))
            {
                break;
            }

            switch (tag)
            {
                case 'B':
                    await StopAsync(running, cancel: true);
                    string language = Encoding.UTF8.GetString(payload);
                    var options = new SpeechRecognitionOptions
                    {
                        Language = language.Length == 0 ? null : language,
                        Live = live,
                        Timestamps = TimestampGranularity.None,
                    };
                    var channel = Channel.CreateUnbounded<AudioBuffer>(new UnboundedChannelOptions { SingleReader = true, SingleWriter = true });
                    var stop = new CancellationTokenSource();
                    int id = ++streams;
                    running = new Running(id, channel.Writer, stop, PumpAsync(id, recognizer, channel.Reader, options, stop.Token));
                    Emit("begun", w => w.WriteNumber("stream", id));
                    break;
                case 'A':
                    if (running is not null && length >= sizeof(float))
                    {
                        float[] samples = new float[length / sizeof(float)];
                        MemoryMarshal.Cast<byte, float>(payload.AsSpan(0, samples.Length * sizeof(float))).CopyTo(samples);
                        running.Audio.TryWrite(new AudioBuffer(samples, SampleRate));
                    }

                    break;
                case 'E':
                    await StopAsync(running, cancel: false);
                    running = null;
                    break;
                case 'X':
                    await StopAsync(running, cancel: true);
                    running = null;
                    break;
                default:
                    throw new InvalidDataException($"unknown frame '{tag}'");
            }
        }

        await StopAsync(running, cancel: true);
    }

    /// <summary>Ends <paramref name="running"/>'s audio and waits for its updates; <paramref name="cancel"/> drops what is not decoded yet.</summary>
    private static async Task StopAsync(Running? running, bool cancel)
    {
        if (running is null)
        {
            return;
        }

        if (cancel)
        {
            await running.Stop.CancelAsync();
        }

        running.Audio.TryComplete();
        await running.Pump;
        running.Stop.Dispose();
    }

    /// <summary>Runs one live transcription and writes its updates; never throws.</summary>
    private static async Task PumpAsync(int id, ISpeechRecognizer recognizer, ChannelReader<AudioBuffer> audio, SpeechRecognitionOptions options,
        CancellationToken stop)
    {
        int updates = 0;
        var started = Clock.Elapsed;
        try
        {
            // The audio's own enumeration ends with the channel, not with the token: a cancelled stream stops in the recognizer.
            await foreach (var update in recognizer.TranscribeLiveAsync(audio.ReadAllAsync(CancellationToken.None), options, stop))
            {
                updates++;
                Emit("update", w =>
                {
                    w.WriteNumber("stream", id);
                    w.WriteString("kind", update.Kind == SpeechRecognitionUpdateKind.Final ? "final" : "partial");
                    w.WriteString("text", update.Text);
                    w.WriteNumber("end_s", Math.Round(update.End.TotalSeconds, 3));
                    w.WriteNumber("received_s", Math.Round(update.Received.TotalSeconds, 3));
                });
            }
        }
        catch (OperationCanceledException)
        {
        }
        catch (Exception e)
        {
            Emit("error", w =>
            {
                w.WriteNumber("stream", id);
                w.WriteString("message", e.GetType().Name + ": " + e.Message);
            });
        }

        // Whatever is still queued belongs to this stream only.
        while (audio.TryRead(out var rest))
        {
            rest.Dispose();
        }

        Emit(stop.IsCancellationRequested ? "cancelled" : "end", w =>
        {
            w.WriteNumber("stream", id);
            w.WriteNumber("updates", updates);
            w.WriteNumber("ms", Math.Round((Clock.Elapsed - started).TotalMilliseconds, 1));
            w.WriteNumber("footprint_mb", FootprintMb());
        });
    }

    private static async Task<bool> ReadExactlyAsync(Stream input, byte[] buffer)
    {
        int read = 0;
        while (read < buffer.Length)
        {
            int n = await input.ReadAsync(buffer.AsMemory(read));
            if (n == 0)
            {
                return false;
            }

            read += n;
        }

        return true;
    }

    private static string SharplightVersion()
        => typeof(TaskModel).Assembly.GetCustomAttributes(typeof(System.Reflection.AssemblyInformationalVersionAttribute), false)
            .OfType<System.Reflection.AssemblyInformationalVersionAttribute>().FirstOrDefault()?.InformationalVersion ?? "?";

    private static Dictionary<string, string> Parse(string[] args)
    {
        var parsed = new Dictionary<string, string>(StringComparer.Ordinal);
        for (int i = 0; i + 1 < args.Length; i += 2)
        {
            parsed[args[i]] = args[i + 1];
        }

        return parsed;
    }

    private static void Emit(string name, Action<Utf8JsonWriter> body)
    {
        using var line = new MemoryStream();
        using (var writer = new Utf8JsonWriter(line, new JsonWriterOptions { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping }))
        {
            writer.WriteStartObject();
            writer.WriteString("event", name);
            writer.WriteNumber("t_ms", Math.Round(Clock.Elapsed.TotalMilliseconds, 1));
            body(writer);
            writer.WriteEndObject();
        }

        line.WriteByte((byte)'\n');
        lock (Out)
        {
            Out.Write(line.GetBuffer(), 0, (int)line.Length);
            Out.Flush();
        }
    }

    // macOS: rusage_info_v4 is a 16-byte uuid followed by 64-bit fields; phys_footprint is field 7.
    [DllImport("/usr/lib/libSystem.B.dylib")]
    private static extern int proc_pid_rusage(int pid, int flavor, IntPtr buffer);

    /// <summary>The process's memory footprint in MB as Activity Monitor counts it; -1 where it can't be read.</summary>
    private static double FootprintMb()
    {
        if (!OperatingSystem.IsMacOS())
        {
            return -1;
        }

        IntPtr buffer = Marshal.AllocHGlobal(512);
        try
        {
            return proc_pid_rusage(Environment.ProcessId, 4, buffer) != 0
                ? -1
                : Math.Round(Marshal.ReadInt64(buffer, 16 + (7 * 8)) / 1048576.0, 1);
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }
    }
}

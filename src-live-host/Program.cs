// danywhere-live-host: a speech model in a process of its own, on Sharplight. DanyWhere starts it for the overlay's live preview:
// a streaming model listens along while a recording runs, whatever model writes the text that is inserted. A second process of the
// same program can hold a dictation's own model and transcribe its recordings, each as a whole, and a third one the spoken-language
// identifier that tells the language of a recording for Auto.
//
//   danywhere-live-host [--update-ms 320]                      serves requests from standard input until it closes
//   danywhere-live-host --prepare --model <gguf> [--provider auto|metal|vulkan|cpu] [--no-live]
//                                                              loads the model, warms it up and exits: what the first start with a
//                                                              new Sharplight or a new system takes long for (it compiles its kernels
//                                                              and keeps them), done ahead of any dictation; --no-live leaves out the
//                                                              live path, for a model that only transcribes whole recordings
//   danywhere-live-host --info                                 the Sharplight build and each provider's devices as one JSON line:
//                                                              "providers" as text per device, "devices" as objects (DeviceList)
//
// The requests follow the contract of DanyWhere's transcription worker (Hello, Load, Run, StreamBegin, Feed, Finalize, StreamReset),
// so that the live preview and the recognition after a recording fit behind the same program. Standard input, binary frames,
// little-endian: one byte tag, a 32-bit length, the payload.
//   'L'  Load: a JSON object {"model": <path>, "provider": "auto"|"metal"|"vulkan"|"cpu", "live": true|false}; a model loaded before
//        is dropped. "auto" takes this system's GPU provider (Metal on macOS, Vulkan elsewhere) and the CPU when that has no device
//        or fails. A software renderer (llvmpipe) is no device for "auto": such a system goes to the CPU provider (DeviceChoice).
//        "live": false leaves out the warm-up of the live path, for a model that only transcribes whole recordings; without
//        the field the live path is warmed up. Whisper on the CPU is loaded without any warm-up of whole recordings, which would take
//        as long as a run there (WarmUp). "update_ms": <ms> (a positive number) is the update interval of this model's
//        streams, for its live path's warm-up and every 'B' until the next 'L'; without it, or null, the process's
//        (--update-ms). A field of the wrong kind fails the load (LoadHead).
//        A spoken-language identifier (kind spoken-language-identification, e.g.
//        SpeechBrain's VoxLingua107 ECAPA-TDNN as its folder) is loaded as one: it answers 'I' and no other request.
//   'B'  StreamBegin: a JSON object {"language": <code>}; without a language the model's default (it detects, where it can)
//   'A'  Feed: 32-bit float samples, 16 kHz mono
//   'E'  Finalize: the audio ended; the rest is confirmed, then the stream ends
//   'X'  StreamReset: drop the stream without confirming the rest
//   'R'  Run (a whole recording): the payload is a 32-bit length, a JSON object of that many bytes, {"run": n} or
//        {"run": n, "language": <code>}, and then the recording as 32-bit float samples, 16 kHz mono. n is the caller's number of the
//        run, which the answer gives back; without a language the model's default, as for a stream. A recording without samples is
//        answered with an empty text. No further frame is read until the run is done: what cancels a run is the end of the process.
//        Refused while a stream runs, which goes on (DanyWhere keeps one process for streams and one for whole recordings).
//        The object may ask for more, each field left out when it isn't asked for (RunHead):
//          "vocabulary": [<term>, …]  the word lists' terms, the most important first, for a model that takes them as its prompt
//                                     (Whisper). The helper joins them with ", " and drops the last terms of a list that doesn't
//                                     fit the prompt (VocabularyPrompt); Sharplight alone would cut the first ones. Whisper gets them
//                                     for the first 30 s of a recording alone: in a later window it skips speech for them
//                                     (PromptedStart).
//          "translate": true          translate into English instead of transcribing; a model that can't fails the run
//          "retry": true              decode again, at rising temperatures and once per temperature, a window whose text looks
//                                     failed (repetitive or unlikely), as transcribe.cpp does out of the box and Sharplight
//                                     doesn't
//        A field of the wrong kind fails the run with an error.
//        Whisper is decoded with settings of the helper's own, whatever the run asks for: without them it loses passages and adds
//        sentences nobody said (WhisperDecoding).
//   'I'  Identify the spoken language of a recording, with the identifier the process loaded: laid out as 'R', the object
//        {"run": n} alone. Waited for like a run.
// The end of standard input ends the process, so it never outlives the app that started it; a run in progress is finished first.
//
// Standard output, one JSON object per line:
//   {"event":"hello", …}                         the process runs (sent at once, before any request)
//   {"event":"loaded", …}                        the model is loaded and warm (Whisper on the CPU only loaded), its live path
//                                                included unless the load said "live": false ("live_ms" is 0 then).
//                                                "vocabulary": true says that this helper passes a run's
//                                                "vocabulary" on as the recognizer's prompt (whether the model
//                                                takes a prompt is the app's to know); "translate" says whether the model
//                                                translates into English. A helper from before these says neither, and the
//                                                app then asks for neither. "update_ms" is the update interval of the
//                                                model's streams: the load's, else the process's. "passed_over" lists the
//                                                devices tried before the one it is on, each with why it didn't load
//                                                the model: a GPU without enough free memory, say.
//   {"event":"begun","stream":n}
//   {"event":"update","stream":n,"kind":"partial"|"final","text":…,"end_s":…,"received_s":…}
//       final: confirmed text, to append; partial: the whole text after the last final one, which may still change
//   {"event":"end","stream":n,…} | {"event":"cancelled","stream":n,…}
//   {"event":"transcript","run":n,"text":…[,"language":…][,"last":{"text":…,"start_ms":…}],"ms":…,"footprint_mb":…
//    [,"prompt_tokens":…,"prompt_cut":…]}
//       the text of a whole recording ('R'); "language" only when the request named none and the result names one (the one the
//       model found, or the only one it has); "last" is the last piece of a text of several from Whisper, with where it begins in
//       the recording (LastPiece); "ms" is what the recognition took; for a run with a "vocabulary", how many tokens
//       its prompt had and whether terms were dropped to make it fit
//   {"event":"language","run":n,"languages":[{"code":…,"p":…},…],"ms":…,"seconds":…}
//       every language of the identifier for an 'I', most probable first, each with its probability over all of them; "ms" is
//       what the identification took, "seconds" how much audio it was given
//   {"event":"error","message":…[,"stream":n][,"request":tag][,"run":n]}
//       "run" with every error of an 'R' or an 'I' whose number could be read
//   {"event":"prepared", …}                      --prepare only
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
using Sharplight.Llm;
using Sharplight.Models;
using Sharplight.Runtime;
using Sharplight.Speech;
using Sharplight.Tasks;
using Sharplight.Tokenizers;

namespace DanyWhere.LiveHost;

internal static class Program
{
    /// <summary>The version of the requests and events above; the app refuses a helper that speaks another.</summary>
    private const int Protocol = 1;

    /// <summary>The rate of the audio frames ('A') and of a whole recording ('R'): what DanyWhere's recorder hands out.</summary>
    private const int SampleRate = 16000;

    /// <summary>The longest payload taken: ten minutes of audio. A frame of a stream ('A') never comes near it, so more is a broken
    /// stream and ends the process; a whole recording ('R') has to stay below it too, its header included.</summary>
    private const int MaxPayload = SampleRate * sizeof(float) * 600;

    /// <summary>How much new audio makes Sharplight look for a chunk it can decode, and, since Sharplight 0.6.0-alpha.1420 (#2252),
    /// which of a streaming model's trained chunks it decodes: the one nearest this interval. Nemotron 3.5 ASR has chunks with a
    /// lookahead of 0.08, 0.32, 0.56 and 1.12 s. At one frame of the recorder (32 ms) it took the smallest, and a recording whose
    /// speech runs to its very end lost the end of its last word ("slides ton" for "slides tonight."; 2 of 25 recordings, on Metal
    /// and on a CPU alike, with alpha.1667). At 320 ms it takes the 0.32 s chunk: no word lost, the final text as good as
    /// alpha.1283's at 32 ms, and the first word 0.07 s later (0.69 instead of 0.62 s on an M1 Pro). Sidecar note
    /// qa/2026-12-10_2142_auftrag-sprach-helfer-auf-sharplight-1667.md; back to one frame once Sharplight lets us choose the
    /// chunk apart from the interval.</summary>
    private const string DefaultUpdateMs = "320";

    /// <summary>
    /// How a window whose text looks failed is decoded again, for a run that asks for it ("retry"): at Whisper's rising
    /// temperatures and with its thresholds, with one sample per temperature. That is what transcribe.cpp does (and Hugging Face
    /// transformers); Sharplight's own <see cref="TemperatureFallbackOptions.Whisper"/> takes the best of five per temperature,
    /// as the original Whisper does, which made five seconds of noise with a word list take 24 s instead of the worker's 3 s
    /// (measured on an M1 Pro, 2026-12-08). What counts as repetitive is a limit of ours (<see cref="WhisperDecoding.LoopRatio"/>).
    /// </summary>
    private static readonly TemperatureFallbackOptions SecondTries =
        TemperatureFallbackOptions.Whisper with { Candidates = 1, CompressionRatioThreshold = WhisperDecoding.LoopRatio };

    /// <summary>The same with Whisper's own limit for what counts as repetitive, for a text that loops all the same
    /// (<see cref="WhisperDecoding.Loops"/>).</summary>
    private static readonly TemperatureFallbackOptions StrictSecondTries = TemperatureFallbackOptions.Whisper with { Candidates = 1 };

    private static readonly Stopwatch Clock = Stopwatch.StartNew();
    private static readonly Stream Out = Console.OpenStandardOutput();

    /// <summary>The GPU provider of this system: Metal on macOS, Vulkan elsewhere (as in src-llm-host).</summary>
    private static string GpuProvider => OperatingSystem.IsMacOS() ? "metal" : "vulkan";

    /// <summary>The importers (GGUF, and SpeechBrain's language identifiers), the task layer and the providers: one GPU provider per
    /// system, and the CPU.</summary>
    private static ServiceProvider BuildServices()
    {
        var services = new ServiceCollection().AddSharplightStorage().AddSharplightArchitectures().AddGgufImporter()
            .AddSpeechBrainLanguageIdImporter().AddSharplightTasks();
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

    private static async Task<int> Main(string[] args)
    {
        if (args.Length == 1 && args[0] == "--info")
        {
            return Info();
        }

        var opts = Parse(args);
        double updateMs = double.Parse(opts.GetValueOrDefault("--update-ms", DefaultUpdateMs), CultureInfo.InvariantCulture);
        var live = new LiveTranscriptionOptions { UpdateInterval = TimeSpan.FromMilliseconds(updateMs) };
        try
        {
            using var services = BuildServices();
            if (opts.ContainsKey("--prepare"))
            {
                if (!opts.TryGetValue("--model", out string? model))
                {
                    Console.Error.WriteLine("usage: danywhere-live-host --prepare --model <gguf> [--provider auto|metal|vulkan|cpu] [--no-live]");
                    return 2;
                }

                using var prepared = await LoadAsync(services, model, opts.GetValueOrDefault("--provider", "auto"), live,
                    warmLive: !opts.ContainsKey("--no-live"));
                Emit("prepared", w => prepared.Describe(w));
                return 0;
            }

            Emit("hello", w =>
            {
                w.WriteNumber("protocol", Protocol);
                w.WriteString("sharplight", SharplightVersion());
                w.WriteString("os", RuntimeInformation.RuntimeIdentifier);
                w.WriteNumber("update_ms", updateMs);
            });
            await ServeAsync(services, live);
            return 0;
        }
        catch (Exception e)
        {
            Emit("error", w => w.WriteString("message", e.ToString()));
            return 1;
        }
    }

    /// <summary>--info: the Sharplight build and each provider's devices as one JSON line, without a model. What a package
    /// check starts to see that the helper runs on the system it was built for.</summary>
    private static int Info()
    {
        using var services = BuildServices();
        var catalog = services.GetRequiredService<ExecutionProviderCatalog>();
        Emit("info", w =>
        {
            w.WriteNumber("protocol", Protocol);
            w.WriteString("sharplight", SharplightVersion());
            w.WriteString("os", RuntimeInformation.RuntimeIdentifier);
            var listed = new List<ListedDevice>();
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
                        listed.Add(new ListedDevice(name, info.Index, info.Name, info.Kind.ToString(), info.TotalMemory));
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

            // The same devices once more, one object each, as the app reads them (DeviceList).
            DeviceList.Write(w, listed);
        });
        return 0;
    }

    /// <summary>A loaded model: what holds it, in the order it is let go, and what the "loaded" event tells of it. A speech recognizer
    /// or a spoken-language identifier, as the model's kind says.</summary>
    private sealed class Loaded(IDisposable device, TaskModel model, ITaskClient client) : IDisposable
    {
        /// <summary>The model's tokenizer, built at the first run with a word list: the one the recognizer encodes a prompt with.</summary>
        private ITokenizer? _tokenizer;

        /// <summary>The recognizer, for streams and runs; a request for one fails when the model is an identifier.</summary>
        public ISpeechRecognizer Recognizer
            => client as ISpeechRecognizer ?? throw new InvalidOperationException("the model is no speech recognizer");

        /// <summary>The identifier, for 'I'; a request for one fails when the model is a recognizer.</summary>
        public ISpokenLanguageIdentifier Identifier
            => client as ISpokenLanguageIdentifier ?? throw new InvalidOperationException("the model is no spoken-language identifier");

        /// <summary>How a whole recording is decoded: Whisper with settings of its own.</summary>
        public required WhisperDecoding Decoding { get; init; }

        /// <summary>How many tokens the recognizer makes of <paramref name="text"/> as a prompt.</summary>
        public int Tokens(string text)
            => (_tokenizer ??= model.CreateTokenizer(ModelComponentRoles.Tokenizer)).Encode(text, addSpecial: false, parseSpecial: false).Length;

        public required string Path { get; init; }

        public required string Provider { get; init; }

        public required string Device { get; init; }

        public required double LoadMs { get; init; }

        public required double PrepareMs { get; init; }

        public required double LiveMs { get; init; }

        /// <summary>The devices tried before this one, each with why it didn't load the model (a GPU without enough free memory).</summary>
        public required IReadOnlyList<string> PassedOver { get; init; }

        public void Describe(Utf8JsonWriter w)
        {
            w.WriteString("sharplight", SharplightVersion());
            w.WriteString("model", Path);
            w.WriteString("provider", Provider);
            w.WriteString("device", Device);
            w.WriteString("task", client is ISpokenLanguageIdentifier ? "language" : "speech");
            w.WriteString("recognizer", client.GetType().Name);
            w.WriteNumber("load_ms", LoadMs);
            w.WriteNumber("prepare_ms", PrepareMs);
            w.WriteNumber("live_ms", LiveMs);
            w.WriteNumber("footprint_mb", FootprintMb());

            // What a run of a whole recording may ask of this helper and this model ('R').
            w.WriteBoolean("vocabulary", true);
            w.WriteBoolean("translate", client is ISpeechRecognizer { CanTranslate: true });
            w.WriteStartArray("passed_over");
            foreach (string device in PassedOver)
            {
                w.WriteStringValue(device);
            }

            w.WriteEndArray();
        }

        public void Dispose()
        {
            client.Dispose();
            model.Dispose();
            device.Dispose();
        }
    }

    /// <summary>Loads <paramref name="path"/> on <paramref name="wanted"/> and warms it up, with <paramref name="warmLive"/> its live
    /// path included (without it <see cref="Loaded.LiveMs"/> is 0). "auto" tries this system's GPU provider and then the CPU:
    /// Sharplight never falls back by itself. Which of a provider's devices it tries is
    /// <see cref="DeviceChoice.Candidates"/>'s: "auto" passes over a software renderer.</summary>
    private static async Task<Loaded> LoadAsync(ServiceProvider services, string path, string wanted, LiveTranscriptionOptions live, bool warmLive)
    {
        var catalog = services.GetRequiredService<ExecutionProviderCatalog>();
        string[] names = wanted == "auto" ? [GpuProvider, "cpu"] : [wanted];
        var problems = new List<string>();
        foreach (string name in names)
        {
            if (!catalog.TryFind(name, out var provider))
            {
                problems.Add(name + ": not available");
                continue;
            }

            try
            {
                var devices = DevicePreference.Order(provider.GetDevices());
                foreach (var info in DeviceChoice.Candidates(wanted, name, devices, device => device.Kind == DeviceKind.Cpu))
                {
                    var started = Clock.Elapsed;
                    var device = provider.OpenDevice(info);
                    try
                    {
                        var model = await TaskModel.LoadAsync(services.GetRequiredService<ModelLoader>(), new TaskLoadOptions
                        {
                            ModelPath = path,
                            Devices = [new DeviceSlot { Device = device }],
                            DeviceReserveBytes = CardReserve.Bytes(name, info.Kind == DeviceKind.DiscreteGpu),
                        });
                        try
                        {
                            var loaded = Clock.Elapsed;

                            // Before the recognizer is built: it reads Sharplight's switches once for the whole process. One that an
                            // earlier model of this process has read otherwise fails the load; the app keeps one model per process.
                            var decoding = WhisperDecoding.For(
                                model.Description.TryGetComponent(ModelComponentRoles.Decoder, out _) ? model.Metadata(ModelComponentRoles.Decoder) : null,
                                SpeechKeys.TimestampBeginId);
                            FeatureToggles.Apply(decoding.Switches);

                            // CreateAsync warms up the path for whole recordings (one second of silence), or an identifier's one run;
                            // Create leaves it out, where it costs a whole run and saves nothing (WarmUp) …
                            var clients = services.GetRequiredService<TaskClientProvider>();
                            ITaskClient client = model.Description.Kind == ModelKinds.SpokenLanguageIdentification
                                ? await clients.CreateAsync<ISpokenLanguageIdentifier>(model)
                                : WarmUp.Worth(name, whisper: decoding.Timestamps)
                                    ? await clients.CreateAsync<ISpeechRecognizer>(model)
                                    : clients.Create<ISpeechRecognizer>(model);
                            try
                            {
                                var prepared = Clock.Elapsed;

                                // … and the live path builds its own graph at its first use: one silent stream now, so that the
                                // first dictation compiles nothing. A model that only transcribes whole recordings goes without, and
                                // so does an identifier, which has no live path.
                                bool warm = warmLive && client is ISpeechRecognizer;
                                if (warm)
                                {
                                    await WarmLiveAsync((ISpeechRecognizer)client, live);
                                }

                                return new Loaded(device, model, client)
                                {
                                    Path = path,
                                    Provider = name,
                                    Device = info.ToString() ?? name,
                                    Decoding = decoding,
                                    LoadMs = Math.Round((loaded - started).TotalMilliseconds, 1),
                                    PrepareMs = Math.Round((prepared - loaded).TotalMilliseconds, 1),
                                    LiveMs = warm ? Math.Round((Clock.Elapsed - prepared).TotalMilliseconds, 1) : 0,
                                    PassedOver = [.. problems],
                                };
                            }
                            catch
                            {
                                client.Dispose();
                                throw;
                            }
                        }
                        catch
                        {
                            model.Dispose();
                            throw;
                        }
                    }
                    catch
                    {
                        device.Dispose();
                        throw;
                    }
                }

                problems.Add(name + ": no device");
            }
            catch (Exception e)
            {
                problems.Add(name + ": " + e.GetType().Name + ": " + e.Message);
            }
        }

        throw new InvalidOperationException("no provider loads the model (" + string.Join("; ", problems) + ")");
    }

    /// <summary>One second of silence through the live path: it decodes to nothing and leaves the path compiled.</summary>
    private static async Task WarmLiveAsync(ISpeechRecognizer recognizer, LiveTranscriptionOptions live)
    {
        var channel = Channel.CreateUnbounded<AudioBuffer>();
        channel.Writer.TryWrite(new AudioBuffer(new float[SampleRate], SampleRate));
        channel.Writer.TryComplete();
        var options = new SpeechRecognitionOptions { Live = live, Timestamps = TimestampGranularity.None };
        await foreach (var _ in recognizer.TranscribeLiveAsync(channel.Reader.ReadAllAsync(CancellationToken.None), options, CancellationToken.None))
        {
        }
    }

    /// <summary>One stream in progress: where its audio goes, and the task that turns it into updates.</summary>
    private sealed record Running(int Id, ChannelWriter<AudioBuffer> Audio, CancellationTokenSource Stop, Task Pump);

    /// <summary>Reads frames until standard input ends; a stream still running then is dropped. A request that fails is answered
    /// with an error and the next one is read: only a frame that can't be read at all ends the process.</summary>
    private static async Task ServeAsync(ServiceProvider services, LiveTranscriptionOptions live)
    {
        using var input = Console.OpenStandardInput();
        byte[] header = new byte[5];
        Loaded? loaded = null;
        Running? running = null;
        int streams = 0;

        // The update interval of the loaded model's streams: the process's, unless its load asked for another.
        var streamLive = live;
        try
        {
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
                    case 'L':
                        await StopAsync(running, cancel: true);
                        running = null;
                        loaded?.Dispose();
                        loaded = null;
                        streamLive = live;
                        try
                        {
                            LoadHead asked;
                            using (var request = JsonDocument.Parse(payload))
                            {
                                asked = LoadHead.Read(request.RootElement);
                            }

                            var modelLive = asked.UpdateMs is double interval
                                ? new LiveTranscriptionOptions { UpdateInterval = TimeSpan.FromMilliseconds(interval) }
                                : live;
                            loaded = await LoadAsync(services, asked.Model, asked.Provider, modelLive, asked.Live);
                            streamLive = modelLive;
                            var now = loaded;
                            Emit("loaded", w =>
                            {
                                now.Describe(w);
                                w.WriteNumber("update_ms", modelLive.UpdateInterval.TotalMilliseconds);
                            });
                        }
                        catch (Exception e)
                        {
                            Failed(tag, e);
                        }

                        break;
                    case 'B':
                        await StopAsync(running, cancel: true);
                        running = null;
                        if (loaded is null)
                        {
                            Failed(tag, new InvalidOperationException("no model is loaded"));
                            break;
                        }

                        try
                        {
                            string? language = null;
                            if (payload.Length > 0)
                            {
                                using var request = JsonDocument.Parse(payload);
                                if (request.RootElement.TryGetProperty("language", out var named))
                                {
                                    language = named.GetString();
                                }
                            }

                            var options = new SpeechRecognitionOptions
                            {
                                Language = string.IsNullOrEmpty(language) ? null : language,
                                Live = streamLive,
                                Timestamps = TimestampGranularity.None,
                            };
                            var channel = Channel.CreateUnbounded<AudioBuffer>(new UnboundedChannelOptions { SingleReader = true, SingleWriter = true });
                            var stop = new CancellationTokenSource();
                            int id = ++streams;
                            running = new Running(id, channel.Writer, stop, PumpAsync(id, loaded.Recognizer, channel.Reader, options, stop.Token));
                            Emit("begun", w => w.WriteNumber("stream", id));
                        }
                        catch (Exception e)
                        {
                            Failed(tag, e);
                        }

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
                    case 'R':
                        // Waited for here: no further frame is read while the recording is transcribed. A stream is left alone.
                        await RunAsync(loaded, running is not null, payload);
                        break;
                    case 'I':
                        // Waited for like a run.
                        await IdentifyAsync(loaded, payload);
                        break;
                    default:
                        // A later app may send what this helper doesn't know: said, and passed over.
                        Failed(tag, new NotSupportedException($"unknown request '{tag}'"));
                        break;
                }
            }
        }
        finally
        {
            await StopAsync(running, cancel: true);
            loaded?.Dispose();
        }
    }

    /// <summary>Tells that the request <paramref name="tag"/> failed; the process goes on.</summary>
    private static void Failed(char tag, Exception e)
        => Failed(tag, e, run: null);

    /// <summary>Tells that the request <paramref name="tag"/> failed, with the number of the <paramref name="run"/> it was about
    /// where one is known; the process goes on.</summary>
    private static void Failed(char tag, Exception e, ulong? run)
        => Emit("error", w =>
        {
            w.WriteString("request", tag.ToString());
            if (run is ulong number)
            {
                w.WriteNumber("run", number);
            }

            w.WriteString("message", e.GetType().Name + ": " + e.Message);
        });

    /// <summary>Transcribes one whole recording ('R') and writes its "transcript", or an error that names the run as soon as its
    /// number is read: a run that fails leaves the process running. The reading loop waits for it, so no further frame is read
    /// meanwhile, and what cancels a run is the end of the process.</summary>
    /// <param name="loaded">The model, or <see langword="null"/> when none is loaded: the run is refused.</param>
    /// <param name="streaming">Whether a stream runs: the run is refused, and the stream goes on.</param>
    /// <param name="payload">A 32-bit length, the JSON object of that many bytes ({"run": n}, with or without "language"), then the
    /// samples.</param>
    private static async Task RunAsync(Loaded? loaded, bool streaming, byte[] payload)
    {
        ulong? run = null;
        try
        {
            if (payload.Length < sizeof(int))
            {
                throw new InvalidDataException("run without a header");
            }

            int head = BinaryPrimitives.ReadInt32LittleEndian(payload);
            if (head < 0 || head > payload.Length - sizeof(int))
            {
                throw new InvalidDataException($"run with a header of {head} bytes in a payload of {payload.Length}");
            }

            ulong number;
            RunHead asked;
            using (var request = JsonDocument.Parse(new ReadOnlyMemory<byte>(payload, sizeof(int), head)))
            {
                number = request.RootElement.GetProperty("run").GetUInt64();
                run = number;

                // After the number: a field of the wrong kind fails the run under its number.
                asked = RunHead.Read(request.RootElement);
            }

            string? language = asked.Language;

            if (loaded is null)
            {
                Failed('R', new InvalidOperationException("no model is loaded"), run);
                return;
            }

            if (streaming)
            {
                Failed('R', new InvalidOperationException("a stream is running"), run);
                return;
            }

            int bytes = payload.Length - sizeof(int) - head;
            if (bytes % sizeof(float) != 0)
            {
                throw new InvalidDataException($"run with {bytes} bytes of samples, which are no whole 32-bit floats");
            }

            string text = string.Empty;
            LastPiece? last = null;
            string? heard = null;
            double ms = 0;
            string? prompt = null;
            int promptTokens = 0;
            bool promptCut = false;
            if (bytes > 0)
            {
                // The samples begin where the header ends, at any offset: copied as bytes, they need no alignment there.
                float[] samples = new float[bytes / sizeof(float)];
                payload.AsSpan(sizeof(int) + head, bytes).CopyTo(MemoryMarshal.AsBytes(samples.AsSpan()));
                if (asked.Vocabulary.Count > 0)
                {
                    // The word lists as the recognizer's prompt, cut from their end to what the decoder keeps of one.
                    prompt = VocabularyPrompt.Fit(asked.Vocabulary, VocabularyPrompt.WhisperBudget, loaded.Tokens);
                    promptTokens = prompt is null ? 0 : loaded.Tokens(" " + prompt);
                    promptCut = prompt != VocabularyPrompt.Fit(asked.Vocabulary, int.MaxValue, _ => 0);
                    if (promptCut)
                    {
                        Console.Error.WriteLine($"run {number}: the word lists don't fit the prompt; their last terms are left out ({promptTokens} tokens)");
                    }
                }

                var options = new SpeechRecognitionOptions
                {
                    Language = string.IsNullOrEmpty(language) ? null : language,
                    Translate = asked.Translate,
                    // The second tries sample; a seed makes the same recording give the same text again. A run that asks for
                    // none decodes as it always did.
                    Sampling = asked.Retry ? SamplingOptions.Greedy with { Seed = 0 } : SamplingOptions.Greedy,
                    TemperatureFallback = asked.Retry ? SecondTries : null,
                    Timestamps = loaded.Decoding.Timestamps ? TimestampGranularity.Segment : TimestampGranularity.None,
                };

                // With word lists, a recording longer than Whisper's window is decoded in two parts, the rest without them. The language
                // is heard once, in the first.
                var started = Clock.Elapsed;
                var texts = new List<string>();
                var pieces = new List<(TimeSpan Part, TimeSpan Start, string Text)>();
                foreach (var part in loaded.Decoding.Timestamps ? PromptedStart.Parts(samples, SampleRate, prompt) : [(.., prompt)])
                {
                    // A buffer over an array of ours owns nothing, so disposing it returns nothing; the recognizer keeps none of it.
                    using var audio = new AudioBuffer(part.Samples.Equals(Range.All) ? samples : samples[part.Samples], SampleRate);
                    var asks = options with { Prompt = part.Prompt, Language = heard ?? options.Language };
                    var result = await loaded.Recognizer.TranscribeAsync(audio, asks, CancellationToken.None);
                    if (asked.Retry && loaded.Decoding.Timestamps && WhisperDecoding.Loops(result.Text))
                    {
                        // Once more with Whisper's own limit for a loop, which ends one that LoopRatio lets through.
                        Console.Error.WriteLine($"run {number}: the text has a loop; decoding {audio.Duration.TotalSeconds:F0} s again");
                        var again = await loaded.Recognizer.TranscribeAsync(audio, asks with { TemperatureFallback = StrictSecondTries }, CancellationToken.None);
                        result = WhisperDecoding.Loops(again.Text) ? result : again;
                    }

                    texts.Add(result.Text);
                    var begins = TimeSpan.FromSeconds((double)part.Samples.GetOffsetAndLength(samples.Length).Offset / SampleRate);
                    pieces.AddRange(result.Segments.Select(piece => (begins, piece.Start, piece.Text)));
                    heard ??= result.Language;
                }

                ms = Math.Round((Clock.Elapsed - started).TotalMilliseconds, 1);
                text = PromptedStart.Join(texts);
                last = loaded.Decoding.Timestamps ? LastPiece.Of(pieces) : null;
            }

            // A language the request named is not told back: only one the result names by itself is news to the caller.
            string? detected = string.IsNullOrEmpty(language) && !string.IsNullOrEmpty(heard) ? heard : null;
            Emit("transcript", w =>
            {
                w.WriteNumber("run", number);
                w.WriteString("text", text);
                if (detected is not null)
                {
                    w.WriteString("language", detected);
                }

                if (last is { } piece)
                {
                    w.WriteStartObject("last");
                    w.WriteString("text", piece.Text);
                    w.WriteNumber("start_ms", piece.StartMs);
                    w.WriteEndObject();
                }

                w.WriteNumber("ms", ms);
                w.WriteNumber("footprint_mb", FootprintMb());
                if (asked.Vocabulary.Count > 0)
                {
                    w.WriteNumber("prompt_tokens", promptTokens);
                    w.WriteBoolean("prompt_cut", promptCut);
                }
            });
        }
        catch (Exception e)
        {
            Failed('R', e, run);
        }
    }

    /// <summary>Identifies the spoken language of one recording ('I') with the loaded identifier and writes every language with its
    /// probability ("language"), or an error that names the request as soon as its number is read: one that fails leaves the process
    /// running. The reading loop waits for it, as for a run.</summary>
    /// <param name="loaded">The identifier, or <see langword="null"/> when nothing is loaded: the request is refused, as it is when the
    /// model is a recognizer.</param>
    /// <param name="payload">Laid out as a run's (<see cref="FramePayload"/>): the object {"run": n}, then the samples.</param>
    private static async Task IdentifyAsync(Loaded? loaded, byte[] payload)
    {
        ulong? request = null;
        try
        {
            var (head, samples) = FramePayload.Split(payload);
            ulong number;
            using (var asked = JsonDocument.Parse(head))
            {
                number = asked.RootElement.GetProperty("run").GetUInt64();
            }

            request = number;
            if (loaded is null)
            {
                Failed('I', new InvalidOperationException("no model is loaded"), request);
                return;
            }

            var identifier = loaded.Identifier;

            // A buffer over an array of ours owns nothing; the identifier keeps none of it. Every language is asked for: which of them
            // the person speaks is the app's to choose, with the share of the whole they have.
            using var audio = new AudioBuffer(samples, SampleRate);
            var started = Clock.Elapsed;
            var result = await identifier.IdentifyAsync(audio, new SpokenLanguageIdentificationOptions { TopK = 0 }, CancellationToken.None);
            double ms = Math.Round((Clock.Elapsed - started).TotalMilliseconds, 1);
            Emit("language", w =>
            {
                w.WriteNumber("run", number);
                w.WriteStartArray("languages");
                foreach (var language in result.Languages)
                {
                    w.WriteStartObject();
                    w.WriteString("code", language.Label);
                    w.WriteNumber("p", language.Score);
                    w.WriteEndObject();
                }

                w.WriteEndArray();
                w.WriteNumber("ms", ms);
                w.WriteNumber("seconds", Math.Round(samples.Length / (double)SampleRate, 2));
            });
        }
        catch (Exception e)
        {
            Failed('I', e, request);
        }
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

    /// <summary>The arguments by name: "--prepare" and "--no-live" stand alone, every other one is followed by its value.</summary>
    private static Dictionary<string, string> Parse(string[] args)
    {
        var parsed = new Dictionary<string, string>(StringComparer.Ordinal);
        for (int i = 0; i < args.Length; i++)
        {
            if (args[i] is "--prepare" or "--no-live")
            {
                parsed[args[i]] = string.Empty;
            }
            else if (i + 1 < args.Length)
            {
                parsed[args[i]] = args[i + 1];
                i++;
            }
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

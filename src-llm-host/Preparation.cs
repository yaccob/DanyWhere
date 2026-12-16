using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using Microsoft.Extensions.DependencyInjection;
using Sharplight.Hosting;
using Sharplight.Llm.Serving.Hosting;
using Sharplight.Models;

namespace DanyWhere.LlmHost;

/// <summary>
/// <c>--prepare</c>: loads the model exactly as the server does (<see cref="Engine.AddHostedModel"/>, <see cref="Engine.LoadModelAsync"/>),
/// so that the kernels compiled on the way are kept (Sharplight's storage, the GPU driver's cache of this program), then unloads it and
/// exits. The server that loads the model later then compiles nothing, and does not keep the compiler's memory (about 1.8 GB). Opens no
/// port. The command line and output are described in <see cref="HostArguments.Usage"/>.
/// </summary>
internal static class Preparation
{
    public const int Prepared = 0;
    public const int Failed = 1;
    public const int InvalidCommandLine = 2;
    public const int ModelUnreadable = 3;
    public const int DoesNotFit = 4;

    private static readonly Lock s_outcomeLock = new();
    private static TextWriter s_result = Console.Out;
    private static int s_exitCode = -1;

    /// <summary>
    /// Sends everything written to stdout or stderr from now on to stderr, each line starting with <c>prepare: </c> (Sharplight's
    /// own messages included), so that the real stdout gets nothing but the outcome line.
    /// </summary>
    public static void TakeOverConsole()
    {
        s_result = Console.Out;
        var progress = new LinePrefixWriter(Console.Error, "prepare: ");
        Console.SetError(progress);
        Console.SetOut(progress);
    }

    public static async Task<int> RunAsync(HostArguments args, string sharplight)
    {
        PosixSignalRegistration[] signals = [ExitOn(PosixSignal.SIGTERM), ExitOn(PosixSignal.SIGINT)];
        try
        {
            if (args.ExitOnStdinEof)
            {
                StandardInput.WhenClosed(Console.OpenStandardInput(), () => Stop("stdin closed"));
            }

            var total = Stopwatch.StartNew();
            var (seconds, provider, device) = await LoadAndUnloadAsync(args, sharplight);
            Console.Error.WriteLine($"done in {total.Elapsed.TotalSeconds:F1} s");
            return Succeed(seconds, provider, device, sharplight);
        }
        catch (PreparationException error)
        {
            return Fail(error.ExitCode, error.Code, error.Message);
        }
        catch (ModelDoesNotFitException error)
        {
            return Fail(DoesNotFit, "does_not_fit", error.Message);
        }
        catch (Exception error) when (error is InvalidDataException or EndOfStreamException)
        {
            // The importer found the file's content broken (e.g. a download cut short).
            return Fail(ModelUnreadable, "model_unreadable", error.Message);
        }
        catch (Exception error)
        {
            return Fail(Failed, "load_failed", error.Message);
        }
        finally
        {
            foreach (var signal in signals)
            {
                signal.Dispose();
            }
        }
    }

    /// <summary>Writes the failure line to stdout (only the first outcome is written) and returns its exit code.</summary>
    public static int Fail(int exitCode, string error, string message) => Emit(exitCode, $"failed ({error}): {message}", json =>
    {
        json.WriteBoolean("ok", false);
        json.WriteString("error", error);
        json.WriteString("message", message);
    });

    private static int Succeed(double seconds, string provider, string device, string sharplight) => Emit(Prepared, "prepared", json =>
    {
        json.WriteBoolean("ok", true);
        json.WriteNumber("seconds", Math.Round(seconds, 3));
        json.WriteString("provider", provider);
        json.WriteString("device", device);
        json.WriteString("sharplight", sharplight);
    });

    private static async Task<(double Seconds, string Provider, string Device)> LoadAndUnloadAsync(HostArguments args, string sharplight)
    {
        CheckReadable(args.Model);
        var storage = Engine.UseOwnStorage();
        Console.Error.WriteLine($"Sharplight {sharplight}, storage {storage.Root}");

        await using var services = new ServiceCollection().AddLogging().AddHostedModel(storage, args).BuildServiceProvider();
        if (services.GetService<ModelImporterCatalog>() is { } formats && !formats.TryFind(args.Model, out _))
        {
            throw new PreparationException(ModelUnreadable, "model_unreadable", $"not a model file this helper can read: {args.Model}");
        }

        var manager = services.GetRequiredService<IModelHostManager>();
        try
        {
            manager.Devices.Resolve(args.Device);
        }
        catch (InvalidOperationException error)
        {
            throw new PreparationException(DoesNotFit, "does_not_fit", error.Message);
        }

        Console.Error.WriteLine($"loading {args.Model} (ctx {args.Context}, slots {args.Slots}, kv-tokens {args.KvTokens}, "
            + $"kv-type {args.KvType}, device {args.Device})");
        var load = Stopwatch.StartNew();
        await Engine.LoadModelAsync(services, args, CancellationToken.None);
        double seconds = load.Elapsed.TotalSeconds;

        var status = manager.GetStatus();
        string deviceId = status.Models.FirstOrDefault(model => model.Name == args.ModelName)?.Devices.FirstOrDefault() ?? "";
        string device = status.Devices.FirstOrDefault(entry => entry.Id == deviceId)?.Name ?? "";
        Console.Error.WriteLine($"loaded in {seconds:F1} s on {device} ({deviceId})");

        var unload = Stopwatch.StartNew();
        await manager.UnloadAsync(args.ModelName, TimeSpan.Zero, force: true);
        Console.Error.WriteLine($"unloaded in {unload.Elapsed.TotalSeconds:F1} s");
        return (seconds, deviceId.Split(':')[0], device);
    }

    /// <exception cref="PreparationException">The file is missing or cannot be read.</exception>
    private static void CheckReadable(string path)
    {
        try
        {
            using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            Span<byte> start = stackalloc byte[16];
            _ = file.Read(start);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            throw new PreparationException(ModelUnreadable, "model_unreadable", $"cannot read the model file {path}: {error.Message}");
        }
    }

    /// <summary>
    /// Ends the process on <paramref name="signal"/>, at once, instead of cancelling the load (which Sharplight 0.5 could:
    /// <c>IModelHostManager.CancelLoad</c>): nothing needs finishing, Sharplight writes every cache entry to a temporary file that then
    /// atomically replaces it.
    /// </summary>
    private static PosixSignalRegistration ExitOn(PosixSignal signal) => PosixSignalRegistration.Create(signal, context =>
    {
        context.Cancel = true;
        Stop(signal.ToString());
    });

    private static void Stop(string reason)
    {
        Console.Error.WriteLine($"{reason}, stopping");
        Environment.Exit(Fail(Failed, "load_failed", $"stopped ({reason})"));
    }

    /// <summary>
    /// Writes the one outcome line (and <paramref name="progress"/> to stderr), unless one was written already; returns the exit code of
    /// the line written.
    /// </summary>
    private static int Emit(int exitCode, string progress, Action<Utf8JsonWriter> write)
    {
        lock (s_outcomeLock)
        {
            if (s_exitCode >= 0)
            {
                return s_exitCode;
            }

            Console.Error.WriteLine(progress);

            // Readable messages (paths with quotes, non-ASCII device names) instead of \u escapes; still one line of valid JSON.
            using var buffer = new MemoryStream();
            using (var json = new Utf8JsonWriter(buffer, new JsonWriterOptions { Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping }))
            {
                json.WriteStartObject();
                write(json);
                json.WriteEndObject();
            }

            s_result.WriteLine(Encoding.UTF8.GetString(buffer.ToArray()));
            s_result.Flush();
            s_exitCode = exitCode;
            return exitCode;
        }
    }

    private sealed class PreparationException(int exitCode, string code, string message) : Exception(message)
    {
        public int ExitCode => exitCode;

        public string Code => code;
    }
}

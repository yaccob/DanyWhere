using Microsoft.AspNetCore.Builder;
using Microsoft.AspNetCore.Hosting;
using Microsoft.AspNetCore.Http;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Hosting;
using Microsoft.Extensions.Logging;
using Sharplight.AspNetCore;
using Sharplight.Llm;
using Sharplight.Llm.Serving;
using Sharplight.Storage;

namespace DanyWhere.LlmHost;

/// <summary>Serves the model over Sharplight's OpenAI endpoints on Kestrel.</summary>
internal static class Server
{
    /// <summary>Seconds a closed stdin waits for an orderly stop before the process ends anyway.</summary>
    private const int StdinExitGraceSeconds = 10;

    /// <param name="key">The key of this start, read from standard input (<see cref="StandardInput.ReadKey"/>).</param>
    /// <param name="input">Standard input after the key, the parent's lifeline.</param>
    public static async Task<int> RunAsync(HostArguments args, StorageLayout storage, string key, Stream input)
    {
        using var stop = new CancellationTokenSource();
        if (args.ExitOnStdinEof)
        {
            ExitWhenStdinCloses(input, stop);
        }

        var builder = WebApplication.CreateBuilder(new WebApplicationOptions
        {
            Args = ["--hostBuilder:reloadConfigOnChange=false"],
            ContentRootPath = AppContext.BaseDirectory,
        });
        builder.WebHost.UseUrls(args.Listen!);
        builder.Logging.ClearProviders()
            .AddConsole(console => console.LogToStandardErrorThreshold = LogLevel.Trace)
            .SetMinimumLevel(LogLevel.Warning);
        builder.Services.AddHostedModel(storage, args);
        builder.Services.AddSharplightServer(server =>
        {
            server.ApiKeys.Add(key);
            server.UnknownModelFallsBackToDefault = true;
            Sampling.Apply(server);
            // A stop comes from DanyWhere quitting or its process being gone: no reason to wait long for running requests.
            server.DrainTimeout = TimeSpan.FromSeconds(5);
        });

        await using var app = builder.Build();
        app.UseSharplightServer();
        // DanyWhere asks whether this is its helper and whether it is ready (Readiness), then calls the OpenAI-compatible API;
        // /health/live and /metrics stay for measurements. The media, retrieval,
        // classification and time-series APIs map only when such models are registered, and this helper registers none; the
        // typed decisions (POST /v1/systemone) need a span-scoring model and are switched off.
        app.MapSharplightServer(endpoints =>
        {
            endpoints.OpenAi = true;
            endpoints.Anthropic = false;
            endpoints.Admin = false;
            endpoints.Decisions = false;
            endpoints.Resolver = new RequestDefaults();
        });
        app.MapGet(Readiness.Path, (RequestDelegate)(context =>
        {
            context.Response.StatusCode = Readiness.Admits(context.Request.Headers.Authorization.ToString(), key)
                ? StatusCodes.Status200OK
                : StatusCodes.Status401Unauthorized;
            return Task.CompletedTask;
        }));

        // Load before listening, so that an answer means the model is ready.
        try
        {
            await Engine.LoadModelAsync(app.Services, args, stop.Token);
            await app.StartAsync(stop.Token);
        }
        catch (OperationCanceledException) when (stop.IsCancellationRequested)
        {
            return 0;
        }
        catch (Exception error)
        {
            // The exception's type names a want of memory where its message may not (ModelDoesNotFitException,
            // OutOfMemoryException); DanyWhere reads this line for it (danywhere-core's memory_shortage).
            Console.Error.WriteLine($"danywhere-llm-host: cannot serve {args.Model}: {error.GetType().Name}: {error.Message}");
            return 1;
        }

        Console.Error.WriteLine($"danywhere-llm-host: serving '{args.ModelName}' on {string.Join(", ", app.Urls)}");
        // The port Kestrel took for port 0, for DanyWhere: the only line on standard output, from the process it started.
        string? portLine = Readiness.PortLine(app.Urls);
        if (portLine is null)
        {
            Console.Error.WriteLine("danywhere-llm-host: cannot tell the port it listens on");
            return 1;
        }

        Console.Out.WriteLine(portLine);
        Console.Out.Flush();
        await app.WaitForShutdownAsync(stop.Token);
        return 0;
    }

    /// <summary>
    /// Stops when standard input reaches its end, which happens when the parent process is gone and the pipe closes. Loading may not
    /// notice the cancellation at once (kernel compilation), so the process ends after a grace period whatever it is doing.
    /// </summary>
    private static void ExitWhenStdinCloses(Stream input, CancellationTokenSource stop) => StandardInput.WhenClosed(input, () =>
    {
        Console.Error.WriteLine("danywhere-llm-host: stdin closed, stopping");
        stop.Cancel();
        Thread.Sleep(TimeSpan.FromSeconds(StdinExitGraceSeconds));
        Environment.Exit(0);
    });

    /// <summary>
    /// The server's defaults plus an answer limit for requests that set none: 2048 tokens, so that a model that runs away stops.
    /// DanyWhere's post-processing sets its own <c>max_tokens</c>, which grows with the dictation from these 2048 up to the context
    /// (<c>llm_timeouts::local_answer_limit</c>, whose tests read the number here); Sharplight cuts it to what the context leaves
    /// after the prompt. So there is no <c>MaxTokensLimit</c> here: it would cut a long dictation's answer again, and a test in
    /// <c>llm_timeouts</c> checks that this file sets none.
    /// </summary>
    private sealed class RequestDefaults : IModelEndpointResolver
    {
        private static readonly SharplightRequestDefaults Defaults = new() { MaxTokens = 2048 };

        public ValueTask<SharplightRequestContext> ResolveAsync(HttpContext http, ApiKeyValidationResult authentication, CancellationToken cancellationToken)
        {
            ArgumentNullException.ThrowIfNull(authentication);
            return ValueTask.FromResult(new SharplightRequestContext
            {
                Scope = authentication.Scope,
                Principal = authentication.Principal,
                Defaults = Defaults,
            });
        }
    }
}

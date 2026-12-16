// danywhere-llm-host: runs one local GGUF chat model with Sharplight (https://github.com/infernitytech/sharplight) and serves
// DanyWhere's post-processing requests over the OpenAI API. DanyWhere starts it per model
// (src-tauri/src/local_llm), with a fresh API key as the first line of standard input; it takes a free port itself and names it
// on standard output (Readiness). With --prepare it only loads the model once, so that the kernels are compiled before the first
// post-processing. The command line is in HostArguments.Usage.

using System.Reflection;
using DanyWhere.LlmHost;
using Sharplight.Llm;

bool preparing = args.Contains("--prepare");
if (preparing)
{
    Preparation.TakeOverConsole();
}

HostArguments arguments;
try
{
    arguments = HostArguments.Parse(args);
}
catch (ArgumentException error)
{
    Console.Error.WriteLine($"danywhere-llm-host: {error.Message}");
    Console.Error.WriteLine(HostArguments.Usage);
    return preparing ? Preparation.Fail(Preparation.InvalidCommandLine, "usage", error.Message) : 2;
}

string sharplight = typeof(LlmModel).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion ?? "?";
if (arguments.Version)
{
    Console.Out.WriteLine($"danywhere-llm-host (Sharplight {sharplight})");
    return 0;
}

if (arguments.Prepare)
{
    return await Preparation.RunAsync(arguments, sharplight);
}

var storage = Engine.UseOwnStorage();
if (arguments.Recommend)
{
    try
    {
        return await Recommending.RunAsync(arguments, storage, sharplight);
    }
    catch (Exception error)
    {
        Console.Error.WriteLine($"danywhere-llm-host: cannot describe this computer: {error.Message}");
        return 1;
    }
}

if (arguments.PlanFit)
{
    try
    {
        return await Engine.PlanFitAsync(arguments, storage);
    }
    catch (Exception error)
    {
        Console.Error.WriteLine($"danywhere-llm-host: cannot plan {arguments.Model}: {error.Message}");
        return 1;
    }
}

// Serving: the key comes first, on standard input, before the model is loaded; the rest of the input is the parent's lifeline.
var input = Console.OpenStandardInput();
string? key = StandardInput.ReadKey(input);
if (key is null)
{
    Console.Error.WriteLine("danywhere-llm-host: no key: serving needs the key as the first line of standard input");
    return 2;
}

Console.Error.WriteLine($"danywhere-llm-host: Sharplight {sharplight}, storage {storage.Root}");
return await Server.RunAsync(arguments, storage, key, input);

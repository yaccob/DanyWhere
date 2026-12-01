// danywhere-llm-host: runs one local GGUF chat model with Sharplight (https://github.com/infernitytech/sharplight) and serves
// DanyWhere's post-processing requests over the OpenAI API, as llama-server does on Apple silicon. DanyWhere starts it per model
// (src-tauri/src/local_llm), with a fresh port and API key; the command line is in HostArguments.Usage.

using System.Reflection;
using DanyWhere.LlmHost;
using Sharplight.Llm;

HostArguments arguments;
try
{
    arguments = HostArguments.Parse(args);
}
catch (ArgumentException error)
{
    Console.Error.WriteLine($"danywhere-llm-host: {error.Message}");
    Console.Error.WriteLine(HostArguments.Usage);
    return 2;
}

string sharplight = typeof(LlmModel).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion ?? "?";
if (arguments.Version)
{
    Console.Out.WriteLine($"danywhere-llm-host (Sharplight {sharplight})");
    return 0;
}

var storage = Engine.UseOwnStorage();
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

Console.Error.WriteLine($"danywhere-llm-host: Sharplight {sharplight}, storage {storage.Root}");
return await Server.RunAsync(arguments, storage);

using Sharplight.AspNetCore;
using Sharplight.Llm;

namespace DanyWhere.LlmHost;

/// <summary>How the server samples for requests that set no sampling fields (DanyWhere's set none).</summary>
internal static class Sampling
{
    /// <summary>The temperature DanyWhere's post-processing was measured with: what Sharplight's own <c>serve</c> used.</summary>
    internal const float Temperature = 0.7f;

    /// <summary>
    /// Sets the temperature over the model's recommended sampling (Sharplight #1407, #1409: <c>generation_config.json</c>, a GGUF's
    /// <c>general.sampling.*</c>, else llama.cpp's top-k 40, top-p 0.95, min-p 0.05), so that its top-k, top-p and min-p stay. Up to
    /// Sharplight 0.6.0-alpha.639 the helper set <c>DefaultSampling</c>, whose unset fields are <see cref="SamplingOptions"/>' own (top-k 0,
    /// top-p 1, min-p 0): the whole vocabulary at temperature 0.7, which lets a rare token through every few hundred tokens.
    /// </summary>
    public static void Apply(SharplightServerOptions server)
    {
        ArgumentNullException.ThrowIfNull(server);
        server.DefaultSampling = null;
        server.SamplingOverrides = new SamplingDefaults { Temperature = Temperature };
    }
}

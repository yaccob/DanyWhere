using Sharplight.AspNetCore;
using Sharplight.Llm;
using Xunit;

namespace DanyWhere.LlmHost.Tests;

/// <summary>
/// How the helper samples DanyWhere's requests, which set no sampling fields: at the temperature the post-processing was measured with,
/// and otherwise with what the model's release recommends (Sharplight #1407, #1409), not over the whole vocabulary.
/// </summary>
public sealed class SamplingTests
{
    private static SharplightServerOptions Configured()
    {
        var server = new SharplightServerOptions();
        Sampling.Apply(server);
        return server;
    }

    /// <summary>
    /// A fixed <c>DefaultSampling</c> replaces the model's recommended sampling as a whole: its unset fields are <see cref="SamplingOptions"/>'
    /// own (top-k 0, top-p 1, min-p 0), which samples the whole vocabulary and lets rare tokens through every few hundred tokens.
    /// </summary>
    [Fact]
    public void The_model_s_recommended_sampling_is_not_replaced()
        => Assert.Null(Configured().DefaultSampling);

    /// <summary>Only the temperature is DanyWhere's: 0.7, as measured since 2026-12-01.</summary>
    [Fact]
    public void Only_the_temperature_is_set_over_the_model_s_sampling()
        => Assert.Equal(new SamplingDefaults { Temperature = 0.7f }, Configured().SamplingOverrides);

    /// <summary>
    /// What a request of DanyWhere's samples with, for a model whose release recommends top-k 64 and top-p 0.95 (Gemma 4's
    /// <c>generation_config.json</c>): those cuts stay, the temperature is 0.7. Computed as Sharplight's server context does it
    /// (<c>SharplightServerContext.DefaultSampling</c>: the overrides over <c>DefaultSampling</c>, else over the recommended sampling over the fallback).
    /// </summary>
    [Fact]
    public void A_model_s_recommended_cuts_stay_and_the_temperature_is_0_7()
    {
        var server = Configured();
        var recommended = new SamplingDefaults { Temperature = 1.0f, TopK = 64, TopP = 0.95f };
        var start = server.DefaultSampling ?? recommended.Over(SamplingDefaults.Fallback);
        var sampling = server.SamplingOverrides?.Over(start) ?? start;

        Assert.Equal(0.7f, sampling.Temperature);
        Assert.Equal(64, sampling.TopK);
        Assert.Equal(0.95f, sampling.TopP);
        Assert.Equal(0.05f, sampling.MinP);
    }
}

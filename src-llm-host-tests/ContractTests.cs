using Xunit;

namespace DanyWhere.LlmHost.Tests;

/// <summary>
/// The arguments DanyWhere starts the helper with (<c>Contract/</c>, one argument per line; DanyWhere's tests in
/// <c>src-tauri/src/local_llm</c> check that it builds exactly these): the helper accepts them and reads them as DanyWhere means them.
/// </summary>
public sealed class ContractTests : IDisposable
{
    /// <summary>An empty file in place of the contract's made-up model path, where the helper checks that the model exists.</summary>
    private readonly string _model = Path.Combine(Path.GetTempPath(), $"danywhere-llm-host-contract-{Guid.NewGuid():N}.gguf");

    public ContractTests() => File.WriteAllBytes(_model, []);

    public void Dispose() => File.Delete(_model);

    private static string[] Contract(string use) => File.ReadAllLines(Path.Combine(AppContext.BaseDirectory, "Contract", $"{use}.args.txt"));

    /// <summary>The contract's arguments with the model replaced by an existing file.</summary>
    private string[] WithModel(string use)
    {
        string[] args = Contract(use);
        int model = Array.IndexOf(args, "--model");
        Assert.True(model >= 0 && model + 1 < args.Length, $"{use}: no --model");
        args[model + 1] = _model;
        return args;
    }

    [Fact]
    public void DanyWhere_serves_a_model_only_on_this_computer_on_a_port_the_helper_takes_and_ends_with_its_standard_input()
    {
        var parsed = HostArguments.Parse(WithModel("serve"));

        Assert.False(parsed.Prepare || parsed.PlanFit || parsed.Recommend || parsed.Version);
        Assert.Equal(_model, parsed.Model);
        // Port 0: the helper takes a free port itself and names it on standard output (Readiness); the key comes over standard
        // input, in no argument (StandardInputTests).
        Assert.Equal("http://127.0.0.1:0", parsed.Listen);
        Assert.DoesNotContain(Contract("serve"), arg => arg.Contains("key", StringComparison.OrdinalIgnoreCase));
        // DanyWhere unloads the model itself, by ending this helper once it wasn't used for its idle time
        // (src-tauri/src/local_llm/server/idle.rs): the helper never unloads it on its own, so the app knows at every moment
        // whether the model is loaded.
        Assert.Equal(0, parsed.IdleTimeoutSeconds);
        Assert.True(parsed.ExitOnStdinEof);
        Assert.Equal("auto", parsed.Device);
        Assert.Equal(!OperatingSystem.IsMacOS(), parsed.CpuOffload);
    }

    [Fact]
    public void DanyWhere_prepares_a_model_without_a_port_and_ends_with_its_standard_input()
    {
        var parsed = HostArguments.Parse(Contract("prepare"));

        Assert.True(parsed.Prepare);
        Assert.Equal("/data/models/llm/m.gguf", parsed.Model);
        Assert.Null(parsed.Listen);
        Assert.True(parsed.ExitOnStdinEof);
    }

    [Fact]
    public void DanyWhere_plans_a_model_s_fit()
    {
        var parsed = HostArguments.Parse(WithModel("plan-fit"));

        Assert.True(parsed.PlanFit);
        Assert.Equal(_model, parsed.Model);
        Assert.Equal("auto", parsed.Device);
    }

    /// <summary>
    /// The kernels a preparation compiles, and the memory a plan counts, depend on every load option: serving, preparing and planning
    /// must load alike (<c>Engine.AddHostedModel</c>, <c>server::load_options</c>).
    /// </summary>
    [Fact]
    public void Serving_preparing_and_planning_load_alike()
    {
        var loads = new[] { HostArguments.Parse(WithModel("serve")), HostArguments.Parse(Contract("prepare")), HostArguments.Parse(WithModel("plan-fit")) }
            .Select(parsed => (parsed.Context, parsed.Slots, parsed.KvTokens, parsed.KvType, parsed.Device, parsed.CpuOffload))
            .Distinct()
            .ToList();

        var load = Assert.Single(loads);
        Assert.Equal((8192, 1, 8192L, "q8_0"), (load.Context, load.Slots, load.KvTokens, load.KvType));
    }

    [Fact]
    public void DanyWhere_asks_for_a_recommendation_with_candidates_the_helper_reads()
    {
        var parsed = HostArguments.Parse(Contract("recommend"));

        Assert.True(parsed.Recommend);
        Assert.Equal("/m/llm", parsed.ModelsDir);
        Assert.NotNull(parsed.Candidates);

        var candidates = Recommending.ParseCandidates(parsed.Candidates);
        Assert.Equal(2, candidates.Count);
        Assert.Equal(
            ("gemma-4-12b", "gemma", 6_975_879_296L, 8_424_914_374L, false),
            (candidates[0].Id, candidates[0].Family, candidates[0].DownloadBytes, candidates[0].MemoryBytes, candidates[0].MemoryIncludesContext));
        Assert.Equal(
            ("schein-zu-viel-speicher", "test", 20_000_000_000L, 64_000_000_000L, true),
            (candidates[1].Id, candidates[1].Family, candidates[1].DownloadBytes, candidates[1].MemoryBytes, candidates[1].MemoryIncludesContext));
    }
}

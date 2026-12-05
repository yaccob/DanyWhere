using System.Text.RegularExpressions;
using Xunit;

namespace DanyWhere.LlmHost.Tests;

/// <summary>The helper's command line as <see cref="HostArguments.Parse"/> reads it and as <see cref="HostArguments.Usage"/> describes it.</summary>
public sealed partial class HostArgumentsTests : IDisposable
{
    /// <summary>Every option the parser knows, 17 in all: the contract the usage text describes.</summary>
    private static readonly string[] Options =
    [
        "--model", "--listen", "--api-key", "--ctx", "--slots", "--kv-tokens", "--kv-type", "--idle-timeout", "--provider",
        "--cpu-offload", "--exit-on-stdin-eof", "--prepare", "--plan-fit", "--recommend", "--models-dir", "--candidates", "--version",
    ];

    /// <summary>An empty file: serving and planning only check that the model exists.</summary>
    private readonly string _model = Path.Combine(Path.GetTempPath(), $"danywhere-llm-host-tests-{Guid.NewGuid():N}.gguf");

    public HostArgumentsTests() => File.WriteAllBytes(_model, []);

    public void Dispose() => File.Delete(_model);

    private string[] Serve(params string[] more) => ["--model", _model, "--listen", "http://127.0.0.1:54321", "--api-key", "k3y", .. more];

    private static ArgumentException Refused(params string[] args) => Assert.Throws<ArgumentException>(() => HostArguments.Parse(args));

    [Fact]
    public void Serving_needs_the_model_the_address_and_the_key_and_defaults_to_how_DanyWhere_starts_it()
    {
        var parsed = HostArguments.Parse(Serve());

        Assert.Equal(_model, parsed.Model);
        Assert.Equal(Path.GetFileNameWithoutExtension(_model), parsed.ModelName);
        Assert.Equal("http://127.0.0.1:54321", parsed.Listen);
        Assert.Equal("k3y", parsed.ApiKey);
        Assert.Equal(8192, parsed.Context);
        Assert.Equal(2, parsed.Slots);
        Assert.Equal(8192, parsed.KvTokens);
        Assert.Equal("q8_0", parsed.KvType);
        Assert.Equal(1800, parsed.IdleTimeoutSeconds);
        Assert.Equal("auto", parsed.Device);
        Assert.Equal(!OperatingSystem.IsMacOS(), parsed.CpuOffload);
        Assert.False(parsed.ExitOnStdinEof);
        Assert.False(parsed.Prepare || parsed.PlanFit || parsed.Recommend || parsed.Version);
    }

    [Fact]
    public void Every_load_option_takes_its_value()
    {
        var parsed = HostArguments.Parse(Serve(
            "--ctx", "4096", "--slots", "1", "--kv-tokens", "0", "--kv-type", "f16", "--idle-timeout", "0", "--exit-on-stdin-eof"));

        Assert.Equal(4096, parsed.Context);
        Assert.Equal(1, parsed.Slots);
        Assert.Equal(0, parsed.KvTokens);
        Assert.Equal("f16", parsed.KvType);
        Assert.Equal(0, parsed.IdleTimeoutSeconds);
        Assert.True(parsed.ExitOnStdinEof);
    }

    [Fact]
    public void A_later_option_replaces_an_earlier_one()
        => Assert.Equal(2048, HostArguments.Parse(Serve("--ctx", "1024", "--ctx", "2048")).Context);

    [Theory]
    [InlineData("auto", "auto")]
    [InlineData("cpu", "cpu")]
    [InlineData("metal", "metal:0")]
    [InlineData("vulkan", "vulkan:0")]
    public void A_provider_names_the_device_as_Sharplight_s_hosting_takes_it(string provider, string device)
        => Assert.Equal(device, HostArguments.Parse(Serve("--provider", provider)).Device);

    [Theory]
    [InlineData("on", true)]
    [InlineData("off", false)]
    public void The_cpu_offload_is_switched_by_on_and_off(string value, bool offload)
        => Assert.Equal(offload, HostArguments.Parse(Serve("--cpu-offload", value)).CpuOffload);

    [Theory]
    [InlineData("--ctx", "256")]
    [InlineData("--ctx", "1048576")]
    [InlineData("--slots", "1")]
    [InlineData("--slots", "64")]
    [InlineData("--kv-tokens", "0")]
    [InlineData("--kv-tokens", "16777216")]
    [InlineData("--idle-timeout", "0")]
    [InlineData("--idle-timeout", "2147483648")]
    public void A_number_at_its_limit_is_accepted(string option, string value)
        => HostArguments.Parse(Serve(option, value));

    [Theory]
    [InlineData("--ctx", "255")]
    [InlineData("--ctx", "1048577")]
    [InlineData("--ctx", "-1")]
    [InlineData("--ctx", "+8192")]
    [InlineData("--ctx", " 8192")]
    [InlineData("--ctx", "8k")]
    [InlineData("--ctx", "8192.0")]
    [InlineData("--ctx", "")]
    [InlineData("--slots", "0")]
    [InlineData("--slots", "65")]
    [InlineData("--kv-tokens", "16777217")]
    [InlineData("--idle-timeout", "-1")]
    [InlineData("--idle-timeout", "2147483649")]
    public void A_number_outside_its_range_or_not_whole_is_refused_by_its_option(string option, string value)
        => Assert.StartsWith($"{option} needs a whole number", Refused(Serve(option, value)).Message);

    [Theory]
    [InlineData("--kv-type", "q4_K")]
    [InlineData("--kv-type", "Q8_0")]
    [InlineData("--provider", "cuda")]
    [InlineData("--provider", "metal:0")]
    [InlineData("--provider", "Metal")]
    [InlineData("--cpu-offload", "yes")]
    [InlineData("--cpu-offload", "true")]
    public void A_choice_outside_its_list_is_refused_by_its_option(string option, string value)
        => Assert.StartsWith($"{option} must be one of", Refused(Serve(option, value)).Message);

    [Theory]
    [InlineData("--temperature")]
    [InlineData("--port")]
    [InlineData("-m")]
    [InlineData("model")]
    public void An_unknown_option_is_refused(string option)
        => Assert.Equal($"unknown option '{option}'", Refused(Serve(option, "1")).Message);

    [Theory]
    [InlineData("--model")]
    [InlineData("--listen")]
    [InlineData("--api-key")]
    [InlineData("--ctx")]
    [InlineData("--kv-type")]
    [InlineData("--provider")]
    [InlineData("--models-dir")]
    [InlineData("--candidates")]
    public void An_option_without_its_value_is_refused(string option)
        => Assert.Equal($"{option} needs a value", Refused(Serve(option)).Message);

    [Theory]
    [InlineData("--prepare", "--plan-fit")]
    [InlineData("--prepare", "--recommend")]
    [InlineData("--prepare", "--version")]
    [InlineData("--plan-fit", "--recommend")]
    [InlineData("--plan-fit", "--version")]
    [InlineData("--recommend", "--version")]
    public void The_modes_exclude_each_other(string one, string other)
        => Assert.Contains("exclude each other", Refused(Serve(one, other)).Message);

    [Fact]
    public void The_version_needs_nothing_else_and_looks_at_nothing_else()
    {
        Assert.True(HostArguments.Parse(["--version"]).Version);
        Assert.True(HostArguments.Parse(["--version", "--model", "/no/such/model.gguf"]).Version);
    }

    [Fact]
    public void A_recommendation_needs_the_models_folder_but_no_model()
    {
        Assert.Equal("--recommend needs --models-dir", Refused("--recommend").Message);
        Assert.Equal("--recommend needs --models-dir", Refused("--recommend", "--models-dir", "").Message);

        var parsed = HostArguments.Parse(["--recommend", "--models-dir", "/m/llm", "--provider", "cpu"]);
        Assert.True(parsed.Recommend);
        Assert.Equal("/m/llm", parsed.ModelsDir);
        Assert.Null(parsed.Candidates);
        Assert.Equal("cpu", parsed.Device);
        Assert.Equal("[]", HostArguments.Parse(["--recommend", "--models-dir", "/m/llm", "--candidates", "[]"]).Candidates);
    }

    [Fact]
    public void Serving_needs_the_address_and_the_key()
    {
        const string message = "--listen and --api-key are required to serve";
        Assert.Equal(message, Refused("--model", _model).Message);
        Assert.Equal(message, Refused("--model", _model, "--listen", "http://127.0.0.1:1").Message);
        Assert.Equal(message, Refused("--model", _model, "--api-key", "k3y").Message);
        Assert.Equal(message, Refused("--model", _model, "--listen", "http://127.0.0.1:1", "--api-key", "").Message);
    }

    [Fact]
    public void Planning_and_preparing_need_neither_address_nor_key()
    {
        Assert.True(HostArguments.Parse(["--plan-fit", "--model", _model]).PlanFit);
        Assert.True(HostArguments.Parse(["--prepare", "--model", _model]).Prepare);
    }

    [Fact]
    public void Every_use_but_the_version_and_the_recommendation_needs_a_model()
    {
        Assert.Equal("--model is required", Refused().Message);
        Assert.Equal("--model is required", Refused("--listen", "http://127.0.0.1:1", "--api-key", "k3y").Message);
        Assert.Equal("--model is required", Refused("--plan-fit").Message);
        Assert.Equal("--model is required", Refused("--prepare", "--model", "").Message);
    }

    /// <summary>A missing model is a command line error, except for <c>--prepare</c>, which reports it with an exit code of its own.</summary>
    [Fact]
    public void A_missing_model_file_is_a_command_line_error_except_for_a_preparation()
    {
        const string missing = "/no/such/model.gguf";
        Assert.Equal($"model file not found: {missing}", Refused("--model", missing, "--listen", "http://127.0.0.1:1", "--api-key", "k").Message);
        Assert.Equal($"model file not found: {missing}", Refused("--plan-fit", "--model", missing).Message);
        Assert.Equal(missing, HostArguments.Parse(["--prepare", "--model", missing]).Model);
    }

    [Fact]
    public void The_usage_describes_exactly_the_options_the_parser_knows()
    {
        var described = OptionPattern().Matches(HostArguments.Usage).Select(match => match.Value).Distinct().Order().ToArray();
        Assert.Equal(Options.Order().ToArray(), described);
    }

    [Fact]
    public void The_parser_knows_every_option_of_the_list()
    {
        foreach (string option in Options)
        {
            var refused = Record.Exception(() => HostArguments.Parse(Serve(option, "1")));
            Assert.NotEqual($"unknown option '{option}'", refused?.Message);
        }
    }

    [GeneratedRegex("--[a-z][a-z-]*[a-z]")]
    private static partial Regex OptionPattern();
}

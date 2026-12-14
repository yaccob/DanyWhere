using System.Text.Json;
using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>What a load asks for (<see cref="LoadHead.Read"/>).</summary>
public sealed class LoadHeadTests
{
    private static LoadHead Read(string json)
    {
        using var request = JsonDocument.Parse(json);
        return LoadHead.Read(request.RootElement);
    }

    [Fact]
    public void A_load_with_its_model_alone_warms_its_live_path_up_at_the_processs_interval()
    {
        var head = Read("""{"model":"/models/nemotron.gguf"}""");
        Assert.Equal("/models/nemotron.gguf", head.Model);
        Assert.Equal("auto", head.Provider);
        Assert.True(head.Live);
        Assert.Null(head.UpdateMs);
    }

    [Fact]
    public void The_provider_and_the_live_path_are_read()
    {
        var head = Read("""{"model":"m.gguf","provider":"cpu","live":false}""");
        Assert.Equal("cpu", head.Provider);
        Assert.False(head.Live);
        Assert.True(Read("""{"model":"m.gguf","live":true}""").Live);
    }

    [Fact]
    public void The_update_interval_of_the_models_streams_is_read()
    {
        Assert.Equal<double?>(1040, Read("""{"model":"m.gguf","live":true,"update_ms":1040}""").UpdateMs);
        Assert.Equal<double?>(320.5, Read("""{"model":"m.gguf","update_ms":320.5}""").UpdateMs);
    }

    [Fact]
    public void A_field_that_is_null_counts_as_left_out()
    {
        var head = Read("""{"model":"m.gguf","provider":null,"live":null,"update_ms":null}""");
        Assert.Equal("auto", head.Provider);
        Assert.True(head.Live);
        Assert.Null(head.UpdateMs);
    }

    [Fact]
    public void A_field_a_later_app_adds_is_passed_over()
    {
        var head = Read("""{"model":"m.gguf","something_new":{"a":1}}""");
        Assert.Equal("m.gguf", head.Model);
        Assert.Null(head.UpdateMs);
    }

    [Theory]
    [InlineData("""{"model":"m.gguf","update_ms":0}""")]
    [InlineData("""{"model":"m.gguf","update_ms":-320}""")]
    [InlineData("""{"model":"m.gguf","update_ms":"1040"}""")]
    [InlineData("""{"model":"m.gguf","update_ms":true}""")]
    [InlineData("""{"model":"m.gguf","update_ms":[1040]}""")]
    public void An_update_interval_that_is_no_positive_number_is_refused(string json)
        => Assert.Throws<InvalidDataException>(() => Read(json));

    [Theory]
    [InlineData("""{}""")]
    [InlineData("""{"model":null}""")]
    [InlineData("""{"model":""}""")]
    [InlineData("""{"model":5}""")]
    [InlineData("""{"model":"m.gguf","provider":5}""")]
    [InlineData("""{"model":"m.gguf","live":"no"}""")]
    public void A_load_without_a_model_or_with_a_field_of_the_wrong_kind_is_refused(string json)
        => Assert.Throws<InvalidDataException>(() => Read(json));
}

using System.Text.Json;
using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>What a run of a whole recording asks for beside its number (<see cref="RunHead.Read"/>).</summary>
public sealed class RunHeadTests
{
    private static RunHead Read(string json)
    {
        using var request = JsonDocument.Parse(json);
        return RunHead.Read(request.RootElement);
    }

    [Fact]
    public void A_run_with_its_number_alone_asks_for_nothing_else()
    {
        var head = Read("""{"run":1}""");
        Assert.Null(head.Language);
        Assert.Empty(head.Vocabulary);
        Assert.False(head.Translate);
        Assert.False(head.Retry);
    }

    [Fact]
    public void The_language_is_read_and_an_empty_one_leaves_it_to_the_model()
    {
        Assert.Equal("de", Read("""{"run":1,"language":"de"}""").Language);
        Assert.Null(Read("""{"run":1,"language":""}""").Language);
    }

    [Fact]
    public void The_vocabulary_is_read_in_its_order()
    {
        var head = Read("""{"run":7,"language":"de","vocabulary":["Okonkwo","Brehmer","DanyWhere"]}""");
        Assert.Equal(["Okonkwo", "Brehmer", "DanyWhere"], head.Vocabulary);
        Assert.Equal("de", head.Language);
        Assert.Empty(Read("""{"run":7,"vocabulary":[]}""").Vocabulary);
    }

    [Fact]
    public void Translating_and_trying_again_are_read_each_by_itself()
    {
        var translating = Read("""{"run":2,"translate":true}""");
        Assert.True(translating.Translate);
        Assert.False(translating.Retry);

        var trying = Read("""{"run":2,"retry":true}""");
        Assert.False(trying.Translate);
        Assert.True(trying.Retry);

        var neither = Read("""{"run":2,"translate":false,"retry":false}""");
        Assert.False(neither.Translate);
        Assert.False(neither.Retry);
    }

    [Fact]
    public void A_field_that_is_null_counts_as_left_out()
    {
        var head = Read("""{"run":3,"language":null,"vocabulary":null,"translate":null,"retry":null}""");
        Assert.Null(head.Language);
        Assert.Empty(head.Vocabulary);
        Assert.False(head.Translate);
        Assert.False(head.Retry);
    }

    [Fact]
    public void A_field_a_later_app_adds_is_passed_over()
    {
        var head = Read("""{"run":4,"language":"en","something_new":{"a":1}}""");
        Assert.Equal("en", head.Language);
        Assert.Empty(head.Vocabulary);
    }

    [Theory]
    [InlineData("""{"run":5,"vocabulary":"Okonkwo"}""")]
    [InlineData("""{"run":5,"vocabulary":["Okonkwo",5]}""")]
    [InlineData("""{"run":5,"translate":"yes"}""")]
    [InlineData("""{"run":5,"retry":1}""")]
    [InlineData("""{"run":5,"language":5}""")]
    public void A_field_of_the_wrong_kind_is_refused_instead_of_run_without(string json)
        => Assert.Throws<InvalidDataException>(() => Read(json));
}

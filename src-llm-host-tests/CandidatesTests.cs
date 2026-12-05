using System.Text.Json;
using Xunit;

namespace DanyWhere.LlmHost.Tests;

/// <summary>
/// The candidates of <c>--recommend</c> as <see cref="Recommending.ParseCandidates"/> reads them. Its two exceptions are what
/// <c>Recommending.RunAsync</c> turns into exit code 2 ("invalid candidates"); anything else would end as exit code 1, "cannot
/// describe this computer".
/// </summary>
public sealed class CandidatesTests
{
    [Fact]
    public void Every_field_is_read_as_sent()
    {
        var candidates = Recommending.ParseCandidates(
            """[{"id":"gemma-4-12b","family":"gemma","download_bytes":6975879296,"memory_bytes":8424914374,"memory_includes_context":true}]""");

        var candidate = Assert.Single(candidates);
        Assert.Equal("gemma-4-12b", candidate.Id);
        Assert.Equal("gemma-4-12b", candidate.Name);
        Assert.Equal("text-generation", candidate.Kind);
        Assert.Equal("gemma", candidate.Family);
        Assert.Equal(6_975_879_296, candidate.DownloadBytes);
        Assert.Equal(8_424_914_374, candidate.MemoryBytes);
        Assert.True(candidate.MemoryIncludesContext);
    }

    [Theory]
    [InlineData("""[{"id":"a","download_bytes":1}]""")]
    [InlineData("""[{"id":"a","download_bytes":1,"family":null,"memory_bytes":null,"memory_includes_context":null}]""")]
    public void The_optional_fields_may_be_left_out_or_null(string json)
    {
        var candidate = Assert.Single(Recommending.ParseCandidates(json));
        Assert.Null(candidate.Family);
        Assert.Equal(0, candidate.MemoryBytes);
        Assert.False(candidate.MemoryIncludesContext);
    }

    [Fact]
    public void The_order_is_kept_and_ids_differ_by_case()
    {
        var candidates = Recommending.ParseCandidates("""[{"id":"b","download_bytes":2},{"id":"a","download_bytes":1},{"id":"A","download_bytes":3}]""");
        Assert.Equal(new[] { "b", "a", "A" }, candidates.Select(candidate => candidate.Id));
    }

    [Fact]
    public void Unknown_fields_are_ignored()
        => Assert.Single(Recommending.ParseCandidates("""[{"id":"a","download_bytes":1,"sha256":"00","url":"https://example.org"}]"""));

    [Fact]
    public void An_empty_list_is_no_error()
        => Assert.Empty(Recommending.ParseCandidates("[]"));

    [Theory]
    [InlineData("{}", "the candidates must be a JSON array")]
    [InlineData("null", "the candidates must be a JSON array")]
    [InlineData("[1]", "every candidate must be a JSON object")]
    [InlineData("""[{"download_bytes":1}]""", "a candidate has no id")]
    [InlineData("""[{"id":"","download_bytes":1}]""", "a candidate has no id")]
    [InlineData("""[{"id":" \t","download_bytes":1}]""", "a candidate has no id")]
    [InlineData("""[{"id":null,"download_bytes":1}]""", "a candidate has no id")]
    [InlineData("""[{"id":1,"download_bytes":1}]""", "id must be a string")]
    [InlineData("""[{"id":"a","download_bytes":1},{"id":"a","download_bytes":2}]""", "the candidate 'a' is listed twice")]
    [InlineData("""[{"id":"a"}]""", "the candidate 'a' has no download_bytes")]
    [InlineData("""[{"id":"a","download_bytes":null}]""", "the candidate 'a' has no download_bytes")]
    [InlineData("""[{"id":"a","download_bytes":0}]""", "the candidate 'a' downloads nothing")]
    [InlineData("""[{"id":"a","download_bytes":-1}]""", "download_bytes of 'a' must be a whole number of bytes, at least 0")]
    [InlineData("""[{"id":"a","download_bytes":1.5}]""", "download_bytes of 'a' must be a whole number of bytes, at least 0")]
    [InlineData("""[{"id":"a","download_bytes":"1"}]""", "download_bytes of 'a' must be a whole number of bytes, at least 0")]
    [InlineData("""[{"id":"a","download_bytes":18446744073709551615}]""", "download_bytes of 'a' must be a whole number of bytes, at least 0")]
    [InlineData("""[{"id":"a","download_bytes":1,"memory_bytes":-1}]""", "memory_bytes of 'a' must be a whole number of bytes, at least 0")]
    [InlineData("""[{"id":"a","download_bytes":1,"family":2}]""", "family must be a string")]
    [InlineData("""[{"id":"a","download_bytes":1,"memory_includes_context":"yes"}]""", "memory_includes_context of 'a' must be true or false")]
    [InlineData("""[{"id":"a","download_bytes":1,"memory_includes_context":1}]""", "memory_includes_context of 'a' must be true or false")]
    public void A_list_that_is_JSON_but_no_list_of_candidates_says_what_is_wrong(string json, string message)
        => Assert.Equal(message, Assert.Throws<FormatException>(() => Recommending.ParseCandidates(json)).Message);

    [Theory]
    [InlineData("")]
    [InlineData("not json")]
    [InlineData("[")]
    [InlineData("""[{"id":"a","download_bytes":1},]""")]
    [InlineData("""[{"id":"a","download_bytes":1} /* comment */]""")]
    [InlineData("""[] []""")]
    public void Text_that_is_not_JSON_is_refused_as_JSON(string text)
        => Assert.ThrowsAny<JsonException>(() => Recommending.ParseCandidates(text));

    /// <summary>
    /// Whatever the text, the parser fails only in the two ways <c>RunAsync</c> reports as invalid candidates, never with an error of
    /// Sharplight's candidate record or of the JSON reader that would end the helper as "cannot describe this computer".
    /// </summary>
    [Theory]
    [InlineData("""[{"id":"a\u0000b","download_bytes":1}]""")]
    [InlineData("""[{"id":"a","family":"","download_bytes":1}]""")]
    [InlineData("""[{"id":"a","download_bytes":9223372036854775807,"memory_bytes":9223372036854775807}]""")]
    [InlineData("""[{"id":"a","download_bytes":1,"memory_bytes":0,"memory_includes_context":true}]""")]
    [InlineData("""[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[[]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]""")]
    [InlineData("""{"id":"a","download_bytes":1}""")]
    [InlineData("﻿[]")]
    public void Odd_input_fails_only_as_invalid_candidates(string text)
    {
        var error = Record.Exception(() => Recommending.ParseCandidates(text));
        Assert.True(error is null or JsonException or FormatException, $"{error?.GetType().Name}: {error?.Message}");
    }

    [Fact]
    public void A_long_id_is_kept_whole()
        => Assert.Equal(new string('x', 10_000), Assert.Single(Recommending.ParseCandidates($$"""[{"id":"{{new string('x', 10_000)}}","download_bytes":1}]""")).Id);
}

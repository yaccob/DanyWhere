using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>The word lists' terms as a prompt that fits the decoder (<see cref="VocabularyPrompt.Fit"/>).</summary>
public sealed class VocabularyPromptTests
{
    /// <summary>A tokenizer that makes one token of every character, so that a budget is a length.</summary>
    private static int Characters(string text) => text.Length;

    private static string? Fit(int budget, params string[] terms) => VocabularyPrompt.Fit(terms, budget, Characters);

    [Fact]
    public void The_terms_are_joined_with_commas_in_their_order()
        => Assert.Equal("Okonkwo, Brehmer, DanyWhere", Fit(100, "Okonkwo", "Brehmer", "DanyWhere"));

    [Fact]
    public void A_list_that_is_too_long_loses_its_last_terms_and_keeps_its_first()
    {
        // " Okonkwo, Brehmer" has 17 characters: the most important terms are the first, and they stay.
        Assert.Equal("Okonkwo, Brehmer", Fit(17, "Okonkwo", "Brehmer", "DanyWhere"));
        Assert.Equal("Okonkwo", Fit(16, "Okonkwo", "Brehmer", "DanyWhere"));
    }

    [Fact]
    public void The_text_is_counted_as_the_recognizer_encodes_it_with_a_space_before_it()
    {
        var counted = new List<string>();
        string? prompt = VocabularyPrompt.Fit(["Okonkwo", "Brehmer"], 100, text =>
        {
            counted.Add(text);
            return text.Length;
        });
        Assert.Equal("Okonkwo, Brehmer", prompt);
        Assert.Equal([" Okonkwo", " Okonkwo, Brehmer"], counted);

        // "Okonkwo" has 7 characters and is 8 tokens with the space the recognizer puts before it.
        Assert.Null(Fit(7, "Okonkwo"));
        Assert.Equal("Okonkwo", Fit(8, "Okonkwo"));
    }

    [Fact]
    public void A_term_that_does_not_fit_ends_the_list_and_no_later_one_takes_its_place()
        => Assert.Equal("Mayr", Fit(12, "Mayr", "Hohenzollern-Sigmaringen", "Aylin"));

    [Fact]
    public void Empty_terms_are_left_out_and_the_others_lose_the_blanks_around_them()
        => Assert.Equal("Mayr, Aylin", Fit(100, "", " Mayr ", "   ", "Aylin\n"));

    [Fact]
    public void Without_a_term_that_fits_there_is_no_prompt()
    {
        Assert.Null(Fit(100));
        Assert.Null(Fit(100, "", "  "));
        Assert.Null(Fit(3, "Okonkwo", "Mayr"));
        Assert.Null(Fit(0, "Mayr"));
    }

    [Fact]
    public void Whispers_budget_is_what_its_decoder_keeps_of_a_prompt()
        => Assert.Equal((448 / 2) - 1, VocabularyPrompt.WhisperBudget);
}

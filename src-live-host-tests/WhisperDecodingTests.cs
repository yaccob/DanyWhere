using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>Which models get the settings that keep Whisper's text whole (<see cref="WhisperDecoding.For"/>). That they do keep it whole
/// is seen with the model only: scripts/ci/live-host-whisper-check.py.</summary>
public sealed class WhisperDecodingTests
{
    // Sharplight's SpeechKeys.TimestampBeginId, which Program.cs passes; this project has none of Sharplight's packages.
    private const string TimestampToken = "speech.timestamp_begin_token_id";

    private static Dictionary<string, object> Decoder(params (string Key, object Value)[] entries)
        => entries.ToDictionary(entry => entry.Key, entry => entry.Value);

    private static readonly Dictionary<string, object> Whisper = Decoder(("speech.start_token_id", 50258), ("speech.no_timestamps_token_id", 50364),
        (TimestampToken, 50365), ("speech.timestamp_step", 0.02f));

    [Fact]
    public void Whisper_is_decoded_with_timestamp_tokens()
        => Assert.True(WhisperDecoding.For(Whisper, TimestampToken).Timestamps);

    [Fact]
    public void For_Whisper_the_shortening_of_pauses_and_the_decoding_on_after_the_end_are_off()
        => Assert.Equal(
            new Dictionary<string, string> { ["SPEECH_COMPACT_SILENCE"] = "0", ["SPEECH_CONTINUE_END"] = "0" },
            WhisperDecoding.For(Whisper, TimestampToken).Switches);

    [Fact]
    public void A_decoder_without_timestamp_tokens_is_left_as_Sharplight_comes()
    {
        // Canary: the same architecture and prompt tokens, but no timestamps.
        var canary = WhisperDecoding.For(Decoder(("speech.start_token_id", 4), ("speech.end_token_id", 3)), TimestampToken);
        Assert.False(canary.Timestamps);
        Assert.Empty(canary.Switches);
    }

    [Fact]
    public void A_model_without_such_a_decoder_is_left_as_Sharplight_comes()
    {
        // Parakeet and Nemotron.
        var parakeet = WhisperDecoding.For(null, TimestampToken);
        Assert.False(parakeet.Timestamps);
        Assert.Empty(parakeet.Switches);
    }

    /// <summary>The bytes of a text over those of its zlib stream: how Sharplight measures a window's text
    /// (EncoderDecoderSpeechRecognizer.CompressionRatio).</summary>
    private static double Ratio(string text)
    {
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(text);
        using var compressed = new MemoryStream();
        using (var zlib = new System.IO.Compression.ZLibStream(compressed, System.IO.Compression.CompressionLevel.Optimal, leaveOpen: true))
        {
            zlib.Write(bytes);
        }

        return (double)bytes.Length / compressed.Length;
    }

    [Theory]
    [InlineData("And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country.", 3)]
    [InlineData("Bitte schick mir bis Freitag die Zahlen aus dem letzten Quartal, damit ich den Bericht fertig machen kann.", 3)]
    [InlineData("The meeting takes place on Tuesday in the large conference room.", 6)]
    [InlineData("Eins, zwei, drei, Test, Test.", 8)]
    public void A_sentence_said_again_and_again_in_one_window_is_no_loop(string sentence, int times)
        => Assert.InRange(Ratio(string.Join(" ", Enumerable.Repeat(sentence, times))), 1, WhisperDecoding.LoopRatio);

    [Theory]
    [InlineData("President Obama, ", 70)]
    [InlineData("Thank you. ", 70)]
    [InlineData("Vielen Dank. ", 55)]
    [InlineData("I'm going to go to the next one. ", 22)]
    public void A_text_that_fills_the_window_with_one_phrase_is_a_loop(string phrase, int times)
        => Assert.True(Ratio(string.Concat(Enumerable.Repeat(phrase, times))) > WhisperDecoding.LoopRatio);
}

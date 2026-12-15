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
}

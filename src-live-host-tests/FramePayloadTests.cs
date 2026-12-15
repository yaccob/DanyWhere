using System.Buffers.Binary;
using System.Text;
using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>How a request that carries a recording is split into its object and its samples (<see cref="FramePayload.Split"/>).</summary>
public sealed class FramePayloadTests
{
    private static byte[] Payload(string head, params float[] samples)
    {
        byte[] json = Encoding.UTF8.GetBytes(head);
        byte[] payload = new byte[sizeof(int) + json.Length + (samples.Length * sizeof(float))];
        BinaryPrimitives.WriteInt32LittleEndian(payload, json.Length);
        json.CopyTo(payload, sizeof(int));
        for (int i = 0; i < samples.Length; i++)
        {
            BinaryPrimitives.WriteSingleLittleEndian(payload.AsSpan(sizeof(int) + json.Length + (i * sizeof(float))), samples[i]);
        }

        return payload;
    }

    [Fact]
    public void The_object_and_the_samples_are_read_apart()
    {
        // Five bytes of object: the samples begin at an offset no float is aligned to.
        var (head, samples) = FramePayload.Split(Payload("""{"r":}""", 0.25f, -1f, 0.5f));
        Assert.Equal("""{"r":}""", Encoding.UTF8.GetString(head.Span));
        Assert.Equal([0.25f, -1f, 0.5f], samples);
    }

    [Fact]
    public void A_request_without_samples_has_none()
    {
        var (head, samples) = FramePayload.Split(Payload("""{"run":4}"""));
        Assert.Equal("""{"run":4}""", Encoding.UTF8.GetString(head.Span));
        Assert.Empty(samples);
    }

    [Fact]
    public void A_payload_shorter_than_its_length_field_is_refused()
        => Assert.Throws<InvalidDataException>(() => FramePayload.Split([1, 0]));

    [Fact]
    public void An_object_longer_than_the_payload_is_refused()
    {
        byte[] payload = Payload("""{"run":1}""");
        BinaryPrimitives.WriteInt32LittleEndian(payload, payload.Length);
        Assert.Throws<InvalidDataException>(() => FramePayload.Split(payload));
        BinaryPrimitives.WriteInt32LittleEndian(payload, -1);
        Assert.Throws<InvalidDataException>(() => FramePayload.Split(payload));
    }

    [Fact]
    public void Samples_that_are_no_whole_floats_are_refused()
    {
        byte[] payload = Payload("""{"run":1}""", 1f);
        Assert.Throws<InvalidDataException>(() => FramePayload.Split(payload[..^1]));
    }
}

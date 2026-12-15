using System.Buffers.Binary;
using System.Runtime.InteropServices;

namespace DanyWhere.LiveHost;

/// <summary>
/// The payload of a request that carries a recording ('I', laid out as 'R'): a 32-bit little-endian length, a JSON object of that
/// many bytes, then the recording as 32-bit float samples, 16 kHz mono.
/// </summary>
internal static class FramePayload
{
    /// <summary>Splits <paramref name="payload"/> into its JSON object and its samples.</summary>
    /// <exception cref="InvalidDataException">The payload is shorter than its length field, names more bytes for its object than it
    /// holds, or ends in bytes that are no whole 32-bit float.</exception>
    public static (ReadOnlyMemory<byte> Head, float[] Samples) Split(byte[] payload)
    {
        if (payload.Length < sizeof(int))
        {
            throw new InvalidDataException("request without a header");
        }

        int head = BinaryPrimitives.ReadInt32LittleEndian(payload);
        if (head < 0 || head > payload.Length - sizeof(int))
        {
            throw new InvalidDataException($"request with a header of {head} bytes in a payload of {payload.Length}");
        }

        int bytes = payload.Length - sizeof(int) - head;
        if (bytes % sizeof(float) != 0)
        {
            throw new InvalidDataException($"request with {bytes} bytes of samples, which are no whole 32-bit floats");
        }

        // The samples begin where the header ends, at any offset: copied as bytes, they need no alignment there.
        float[] samples = new float[bytes / sizeof(float)];
        payload.AsSpan(sizeof(int) + head, bytes).CopyTo(MemoryMarshal.AsBytes(samples.AsSpan()));
        return (new ReadOnlyMemory<byte>(payload, sizeof(int), head), samples);
    }
}

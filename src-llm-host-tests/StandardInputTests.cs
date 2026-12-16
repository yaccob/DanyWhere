using System.IO.Pipes;
using System.Text;
using Xunit;

namespace DanyWhere.LlmHost.Tests;

/// <summary>
/// The key of a start as the helper reads it: the first line of standard input, which DanyWhere writes right after the start
/// (<c>danywhere_llm::helper::hand_over</c>); and standard input after it as the parent's lifeline (<c>--exit-on-stdin-eof</c>).
/// </summary>
public sealed class StandardInputTests
{
    private static MemoryStream Input(string text) => new(Encoding.UTF8.GetBytes(text));

    [Theory]
    [InlineData("0123456789abcdef\n", "0123456789abcdef")]
    [InlineData("0123456789abcdef\r\n", "0123456789abcdef")]
    [InlineData("  k3y \n", "k3y")]
    [InlineData("k3y\nmore that is not the key\n", "k3y")]
    public void The_key_is_the_first_line(string input, string key)
        => Assert.Equal(key, StandardInput.ReadKey(Input(input)));

    [Theory]
    [InlineData("\n")]
    [InlineData("\r\n")]
    [InlineData("   \n")]
    public void An_empty_line_is_no_key(string input)
        => Assert.Null(StandardInput.ReadKey(Input(input)));

    [Fact]
    public void A_closed_input_without_a_line_is_no_key()
        => Assert.Null(StandardInput.ReadKey(Input("")));

    /// <summary>A line cut off by the input's end may be a key cut off: it is none.</summary>
    [Fact]
    public void A_line_the_input_closes_in_is_no_key()
        => Assert.Null(StandardInput.ReadKey(Input("0123456789abcdef")));

    [Fact]
    public void A_line_past_the_limit_is_no_key()
    {
        Assert.Equal(new string('a', StandardInput.MaxKeyBytes), StandardInput.ReadKey(Input(new string('a', StandardInput.MaxKeyBytes) + "\n")));
        Assert.Null(StandardInput.ReadKey(Input(new string('a', StandardInput.MaxKeyBytes + 1) + "\n")));
    }

    [Fact]
    public void Nothing_after_the_line_is_taken_from_the_input()
    {
        using var input = Input("k3y\nrest");
        Assert.Equal("k3y", StandardInput.ReadKey(input));
        Assert.Equal(4, input.Length - input.Position);
    }

    /// <summary>An input that fails as a broken pipe does is no key.</summary>
    [Fact]
    public void An_input_that_cannot_be_read_is_no_key()
        => Assert.Null(StandardInput.ReadKey(new FailingStream()));

    /// <summary>
    /// After the key the helper keeps reading its input, and ends once the parent is gone and the pipe closes: as without a key, so
    /// it never outlives DanyWhere.
    /// </summary>
    [Fact]
    public void After_the_key_the_input_s_end_still_ends_the_helper()
    {
        using var parent = new AnonymousPipeServerStream(PipeDirection.Out);
        using var child = new AnonymousPipeClientStream(PipeDirection.In, parent.ClientSafePipeHandle);
        parent.Write(Encoding.UTF8.GetBytes("k3y\n"));
        parent.Flush();

        Assert.Equal("k3y", StandardInput.ReadKey(child));
        using var closed = new ManualResetEventSlim();
        StandardInput.WhenClosed(child, closed.Set);
        Assert.False(closed.Wait(TimeSpan.FromMilliseconds(300)), "the input is still open");

        parent.Dispose();
        Assert.True(closed.Wait(TimeSpan.FromSeconds(5)), "the input closed");
    }

    /// <summary>A closed input during the wait for the key ends the wait.</summary>
    [Fact]
    public void A_parent_gone_before_the_key_ends_the_wait_without_one()
    {
        using var parent = new AnonymousPipeServerStream(PipeDirection.Out);
        using var child = new AnonymousPipeClientStream(PipeDirection.In, parent.ClientSafePipeHandle);
        var reading = Task.Run(() => StandardInput.ReadKey(child));
        parent.Dispose();
        Assert.True(reading.Wait(TimeSpan.FromSeconds(5)), "the wait ended");
        Assert.Null(reading.Result);
    }

    private sealed class FailingStream : Stream
    {
        public override bool CanRead => true;
        public override bool CanSeek => false;
        public override bool CanWrite => false;
        public override long Length => throw new NotSupportedException();
        public override long Position { get => throw new NotSupportedException(); set => throw new NotSupportedException(); }
        public override void Flush() { }
        public override int Read(byte[] buffer, int offset, int count) => throw new IOException("The pipe has been ended.");
        public override long Seek(long offset, SeekOrigin origin) => throw new NotSupportedException();
        public override void SetLength(long value) => throw new NotSupportedException();
        public override void Write(byte[] buffer, int offset, int count) => throw new NotSupportedException();
    }
}

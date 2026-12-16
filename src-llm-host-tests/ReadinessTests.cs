using Xunit;

namespace DanyWhere.LlmHost.Tests;

/// <summary>
/// How DanyWhere knows the helper it started is ready (<see cref="Readiness"/>): the port line on standard output, which DanyWhere
/// reads with <c>danywhere_llm::helper::port_of_line</c>, and the readiness question, which only the key opens.
/// </summary>
public sealed class ReadinessTests
{
    [Fact]
    public void The_port_line_names_the_port_Kestrel_took()
    {
        Assert.Equal("danywhere-llm-host port 54321", Readiness.PortLine(["http://127.0.0.1:54321"]));
        Assert.Equal("danywhere-llm-host port 54321", Readiness.PortLine(["not an address", "http://127.0.0.1:54321", "http://[::1]:1"]));
    }

    /// <summary>The line DanyWhere's tests read (<c>only_the_helper_s_port_line_names_a_port</c>): prefix, port, nothing else.</summary>
    [Fact]
    public void The_port_line_is_the_one_DanyWhere_reads()
        => Assert.Equal("danywhere-llm-host port ", Readiness.PortLinePrefix);

    [Fact]
    public void Without_an_address_with_a_port_there_is_no_port_line()
    {
        Assert.Null(Readiness.PortLine([]));
        Assert.Null(Readiness.PortLine(["not an address"]));
    }

    [Fact]
    public void Only_the_key_opens_the_readiness_question()
    {
        Assert.True(Readiness.Admits("Bearer k3y", "k3y"));
        Assert.False(Readiness.Admits(null, "k3y"));
        Assert.False(Readiness.Admits("", "k3y"));
        Assert.False(Readiness.Admits("Bearer ", "k3y"));
        Assert.False(Readiness.Admits("Bearer k3", "k3y"));
        Assert.False(Readiness.Admits("Bearer k3yy", "k3y"));
        Assert.False(Readiness.Admits("bearer k3y", "k3y"));
        Assert.False(Readiness.Admits("k3y", "k3y"));
        Assert.False(Readiness.Admits("Bearer ", ""));
    }
}

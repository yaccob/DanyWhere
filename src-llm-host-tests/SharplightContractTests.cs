using Sharplight.Hosting.Fit;
using Sharplight.Storage;
using Xunit;

namespace DanyWhere.LlmHost.Tests;

/// <summary>
/// Names of Sharplight's that reach DanyWhere as text, so that a new Sharplight pin which renames one compiles and still breaks the
/// app. These fail at the pin change, before any run with a model.
/// </summary>
public sealed class SharplightContractTests
{
    /// <summary>
    /// <c>--plan-fit</c> prints the verdict with <c>ToString()</c> (Engine.PlanFitAsync), and DanyWhere reads it by name
    /// (<c>fit::FitVerdict</c> in <c>src-tauri/src/local_llm/fit.rs</c>): a renamed or added value makes every plan unreadable, and
    /// DanyWhere then starts the model without knowing whether it fits.
    /// </summary>
    [Fact]
    public void The_fit_verdicts_are_the_four_DanyWhere_reads()
        => Assert.Equal(
            new[] { "DoesNotFit", "Fits", "FitsAfterUnloading", "NeedsOffload" },
            Enum.GetNames<FitVerdict>().Order(StringComparer.Ordinal));

    /// <summary>
    /// DanyWhere gives the helper its storage in this variable (<c>server::SHARPLIGHT_HOME_VAR</c> in
    /// <c>src-tauri/src/local_llm/server.rs</c>); under another name the compiled kernels would go to the helper's default folder, and
    /// DanyWhere's preparation marker would no longer describe what the server finds.
    /// </summary>
    [Fact]
    public void Sharplight_reads_its_storage_from_the_variable_DanyWhere_sets()
        => Assert.Equal("SHARPLIGHT_HOME", StorageLayout.HomeVariable);
}

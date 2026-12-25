# What UI Automation says of the element with the focus and of its parents, the way DanyWhere asks: does it have a text
# pattern, and how long is the selection it names? Run after the app's own presses, never before them: a browser or an
# Electron program builds its tree only once somebody asks.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
$element = [System.Windows.Automation.AutomationElement]::FocusedElement
$found = @()
for ($up = 0; $up -le 8 -and $element; $up++) {
  $now = $element.Current
  $one = [ordered]@{ up = $up; type = $now.ControlType.ProgrammaticName; class = $now.ClassName; name = "$($now.Name)"; password = $now.IsPassword }
  $pattern = $null
  if ($element.TryGetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern, [ref]$pattern)) {
    try {
      $ranges = @($pattern.GetSelection())
      $one.text_pattern = "$($pattern.SupportedTextSelection)"
      $one.selected = @($ranges | ForEach-Object { $_.GetText(-1).Length })
      $one.whole = $pattern.DocumentRange.GetText(-1).Length
    } catch { $one.text_pattern = "failed: $($_.Exception.Message)" }
  } else { $one.text_pattern = "none" }
  if ($element.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$pattern)) { $one.value = "$($pattern.Current.Value)".Length }
  $found += [pscustomobject]$one
  $element = $walker.GetParent($element)
}
ConvertTo-Json -Compress -Depth 4 -InputObject $found

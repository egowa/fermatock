# Reads names, control types and screen coordinates from the accessibility tree (UI Automation) of the app's windows. Read-only.
#   powershell -NoProfile -File tools/uia.ps1 <pid> [window handle ...]
# With window handles, only those windows are read. Otherwise finding the windows takes 15 seconds for every other
# program whose window is not responding.
param([int]$ProcId, [Parameter(ValueFromRemainingArguments = $true)][long[]]$Handles)
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::RootElement
$cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $ProcId)
if ($Handles) { $wins = $Handles | ForEach-Object { [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$_) } }
else { $wins = $root.FindAll([System.Windows.Automation.TreeScope]::Children, $cond) }
$out = @()
foreach ($w in $wins) {
  $all = $w.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
  foreach ($e in $all) {
    $r = $e.Current.BoundingRectangle
    if ($r.IsEmpty) { continue }
    $out += [pscustomobject]@{ name = $e.Current.Name; type = $e.Current.ControlType.ProgrammaticName; x = [int]$r.X; y = [int]$r.Y; w = [int]$r.Width; h = [int]$r.Height; enabled = $e.Current.IsEnabled; win = $w.Current.Name }
  }
}
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$out | ConvertTo-Json -Compress

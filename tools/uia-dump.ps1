# Writes the accessibility tree (UI Automation) of one app window as JSON: name, role, screen coordinates (physical pixels).
# Windows of other programs are not read (it takes a window handle and looks only below it).
param([Parameter(Mandatory=$true)][long]$Hwnd)
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$Hwnd)
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$out = @()
foreach ($e in $all) {
  try {
    $c = $e.Current
    $r = $c.BoundingRectangle
    if ($r.IsEmpty) { continue }
    $out += [pscustomobject]@{ name = $c.Name; type = $c.ControlType.ProgrammaticName; x = [int]$r.X; y = [int]$r.Y; w = [int]$r.Width; h = [int]$r.Height; off = $c.IsOffscreen; enabled = $c.IsEnabled }
  } catch {}
}
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$out | ConvertTo-Json -Compress

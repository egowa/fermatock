# Reads, in one app window, whether check boxes are on (TogglePattern) and which tabs and list rows are selected
# (SelectionItemPattern).
# Windows of other programs are not read.
param([Parameter(Mandatory=$true)][long]$Hwnd)
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$Hwnd)
$all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$out = @()
foreach ($e in $all) {
  try {
    $c = $e.Current
    if ($c.IsOffscreen) { continue }
    $t = $null; $s = $null
    $p = $null
    if ($e.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$p)) { $t = $p.Current.ToggleState.ToString() }
    $p = $null
    if ($e.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$p)) { $s = $p.Current.IsSelected }
    if ($t -ne $null -or $s -ne $null) {
      $out += [pscustomobject]@{ name = $c.Name; type = $c.ControlType.ProgrammaticName; toggle = $t; selected = $s; focusable = $c.IsKeyboardFocusable }
    }
  } catch {}
}
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$out | ConvertTo-Json -Compress

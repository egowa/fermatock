# Takt 창 하나에서 체크 상자의 켜짐(TogglePattern)과 탭·목록 줄의 선택(SelectionItemPattern)을 읽는다(5단계 접근성 점검).
# 다른 프로그램 창은 읽지 않는다.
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

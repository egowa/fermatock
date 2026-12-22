# 앱 창의 접근성 트리(UI Automation)에서 이름·종류·화면 좌표를 읽는다(읽기만 한다).
#   powershell -NoProfile -File tools/uia.ps1 <pid> [창 핸들 ...]
# 창 핸들을 주면 그 창만 바로 읽는다: 응답하지 않는 다른 프로그램의 창이 있으면 창 찾기가 15초씩 걸린다.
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

# Takt 창 하나의 접근성 트리(UI Automation)를 JSON으로 낸다: 이름, 역할, 화면 좌표(물리 픽셀).
# 다른 프로그램 창은 읽지 않는다(창 핸들을 받아 그 아래만 본다).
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

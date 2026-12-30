# Drives the real app on Windows: shows a code, presses the shortcut, clicks,
# and checks the clipboard. Run: windows.ps1 -App <exe> -Codes <png> -Out <dir>
# The picture must hold the codes listed in $spots, at those pixel positions.
param([string]$App, [string]$Codes, [string]$Out)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class Native {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
}
"@
[Native]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force $Out | Out-Null
$script:failures = 0

function Pause([int]$ms) {
  $until = (Get-Date).AddMilliseconds($ms)
  while ((Get-Date) -lt $until) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 15 }
}
function Check([bool]$ok, [string]$what) {
  if ($ok) { "PASS $what" } else { "FAIL $what"; $script:failures++ }
}
function Press([byte[]]$keys) {
  foreach ($k in $keys) { [Native]::keybd_event($k, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 20 }
  [array]::Reverse($keys)
  foreach ($k in $keys) { [Native]::keybd_event($k, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 20 }
}
function Shortcut { Press @(0x11, 0x12, 0x43) }  # Ctrl + Alt + C
function Click([int]$x, [int]$y) {
  [Windows.Forms.Cursor]::Position = New-Object Drawing.Point $x, $y
  Pause 80
  [Native]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40
  [Native]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}
function Drag([int]$left, [int]$top, [int]$right, [int]$bottom) {
  [Windows.Forms.Cursor]::Position = New-Object Drawing.Point $left, $top
  Pause 80
  [Native]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Pause 40
  foreach ($step in 1..10) {
    [Windows.Forms.Cursor]::Position = New-Object Drawing.Point ($left + ($right - $left) * $step / 10), ($top + ($bottom - $top) * $step / 10)
    Pause 30
  }
  [Native]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}
function Shot([string]$name) {
  $area = [Windows.Forms.SystemInformation]::VirtualScreen
  $picture = New-Object Drawing.Bitmap $area.Width, $area.Height
  $g = [Drawing.Graphics]::FromImage($picture)
  $g.CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
  $picture.Save("$Out/$name.png"); $g.Dispose(); $picture.Dispose()
}
function FrontProcess {
  $id = [uint32]0
  [Native]::GetWindowThreadProcessId([Native]::GetForegroundWindow(), [ref]$id) | Out-Null
  $id
}
function Until([scriptblock]$test, [int]$ms) {
  $clock = [Diagnostics.Stopwatch]::StartNew()
  while ($clock.ElapsedMilliseconds -lt $ms) { if (& $test) { break }; Pause 25 }
  $clock.ElapsedMilliseconds
}

$process = Start-Process $App -PassThru
Pause 5000
Shot "0-first-run"
Check (-not $process.HasExited) "app is running"

# Half size, so the picture fits a small screen.
$image = [Drawing.Image]::FromFile($Codes)
$form = New-Object Windows.Forms.Form
$form.Text = "Codes"; $form.StartPosition = "Manual"; $form.Location = "40,250"; $form.TopMost = $true
$form.ClientSize = New-Object Drawing.Size ($image.Width / 2), ($image.Height / 2)
$box = New-Object Windows.Forms.PictureBox
$box.Dock = "Fill"; $box.SizeMode = "StretchImage"; $box.Image = $image
$form.Controls.Add($box); $form.Show(); $form.Activate(); Pause 700
# Windows only lets a program take the front after a real click on it.
for ($try = 0; $try -lt 5 -and (FrontProcess) -ne $PID; $try++) {
    Click ($form.Left + 300) ($form.Top + 14); Pause 400
}
Check ((FrontProcess) -eq $PID) "the test window is in front"

$spots = @(
  @("https://example.com/qr?id=42", 184, 236), @("ABC-000123", 602, 282),
  @("AZTEC TICKET 7", 973, 284), @("PDF417 on screen", 1289, 314), @("small one", 1564, 326)
)
$first = $true
foreach ($spot in $spots) {
  $text, $x, $y = $spot
  $at = $box.PointToScreen((New-Object Drawing.Point ($x / 2), ($y / 2)))
  [Windows.Forms.Clipboard]::Clear()
  Shortcut
  $took = Until { (FrontProcess) -eq $process.Id } 3000
  Check ((FrontProcess) -eq $process.Id) "overlay opened in $took ms"
  Pause 900
  if ($first) { Shot "1-outlines" }
  Click $at.X $at.Y
  $took = Until { [Windows.Forms.Clipboard]::ContainsText() } 3000
  $got = [Windows.Forms.Clipboard]::GetText()
  Check ($got -ceq $text) "clicked '$text' -> '$got' in $took ms"
  Pause 400
  if ($first) { Shot "2-copied" }
  Check ((FrontProcess) -eq $PID) "focus went back (to $((Get-Process -Id (FrontProcess)).ProcessName))"
  $first = $false
}

# Opens the overlay, does something, and checks what ends up on the clipboard.
function Expect([string]$text, [string]$what, [scriptblock]$act) {
  [Windows.Forms.Clipboard]::Clear()
  Shortcut; Pause 1200
  & $act
  $took = Until { [Windows.Forms.Clipboard]::ContainsText() } 6000
  $got = [Windows.Forms.Clipboard]::GetText()
  Check ($got -ceq $text) "$what -> '$got' in $took ms"
  Pause 400
  Check ((FrontProcess) -eq $PID) "the overlay closed"
}
$empty = $box.PointToScreen((New-Object Drawing.Point 880, 20))
$text, $x, $y = $spots[2]
$at = $box.PointToScreen((New-Object Drawing.Point ($x / 2), ($y / 2)))
Expect $text "drew a box" { Drag ($at.X - 60) ($at.Y - 60) ($at.X + 60) ($at.Y + 60) }
Expect $text "clicked elsewhere while still looking" { Click $empty.X $empty.Y; Pause 300; Click $at.X $at.Y }

# Not seen when the overlay opens; only a click there finds it.
$blurry = [Drawing.Image]::FromFile((Join-Path $PSScriptRoot "blurry.png"))
$size = $form.ClientSize
$box.SizeMode = "Normal"; $box.Image = $blurry
$form.ClientSize = $blurry.Size; Pause 500
$at = $box.PointToScreen((New-Object Drawing.Point ($blurry.Width / 2), ($blurry.Height / 2)))
Expect "LOOK-CLOSER-1" "clicked a blurry code" { Click $at.X $at.Y }
$box.SizeMode = "StretchImage"; $box.Image = $image
$form.ClientSize = $size; Pause 500

[Windows.Forms.Clipboard]::SetText("untouched")
Shortcut; Pause 900
$clock = [Diagnostics.Stopwatch]::StartNew()
Click $empty.X $empty.Y; Pause 600
Shot "3-reading"
# The message for a miss is red, near the top middle of the screen.
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$dot = New-Object Drawing.Bitmap 1, 1; $pen = [Drawing.Graphics]::FromImage($dot)
Until {
  $pen.CopyFromScreen([int]($screen.Width / 2 - 100), 62, 0, 0, $dot.Size)
  $c = $dot.GetPixel(0, 0); $c.R -gt 100 -and $c.G -lt 90 -and $c.B -lt 70
} 8000 | Out-Null
Check ($clock.ElapsedMilliseconds -lt 7000) "told about the miss after $($clock.ElapsedMilliseconds) ms"
Shot "4-miss"
Check ((FrontProcess) -eq $process.Id) "a miss keeps the overlay open"
Press @(0x1B); Pause 500
Check ((FrontProcess) -eq $PID) "Esc closes the overlay"
Check ([Windows.Forms.Clipboard]::GetText() -ceq "untouched") "a miss leaves the clipboard alone"

$form.Close(); Stop-Process $process
if ($script:failures) { "$script:failures FAILED"; exit 1 } else { "ALL PASSED" }

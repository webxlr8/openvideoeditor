# Captures a rectangle of the screen, given in physical pixels relative to the client area of process -Id's main
# window, and prints one JSON line: the screen rectangle, the number of distinct colours (4 bits per channel) on a
# sample grid, and a 16x16 grid of mean colours (for comparing two captures). With -Save the capture is kept as PNG.
# Used by the app e2e flow that checks the viewer layering candidates on the real screen (what WebDriver cannot see:
# a native surface under or over the web view).
param(
  [Parameter(Mandatory = $true)][int]$Id,
  [Parameter(Mandatory = $true)][int]$X,
  [Parameter(Mandatory = $true)][int]$Y,
  [Parameter(Mandatory = $true)][int]$W,
  [Parameter(Mandatory = $true)][int]$H,
  [string]$Save
)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ClientPt {
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X; public int Y; }
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[void][ClientPt]::SetProcessDPIAware()

$p = Get-Process -Id $Id -ErrorAction Stop
$hwnd = $p.MainWindowHandle
$pt = New-Object ClientPt+POINT
$pt.X = $X
$pt.Y = $Y
[void][ClientPt]::ClientToScreen($hwnd, [ref]$pt)

$bmp = New-Object System.Drawing.Bitmap $W, $H
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($pt.X, $pt.Y, 0, 0, (New-Object System.Drawing.Size $W, $H))
$g.Dispose()
if ($Save) { $bmp.Save($Save) }

$colours = New-Object System.Collections.Generic.HashSet[int]
$step = [Math]::Max(1, [Math]::Floor([Math]::Min($W, $H) / 64))
for ($yy = 0; $yy -lt $H; $yy += $step) {
  for ($xx = 0; $xx -lt $W; $xx += $step) {
    $c = $bmp.GetPixel($xx, $yy)
    [void]$colours.Add((($c.R -shr 4) -shl 8) -bor (($c.G -shr 4) -shl 4) -bor ($c.B -shr 4))
  }
}
$grid = @()
for ($gy = 0; $gy -lt 16; $gy++) {
  for ($gx = 0; $gx -lt 16; $gx++) {
    $r = 0; $gg = 0; $b = 0; $n = 0
    $x0 = [Math]::Floor($gx * $W / 16); $x1 = [Math]::Floor(($gx + 1) * $W / 16)
    $y0 = [Math]::Floor($gy * $H / 16); $y1 = [Math]::Floor(($gy + 1) * $H / 16)
    $sx = [Math]::Max(1, [Math]::Floor(($x1 - $x0) / 4)); $sy = [Math]::Max(1, [Math]::Floor(($y1 - $y0) / 4))
    for ($yy = $y0; $yy -lt $y1; $yy += $sy) {
      for ($xx = $x0; $xx -lt $x1; $xx += $sx) {
        $c = $bmp.GetPixel($xx, $yy); $r += $c.R; $gg += $c.G; $b += $c.B; $n++
      }
    }
    if ($n -eq 0) { $n = 1 }
    $grid += , @([Math]::Round($r / $n), [Math]::Round($gg / $n), [Math]::Round($b / $n))
  }
}
$bmp.Dispose()
[pscustomobject]@{ screen = @($pt.X, $pt.Y, $W, $H); colours = $colours.Count; grid = $grid } | ConvertTo-Json -Compress -Depth 4

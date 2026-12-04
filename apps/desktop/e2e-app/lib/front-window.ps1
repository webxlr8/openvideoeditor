# Brings the main window of process -Id to the front (restored, maximised, topmost while -Topmost is set) or, with
# -Release, takes topmost off again. Prints one line: "front=<true|false> pid=<foreground window's pid>".
# Used by the app e2e flows that measure frame times, which need a window that is in front and not occluded
# (Chromium throttles the frames of a hidden or occluded page).
# With -Minimize, minimises the window instead, so it loses the focus (a later call without it gives it back).
param([Parameter(Mandatory = $true)][int]$Id, [switch]$Release, [switch]$Minimize)

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class FrontWin {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
}
"@

$p = Get-Process -Id $Id -ErrorAction Stop
$h = $p.MainWindowHandle
if ($h -eq [IntPtr]::Zero) { Write-Output "front=false pid=0 (no main window)"; exit 1 }
$SWP = 0x0001 -bor 0x0002 -bor 0x0040 # no size, no move, show
if ($Minimize) {
  [void][FrontWin]::SetWindowPos($h, [IntPtr](-2), 0, 0, 0, 0, $SWP)
  [void][FrontWin]::ShowWindow($h, 6) # minimise
  Start-Sleep -Milliseconds 300
} elseif ($Release) {
  [void][FrontWin]::SetWindowPos($h, [IntPtr](-2), 0, 0, 0, 0, $SWP)
} else {
  [void][FrontWin]::ShowWindow($h, 9) # restore
  [void][FrontWin]::ShowWindow($h, 3) # maximise
  [void][FrontWin]::SetWindowPos($h, [IntPtr](-1), 0, 0, 0, 0, $SWP)
  [void](New-Object -ComObject WScript.Shell).AppActivate($Id)
  [void][FrontWin]::SetForegroundWindow($h)
  Start-Sleep -Milliseconds 300
}
$fg = [FrontWin]::GetForegroundWindow()
$fpid = 0
[void][FrontWin]::GetWindowThreadProcessId($fg, [ref]$fpid)
Write-Output "front=$($fpid -eq $Id) pid=$fpid"

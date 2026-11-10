# Puts a window at exact pixel bounds, without focusing it, so the port and
# Gryt's Electron client can be captured at the same size. -Client sizes the
# client area, which is what a browser viewport is; otherwise the visible frame.
#
#   powershell -ExecutionPolicy Bypass -File scripts/size.ps1 -Process gryt-desktop -Width 1600 -Height 900 -Client

param(
  [Parameter(Mandatory = $true)][string]$Process,
  [int]$X = 0,
  [int]$Y = 0,
  [Parameter(Mandatory = $true)][int]$Width,
  [Parameter(Mandatory = $true)][int]$Height,
  [switch]$Client
)

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Sz {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int attr, out RECT r, int size);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
}
"@

$proc = Get-Process -Name $Process -ErrorAction SilentlyContinue |
  Where-Object { $_.MainWindowHandle -ne 0 } |
  Select-Object -First 1
if (-not $proc) { Write-Error "no $Process window"; exit 1 }
$h = $proc.MainWindowHandle

function Inner {
  $r = New-Object Sz+RECT
  if ($Client) {
    $cr = New-Object Sz+RECT
    [void][Sz]::GetClientRect($h, [ref]$cr)
    $p = New-Object Sz+POINT
    [void][Sz]::ClientToScreen($h, [ref]$p)
    $r.Left = $p.X; $r.Top = $p.Y; $r.Right = $p.X + $cr.Right; $r.Bottom = $p.Y + $cr.Bottom
  } elseif ([Sz]::DwmGetWindowAttribute($h, 9, [ref]$r, 16) -ne 0) {
    [void][Sz]::GetWindowRect($h, [ref]$r)
  }
  $r
}

$outer = New-Object Sz+RECT
[void][Sz]::GetWindowRect($h, [ref]$outer)
$seen = Inner
$left = $seen.Left - $outer.Left
$top = $seen.Top - $outer.Top
$right = $outer.Right - $seen.Right
$bottom = $outer.Bottom - $seen.Bottom

# SWP_NOZORDER | SWP_NOACTIVATE: nothing comes to the front.
[void][Sz]::SetWindowPos($h, [IntPtr]::Zero, $X - $left, $Y - $top, $Width + $left + $right, $Height + $top + $bottom, 0x0014)
$seen = Inner
"$Process at $($seen.Left),$($seen.Top) $($seen.Right - $seen.Left)x$($seen.Bottom - $seen.Top)"

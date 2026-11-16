# Captures the gryt-desktop window to a PNG. Only that window: no screen
# recording, no input, nothing about anything else on the desktop.
#
#   powershell -ExecutionPolicy Bypass -File scripts/shot.ps1 shots/chat.png
#   powershell -ExecutionPolicy Bypass -File scripts/shot.ps1 shots/cmp/port.png -Client
#
# PrintWindow with PW_RENDERFULLCONTENT (2), which is the flag that works for
# a window drawn by the GPU rather than by GDI. Without it the capture comes
# back black. It draws from the window's outer corner, invisible resize border
# included, so the whole window is drawn and then cropped to what's wanted.
# -Client keeps only the client area, which is what a browser viewport is.

param(
  [Parameter(Mandatory = $true)][string]$Out,
  [string]$Process = "gryt-desktop",
  [switch]$Client
)

Add-Type -AssemblyName System.Drawing

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win {
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int attr, out RECT r, int size);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
}
"@

# Without this, on a scaled monitor the rects come back shrunk while PrintWindow
# draws at full size, and the crop keeps only the top-left of the window.
[void][Win]::SetProcessDPIAware()

$proc = Get-Process -Name $Process -ErrorAction SilentlyContinue |
  Where-Object { $_.MainWindowHandle -ne 0 } |
  Select-Object -First 1
if (-not $proc) { Write-Error "no $Process window"; exit 1 }
$h = $proc.MainWindowHandle

$outer = New-Object Win+RECT
[void][Win]::GetWindowRect($h, [ref]$outer)
# The visible frame by default: on Windows 10 and later the outer rect includes
# an invisible resize border, which would show up as a margin.
$want = New-Object Win+RECT
if ($Client) {
  $cr = New-Object Win+RECT
  [void][Win]::GetClientRect($h, [ref]$cr)
  $p = New-Object Win+POINT
  [void][Win]::ClientToScreen($h, [ref]$p)
  $want.Left = $p.X; $want.Top = $p.Y; $want.Right = $p.X + $cr.Right; $want.Bottom = $p.Y + $cr.Bottom
} elseif ([Win]::DwmGetWindowAttribute($h, 9, [ref]$want, 16) -ne 0) {
  $want = $outer
}
$ow = $outer.Right - $outer.Left
$oh = $outer.Bottom - $outer.Top
$w = $want.Right - $want.Left
$ht = $want.Bottom - $want.Top
if ($w -le 0 -or $ht -le 0) { Write-Error "window has no size"; exit 1 }

$full = New-Object System.Drawing.Bitmap $ow, $oh
$g = [System.Drawing.Graphics]::FromImage($full)
$dc = $g.GetHdc()
$ok = [Win]::PrintWindow($h, $dc, 2)
$g.ReleaseHdc($dc)
$g.Dispose()
if (-not $ok) { Write-Error "PrintWindow refused"; exit 1 }

$bmp = $full.Clone((New-Object System.Drawing.Rectangle ($want.Left - $outer.Left), ($want.Top - $outer.Top), $w, $ht), $full.PixelFormat)
$full.Dispose()
$dir = Split-Path -Parent $Out
if ($dir -and -not (Test-Path $dir)) { New-Item -ItemType Directory -Force $dir | Out-Null }
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "$Out ($w x $ht)"

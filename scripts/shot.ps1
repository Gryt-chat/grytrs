# Captures the gryt-desktop window to a PNG. Only that window: no screen
# recording, no input, nothing about anything else on the desktop.
#
#   powershell -ExecutionPolicy Bypass -File scripts/shot.ps1 shots/chat.png
#
# PrintWindow with PW_RENDERFULLCONTENT (2), which is the flag that works for
# a window drawn by the GPU rather than by GDI. Without it the capture comes
# back black.

param(
  [Parameter(Mandatory = $true)][string]$Out,
  [string]$Process = "gryt-desktop"
)

Add-Type -AssemblyName System.Drawing

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win {
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int attr, out RECT r, int size);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
}
"@

$proc = Get-Process -Name $Process -ErrorAction SilentlyContinue |
  Where-Object { $_.MainWindowHandle -ne 0 } |
  Select-Object -First 1
if (-not $proc) { Write-Error "no $Process window"; exit 1 }
$h = $proc.MainWindowHandle

# The extended frame bounds, not GetWindowRect: on Windows 10 and later the
# latter includes an invisible resize border, which shows up as a margin.
$r = New-Object Win+RECT
if ([Win]::DwmGetWindowAttribute($h, 9, [ref]$r, 16) -ne 0) {
  [void][Win]::GetWindowRect($h, [ref]$r)
}
$w = $r.Right - $r.Left
$ht = $r.Bottom - $r.Top
if ($w -le 0 -or $ht -le 0) { Write-Error "window has no size"; exit 1 }

$bmp = New-Object System.Drawing.Bitmap $w, $ht
$g = [System.Drawing.Graphics]::FromImage($bmp)
$dc = $g.GetHdc()
$ok = [Win]::PrintWindow($h, $dc, 2)
$g.ReleaseHdc($dc)
$g.Dispose()
if (-not $ok) { Write-Error "PrintWindow refused"; exit 1 }

$dir = Split-Path -Parent $Out
if ($dir -and -not (Test-Path $dir)) { New-Item -ItemType Directory -Force $dir | Out-Null }
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "$Out ($w x $ht)"

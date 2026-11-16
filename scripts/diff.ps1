# Compares two captures of the same size pixel by pixel. Writes the port, Gryt
# and a third panel where every differing pixel is magenta over a dimmed copy
# of Gryt, and prints how many differ.
#
#   powershell -ExecutionPolicy Bypass -File scripts/diff.ps1 shots/cmp/port.png shots/cmp/gryt.png shots/cmp/diff.png

param(
  [Parameter(Mandatory = $true)][string]$Port,
  [Parameter(Mandatory = $true)][string]$Gryt,
  [Parameter(Mandatory = $true)][string]$Out,
  # A channel difference at or under this is the same pixel: text antialiasing.
  [int]$Tolerance = 24
)

Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Drawing @"
using System;
using System.Drawing;
using System.Drawing.Imaging;
public static class Px {
  public static long Diff(Bitmap a, Bitmap b, Bitmap o, int tol) {
    int w = Math.Min(a.Width, b.Width), h = Math.Min(a.Height, b.Height);
    var ra = new Rectangle(0, 0, w, h);
    var da = a.LockBits(ra, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
    var db = b.LockBits(ra, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
    var dout = o.LockBits(ra, ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
    int n = w * h; var pa = new int[n]; var pb = new int[n]; var po = new int[n];
    System.Runtime.InteropServices.Marshal.Copy(da.Scan0, pa, 0, n);
    System.Runtime.InteropServices.Marshal.Copy(db.Scan0, pb, 0, n);
    long diff = 0;
    for (int i = 0; i < n; i++) {
      int x = pa[i], y = pb[i];
      int dr = Math.Abs(((x >> 16) & 255) - ((y >> 16) & 255));
      int dg = Math.Abs(((x >> 8) & 255) - ((y >> 8) & 255));
      int dbl = Math.Abs((x & 255) - (y & 255));
      if (dr > tol || dg > tol || dbl > tol) { diff++; po[i] = unchecked((int)0xFFFF00FF); }
      else { int g = (((y >> 16) & 255) + ((y >> 8) & 255) + (y & 255)) / 9; po[i] = unchecked((int)0xFF000000) | (g << 16) | (g << 8) | g; }
    }
    System.Runtime.InteropServices.Marshal.Copy(po, 0, dout.Scan0, n);
    a.UnlockBits(da); b.UnlockBits(db); o.UnlockBits(dout);
    return diff;
  }
}
"@

$a = [System.Drawing.Bitmap]::FromFile((Resolve-Path $Port))
$b = [System.Drawing.Bitmap]::FromFile((Resolve-Path $Gryt))
if ($a.Width -ne $b.Width -or $a.Height -ne $b.Height) {
  Write-Warning "sizes differ: port $($a.Width)x$($a.Height), gryt $($b.Width)x$($b.Height)"
}
$w = [Math]::Min($a.Width, $b.Width); $h = [Math]::Min($a.Height, $b.Height)
$d = New-Object System.Drawing.Bitmap $w, $h
$count = [Px]::Diff($a, $b, $d, $Tolerance)
$sheet = New-Object System.Drawing.Bitmap ($w * 3), $h
$g = [System.Drawing.Graphics]::FromImage($sheet)
$g.DrawImage($a, 0, 0, $w, $h); $g.DrawImage($b, $w, 0, $w, $h); $g.DrawImage($d, $w * 2, 0, $w, $h)
$sheet.Save((Join-Path (Get-Location) $Out))
$g.Dispose(); $a.Dispose(); $b.Dispose(); $d.Dispose(); $sheet.Dispose()
"{0} of {1} pixels differ ({2:P2})" -f $count, ($w * $h), ($count / ($w * $h))

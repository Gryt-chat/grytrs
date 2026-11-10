# The box around every pixel close to the colour at (SX, SY), searched inside a
# region, so an element's edges in a capture are measured rather than eyeballed.
#
#   powershell -ExecutionPolicy Bypass -File scripts/bounds.ps1 shots/cmp/port.png 150 148 0 100 400 120

param([string]$Image, [int]$SX, [int]$SY, [int]$X, [int]$Y, [int]$W, [int]$H, [int]$Tolerance = 12)
Add-Type -AssemblyName System.Drawing
$img = New-Object System.Drawing.Bitmap ((Resolve-Path $Image).Path)
$want = $img.GetPixel($SX, $SY)
$minX = [int]::MaxValue; $minY = [int]::MaxValue; $maxX = -1; $maxY = -1
for ($yy = $Y; $yy -lt [Math]::Min($Y + $H, $img.Height); $yy++) {
  for ($xx = $X; $xx -lt [Math]::Min($X + $W, $img.Width); $xx++) {
    $p = $img.GetPixel($xx, $yy)
    if ([Math]::Abs($p.R - $want.R) -le $Tolerance -and [Math]::Abs($p.G - $want.G) -le $Tolerance -and [Math]::Abs($p.B - $want.B) -le $Tolerance) {
      if ($xx -lt $minX) { $minX = $xx }; if ($xx -gt $maxX) { $maxX = $xx }
      if ($yy -lt $minY) { $minY = $yy }; if ($yy -gt $maxY) { $maxY = $yy }
    }
  }
}
$img.Dispose()
"colour #{0:x2}{1:x2}{2:x2}  x {3} y {4} w {5} h {6}" -f $want.R, $want.G, $want.B, $minX, $minY, ($maxX - $minX + 1), ($maxY - $minY + 1)

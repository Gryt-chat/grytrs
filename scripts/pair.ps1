# The same region of two captures side by side, for a close look:
#
#   powershell -ExecutionPolicy Bypass -File scripts/pair.ps1 shots/cmp/port.png shots/cmp/gryt.png shots/cmp/pair.png 0 0 400 450

param([string]$Port, [string]$Gryt, [string]$Out, [int]$X, [int]$Y, [int]$W, [int]$H)
Add-Type -AssemblyName System.Drawing
$ip = [System.Drawing.Image]::FromFile((Resolve-Path $Port))
$ig = [System.Drawing.Image]::FromFile((Resolve-Path $Gryt))
$sheet = New-Object System.Drawing.Bitmap ($W * 2 + 8), $H
$g = [System.Drawing.Graphics]::FromImage($sheet)
$g.Clear([System.Drawing.Color]::Magenta)
$g.DrawImage($ip, (New-Object System.Drawing.Rectangle 0, 0, $W, $H), (New-Object System.Drawing.Rectangle $X, $Y, $W, $H), [System.Drawing.GraphicsUnit]::Pixel)
$g.DrawImage($ig, (New-Object System.Drawing.Rectangle ($W + 8), 0, $W, $H), (New-Object System.Drawing.Rectangle $X, $Y, $W, $H), [System.Drawing.GraphicsUnit]::Pixel)
$sheet.Save((Join-Path (Get-Location) $Out))
$g.Dispose(); $ip.Dispose(); $ig.Dispose(); $sheet.Dispose()

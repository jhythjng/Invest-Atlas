$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$size = 64
$bmp = New-Object System.Drawing.Bitmap($size,$size)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.Clear([System.Drawing.Color]::FromArgb(19,24,31))
$pen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(106,210,182),5)
$g.DrawLines($pen,[System.Drawing.Point[]]@([System.Drawing.Point]::new(13,49),[System.Drawing.Point]::new(29,16),[System.Drawing.Point]::new(51,38)))
$g.DrawLine($pen,23,36,38,36)
$png = New-Object System.IO.MemoryStream
$bmp.Save($png,[System.Drawing.Imaging.ImageFormat]::Png)
$bytes = $png.ToArray()
$path = Join-Path (Split-Path $PSScriptRoot -Parent) 'assets/atlas.ico'
$stream = [System.IO.File]::Create($path)
$writer = New-Object System.IO.BinaryWriter($stream)
$writer.Write([uint16]0); $writer.Write([uint16]1); $writer.Write([uint16]1)
$writer.Write([byte]64); $writer.Write([byte]64); $writer.Write([byte]0); $writer.Write([byte]0)
$writer.Write([uint16]1); $writer.Write([uint16]32); $writer.Write([uint32]$bytes.Length); $writer.Write([uint32]22)
$writer.Write($bytes)
$writer.Dispose(); $png.Dispose(); $pen.Dispose(); $g.Dispose(); $bmp.Dispose()


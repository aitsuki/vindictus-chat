param([switch]$Check)
$ErrorActionPreference = 'Stop'
$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$build = Join-Path $PSScriptRoot '.tools\chat-overlay-v2'
[void](New-Item -ItemType Directory -Path $build -Force)
$name = if ($Check) { 'ChatOverlayV2.Check.exe' } else { 'ChatOverlayV2.exe' }
$exe = Join-Path $build $name
$source = Join-Path $PSScriptRoot 'ChatOverlayV2.cs'
& $csc /nologo /target:exe /platform:x64 /codepage:65001 /r:System.Windows.Forms.dll /r:System.Drawing.dll "/out:$exe" $source
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if ($Check) {
    & $exe --check
    exit $LASTEXITCODE
}
Start-Process -FilePath $exe -WindowStyle Hidden

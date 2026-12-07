param(
    [ValidatePattern('^[A-Za-z0-9][A-Za-z0-9_.-]*\.exe$')]
    [string] $OutputName
)

$ErrorActionPreference = 'Stop'

$mt = (Get-Command mt.exe -ErrorAction Stop).Source
Push-Location $PSScriptRoot
try {
    $target = Join-Path $PSScriptRoot 'target'
    cargo build --locked --release --target-dir $target
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed ($LASTEXITCODE)." }

    $name = 'vindictus-chat.exe'
    $source = Join-Path $target "x86_64-pc-windows-msvc\release\$name"
    if (-not $OutputName) {
        $version = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($source).ProductVersion
        if (-not $version) { throw 'The EXE is missing its embedded product version.' }
        $OutputName = "VindictusChat-$version.exe"
    }
    $manifest = Join-Path $PSScriptRoot 'app.manifest'
    $dist = Join-Path (Split-Path $PSScriptRoot -Parent) 'dist'
    $null = New-Item -ItemType Directory -Force $dist
    $staged = Join-Path $dist "$OutputName.$PID.tmp"
    $output = Join-Path $dist $OutputName
    try {
        Copy-Item -LiteralPath $source -Destination $staged
        # gpui-component enables GPUI's own manifest. Replace it after linking,
        # rather than linking two PE resources with the same type and ID.
        & $mt -nologo -manifest $manifest "-outputresource:$staged;#1"
        if ($LASTEXITCODE -ne 0) { throw "Embedding the UAC manifest failed ($LASTEXITCODE)." }
        Move-Item -LiteralPath $staged -Destination $output -Force
    } finally {
        if (Test-Path -LiteralPath $staged) { Remove-Item -LiteralPath $staged -Force }
    }
    Write-Output $output
} finally {
    Pop-Location
}

# Run from PowerShell on Windows x64. NASM is needed only to build AVIF support.
$ErrorActionPreference = 'Stop'
$oldTarget = $env:CARGO_TARGET_DIR
$oldPath = $env:PATH
Push-Location $PSScriptRoot
try {
    $tools = Join-Path $PSScriptRoot 'target\tools'
    $nasm = Join-Path $tools 'nasm-2.16.03'
    if (-not (Get-Command nasm.exe -ErrorAction SilentlyContinue)) {
        if (-not (Test-Path -LiteralPath (Join-Path $nasm 'nasm.exe'))) {
            New-Item -ItemType Directory -Path $tools -Force | Out-Null
            $archive = Join-Path $tools 'nasm-2.16.03-win64.zip'
            Invoke-WebRequest -UseBasicParsing -Uri 'https://www.nasm.us/pub/nasm/releasebuilds/2.16.03/win64/nasm-2.16.03-win64.zip' -OutFile $archive
            if ((Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash -ne '3EE4782247BCB874378D02F7EAB4E294A84D3D15F3F6EE2DE2F47A46AA7226E6') {
                throw 'NASM archive checksum mismatch'
            }
            Expand-Archive -LiteralPath $archive -DestinationPath $tools -Force
        }
        $env:PATH = "$nasm;$env:PATH"
    }
    # NASM and the Windows linker need an ASCII intermediate path.
    if (-not $env:CARGO_TARGET_DIR) {
        $env:CARGO_TARGET_DIR = Join-Path $env:TEMP 'GlassClipBuild'
    }
    cargo test --locked --release
    if ($LASTEXITCODE -ne 0) {throw 'Tests failed'}
    cargo build --locked --release
    if ($LASTEXITCODE -ne 0) {throw 'Build failed'}
    $out = Join-Path $PSScriptRoot 'target\release'
    New-Item -ItemType Directory -Path $out -Force | Out-Null
    $binary = Join-Path $env:CARGO_TARGET_DIR 'release\glassclip.exe'
    $result = Join-Path $out 'GlassClip.exe'
    if ((Resolve-Path -LiteralPath $binary).Path -ne $result) {
        Copy-Item -LiteralPath $binary -Destination $result -Force
    }
    Write-Output $result
} finally {
    $env:PATH = $oldPath
    $env:CARGO_TARGET_DIR = $oldTarget
    Pop-Location
}

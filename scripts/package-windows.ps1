param(
    [ValidateSet("native", "webview")]
    [string]$Variant = "native"
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $repoRoot

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "cargo is not available on PATH"
}

if (-not (Get-Command cargo-packager -ErrorAction SilentlyContinue)) {
    cargo install cargo-packager --version 0.11.8 --locked
    if ($LASTEXITCODE -ne 0) {
        throw "failed to install cargo-packager"
    }
} elseif ((cargo packager --version) -notmatch '0\.11\.8') {
    throw "unexpected cargo-packager version; expected 0.11.8"
}

# GStreamer is a build and runtime prerequisite on Windows. The MSVC installer
# sets this machine-level variable; make sure the current shell can see it.
if (-not $env:GSTREAMER_1_0_ROOT_MSVC_X86_64) {
    $gstreamerRoot = [Environment]::GetEnvironmentVariable(
        "GSTREAMER_1_0_ROOT_MSVC_X86_64",
        "Machine"
    )
    if ($gstreamerRoot) {
        $env:GSTREAMER_1_0_ROOT_MSVC_X86_64 = $gstreamerRoot
    }
}

if ($env:GSTREAMER_1_0_ROOT_MSVC_X86_64) {
    $pkgConfig = Join-Path $env:GSTREAMER_1_0_ROOT_MSVC_X86_64 "lib\pkgconfig"
    if (-not $env:PKG_CONFIG_PATH) {
        $env:PKG_CONFIG_PATH = $pkgConfig
    } else {
        $env:PKG_CONFIG_PATH = "$pkgConfig;$env:PKG_CONFIG_PATH"
    }
    $env:PATH = "$(Join-Path $env:GSTREAMER_1_0_ROOT_MSVC_X86_64 'bin');$env:PATH"
} else {
    throw "GSTREAMER_1_0_ROOT_MSVC_X86_64 is not set; install GStreamer before building CarteUV."
}

switch ($Variant) {
    "native" {
        cargo build --locked --release -p carteuv-ui --bin carteuv
    }
    "webview" {
        cargo build --locked --release -p carteuv-ui --no-default-features --features webview --bin carteuv
    }
}
if ($LASTEXITCODE -ne 0) {
    throw "cargo build failed for the $Variant variant"
}

$outDir = Join-Path $repoRoot (Join-Path "dist" $Variant)
if (Test-Path $outDir) {
    Remove-Item -Recurse -Force $outDir
}
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

cargo packager --manifest-path carteuv-ui/Cargo.toml --release -f nsis --out-dir "$outDir"
if ($LASTEXITCODE -ne 0) {
    throw "cargo-packager failed for the $Variant variant"
}

$installers = Get-ChildItem $outDir -Filter "*.exe"
if (-not $installers) {
    throw "no Windows installer was produced in $outDir"
}

Write-Host ""
Write-Host "Built CarteUV ($Variant):"
$installers | ForEach-Object { Write-Host "  $($_.FullName)" }

# Alpha build for Windows: builds SatGate and SatVerb (VST3 + CLAP) from this source tree and packs one zip per plug-in
# into dist-alpha\, laid out like the release zips (VST3\, CLAP\, install.cmd / uninstall.cmd, INSTALL.txt, LICENSE).
#
#   scripts\build-alpha-windows.cmd                     build both, zip them
#   scripts\build-alpha-windows.cmd -Install            ...then install them for this user (no admin; DAW closed)
#   scripts\build-alpha-windows.cmd -Plugins satverb    only the plug-ins named
#
# Needs the Rust toolchain (cargo on PATH, MSVC build tools). Windows PowerShell 5.1 is enough.
param(
    [string[]]$Plugins = @('satgate', 'satverb'),
    [switch]$Install,
    [switch]$NoPause
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
# from a .cmd, '-Plugins satgate,satverb' arrives as one string: split it
$Plugins = @($Plugins | ForEach-Object { $_ -split ',' } | Where-Object { $_ } | ForEach-Object { $_.Trim().ToLowerInvariant() })
$names = @{ satgate = 'SatGate'; satverb = 'SatVerb' }

function Finish([int]$code) {
    if (-not $NoPause) { Write-Host ''; Read-Host 'Press Enter to close' | Out-Null }
    exit $code
}

try {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Host 'cargo was not found on PATH. Install Rust from https://rustup.rs (with the MSVC build tools), then open a new prompt.'
        Finish 1
    }
    foreach ($p in $Plugins) {
        if (-not $names.ContainsKey($p)) { Write-Host "Unknown plug-in '$p' (this script builds: $($names.Keys -join ', '))."; Finish 1 }
    }

    # 1. build: one xtask run for all of them (release profile, bundles land in rust\target\bundled)
    Write-Host "== building $($Plugins -join ', ') (release; the first build takes a few minutes)"
    Push-Location (Join-Path $root 'rust')
    try {
        $xargs = @('xtask', 'bundle') + ($Plugins | ForEach-Object { @('-p', $_) }) + @('--release')
        & cargo @xargs
        if ($LASTEXITCODE -ne 0) { throw "cargo xtask bundle failed (exit $LASTEXITCODE)" }
    } finally { Pop-Location }

    # 2. package: dist-alpha\<Name>-v<version>-Windows-x64.zip, the version read from the plug-in's Cargo.toml
    $dist = Join-Path $root 'dist-alpha'
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    $tpl = Join-Path $root 'docs\install'
    $made = @()
    foreach ($p in $Plugins) {
        $disp = $names[$p]
        $line = Select-String -Path (Join-Path $root "rust\$p-plugin\Cargo.toml") -Pattern '^version\s*=\s*"(.+)"' | Select-Object -First 1
        $ver = $line.Matches[0].Groups[1].Value
        $stage = Join-Path $dist "$disp-v$ver-Windows-x64"
        if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
        New-Item -ItemType Directory -Force -Path (Join-Path $stage 'VST3'), (Join-Path $stage 'CLAP') | Out-Null
        Copy-Item -LiteralPath (Join-Path $root "rust\target\bundled\$p.vst3") -Destination (Join-Path $stage 'VST3') -Recurse
        Copy-Item -LiteralPath (Join-Path $root "rust\target\bundled\$p.clap") -Destination (Join-Path $stage 'CLAP')
        Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $stage
        $fill = { param($src, $dst)
            $t = [IO.File]::ReadAllText((Join-Path $tpl $src))
            $t = $t.Replace('@PLUGIN@', $p).Replace('@NAME@', $disp).Replace('@VER@', "v$ver")
            [IO.File]::WriteAllText((Join-Path $stage $dst), $t)
        }
        & $fill 'INSTALL-Windows.txt' 'INSTALL.txt'
        & $fill 'install-windows.ps1' 'install.ps1'
        & $fill 'install-windows.cmd' 'install.cmd'
        & $fill 'uninstall-windows.cmd' 'uninstall.cmd'
        $zip = "$stage.zip"
        if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
        Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
        $made += $zip
        Write-Host "== packed $zip"
    }

    # 3. optional: install for this user with the zip's own installer (no admin)
    if ($Install) {
        foreach ($p in $Plugins) {
            $disp = $names[$p]
            $stage = Get-ChildItem -LiteralPath $dist -Directory -Filter "$disp-v*-Windows-x64" | Sort-Object LastWriteTime | Select-Object -Last 1
            & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $stage.FullName 'install.ps1') -User -NoPause
            if ($LASTEXITCODE -ne 0) { throw "install of $disp failed (exit $LASTEXITCODE): is the DAW still open?" }
        }
        Write-Host '== installed for this user (%LOCALAPPDATA%\Programs\Common\VST3 and \CLAP, under thomchantra\SatComp); rescan plug-ins in your host'
    }

    Write-Host ''
    Write-Host 'Done:'
    $made | ForEach-Object { Write-Host "  $_" }
    Finish 0
} catch {
    Write-Host ''
    Write-Host "Build failed: $($_.Exception.Message)"
    Finish 1
}

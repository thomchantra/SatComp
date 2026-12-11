# @NAME@ @VER@ installer for Windows: copies the VST3 and CLAP plug-ins in this folder into your plug-in folders, in a
# thomchantra\SatComp subfolder (hosts scan subfolders).
# Run it through install.cmd / uninstall.cmd (double-click), or from a prompt:
#   install.cmd                  all users: C:\Program Files\Common Files\VST3 and \CLAP (asks for administrator permission)
#   install.cmd -User            only you, no admin: %LOCALAPPDATA%\Programs\Common\VST3 and \CLAP
#   install.cmd satcomp sateq    only the plug-ins named (bundle names, any case)
#   uninstall.cmd [-User]        remove what this script installed
# Releases before v0.6.0 installed straight into the VST3 and CLAP folders: copies found there (the exact names of the
# plug-ins in this folder only) are removed, so the host does not list them twice.
# Windows PowerShell 5.1 (built into Windows 10 / 11); no other tools needed.
param(
    [switch]$User,
    [switch]$Uninstall,
    [switch]$NoPause,
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$Only
)
$ErrorActionPreference = 'Stop'
$title = '@NAME@ @VER@'
$here = $PSScriptRoot

function Finish([int]$code) {
    if (-not $NoPause) { Write-Host ''; Read-Host 'Press Enter to close' | Out-Null }
    exit $code
}

# what this folder holds (VST3 bundles are folders, CLAP plug-ins single files), optionally narrowed to the names given
$vst3s = @(Get-ChildItem -LiteralPath (Join-Path $here 'VST3') -Filter '*.vst3' -Directory -ErrorAction SilentlyContinue)
$claps = @(Get-ChildItem -LiteralPath (Join-Path $here 'CLAP') -Filter '*.clap' -File -ErrorAction SilentlyContinue)
if ($Only -and $Only.Count -gt 0) {
    $want = $Only | ForEach-Object { $_.ToLowerInvariant() -replace '\.(vst3|clap)$', '' }
    $vst3s = @($vst3s | Where-Object { $want -contains $_.BaseName.ToLowerInvariant() })
    $claps = @($claps | Where-Object { $want -contains $_.BaseName.ToLowerInvariant() })
}
if ($vst3s.Count -eq 0 -and $claps.Count -eq 0) {
    Write-Host "Nothing to install. Run this from the unzipped folder (it needs the VST3 and CLAP folders next to it)."
    if ($Only) { Write-Host "Plug-in names asked for: $($Only -join ', ')" }
    Finish 1
}

# where to: all users (Program Files, 64-bit even from a 32-bit prompt) or this user only
if ($User) {
    $base = Join-Path $env:LOCALAPPDATA 'Programs\Common'
} else {
    $pf = if ($env:ProgramW6432) { $env:ProgramW6432 } else { $env:ProgramFiles }
    $base = Join-Path $pf 'Common Files'
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    $admin = (New-Object Security.Principal.WindowsPrincipal $id).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if (-not $admin) {
        # run this script again as administrator, with the same choices; the elevated window shows the result
        $a = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"")
        if ($Uninstall) { $a += '-Uninstall' }
        if ($Only) { $a += $Only }
        try {
            Start-Process -FilePath 'powershell.exe' -Verb RunAs -ArgumentList $a
        } catch {
            Write-Host 'Administrator permission was not given, so nothing was changed.'
            Write-Host 'To install for your user only (no admin), run:  install.cmd -User'
            Finish 1
        }
        exit 0
    }
}
$vroot = Join-Path $base 'VST3'
$croot = Join-Path $base 'CLAP'
$sub = 'thomchantra\SatComp'
$vdir = Join-Path $vroot $sub
$cdir = Join-Path $croot $sub

# a pre-0.6.0 copy in the root folder: remove it, say so
function Remove-Old {
    foreach ($p in $vst3s) {
        $t = Join-Path $vroot $p.Name
        if (Test-Path -LiteralPath $t) { Remove-Item -LiteralPath $t -Recurse -Force; Write-Host "  removed the old copy  $t" }
    }
    foreach ($p in $claps) {
        $t = Join-Path $croot $p.Name
        if (Test-Path -LiteralPath $t) { Remove-Item -LiteralPath $t -Force; Write-Host "  removed the old copy  $t" }
    }
}

if ($Uninstall) {
    Write-Host "Removing $title from $base"
    foreach ($p in $vst3s) {
        $t = Join-Path $vdir $p.Name
        if (Test-Path -LiteralPath $t) { Remove-Item -LiteralPath $t -Recurse -Force; Write-Host "  removed  $t" }
    }
    foreach ($p in $claps) {
        $t = Join-Path $cdir $p.Name
        if (Test-Path -LiteralPath $t) { Remove-Item -LiteralPath $t -Force; Write-Host "  removed  $t" }
    }
    Remove-Old
    # drop the subfolders once they are empty (another family plug-in may still live there)
    foreach ($r in @($vroot, $croot)) {
        foreach ($d in @((Join-Path $r $sub), (Join-Path $r 'thomchantra'))) {
            if ((Test-Path -LiteralPath $d) -and -not (Get-ChildItem -LiteralPath $d -Force)) { Remove-Item -LiteralPath $d -Force }
        }
    }
    Write-Host 'Done. Presets and themes in %APPDATA% are kept.'
    Finish 0
}

Write-Host "Installing $title"
try {
    New-Item -ItemType Directory -Force -Path $vdir, $cdir | Out-Null
    Remove-Old
    foreach ($p in $vst3s) {
        $t = Join-Path $vdir $p.Name
        if (Test-Path -LiteralPath $t) { Remove-Item -LiteralPath $t -Recurse -Force }
        Copy-Item -LiteralPath $p.FullName -Destination $vdir -Recurse -Force
        # drop the "downloaded from the internet" mark the zip left on the files
        Get-ChildItem -LiteralPath $t -Recurse -File | Unblock-File
        Write-Host "  VST3  $t"
    }
    foreach ($p in $claps) {
        $t = Join-Path $cdir $p.Name
        Copy-Item -LiteralPath $p.FullName -Destination $cdir -Force
        Unblock-File -LiteralPath $t
        Write-Host "  CLAP  $t"
    }
} catch {
    Write-Host ''
    Write-Host "Could not copy: $($_.Exception.Message)"
    Write-Host 'If your DAW is open, close it (it keeps loaded plug-ins locked) and run this again.'
    Finish 1
}
Write-Host ''
Write-Host 'Done. Rescan plug-ins in your host (REAPER: Options > Preferences > Plug-ins > VST / CLAP > Re-scan).'
Finish 0

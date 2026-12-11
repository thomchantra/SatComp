# SatComp suite installer for Windows: downloads a release from GitHub and runs the installer inside it, which puts the VST3
# and CLAP plug-ins in a thomchantra\SatComp subfolder of your plug-in folders (hosts scan subfolders).
#
# In PowerShell:
#   irm https://raw.githubusercontent.com/thomchantra/SatComp/main/install.ps1 | iex
# With options:
#   & ([scriptblock]::Create((irm https://raw.githubusercontent.com/thomchantra/SatComp/main/install.ps1))) -User
#
# Options:
#   -User              only you, no admin: %LOCALAPPDATA%\Programs\Common\VST3 and \CLAP (default: all users, asks for admin)
#   -Version vX.Y.Z    that release instead of the latest
#   -Only satcomp,sateq   only these plug-ins
#   -WithCli           also install the experimental satcomp command-line renderer into %LOCALAPPDATA%\Programs\SatComp
#   -Uninstall         remove the plug-ins (add -User for the per-user copy)
#   -Zip FILE          install from a suite zip you already have instead of downloading
# The download is checked against the release's SHA256SUMS. Windows PowerShell 5.1 (built into Windows 10 / 11).
param(
    [switch]$User,
    [string]$Version = '',
    [string[]]$Only = @(),
    [switch]$WithCli,
    [switch]$Uninstall,
    [string]$Zip = ''
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # Invoke-WebRequest is many times slower with the progress bar
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
$repo = 'thomchantra/SatComp'
$plat = 'Windows-x64'
$Only = @($Only | ForEach-Object { $_ -split ',' } | Where-Object { $_ } | ForEach-Object { $_.Trim().ToLowerInvariant() })

$work = Join-Path ([IO.Path]::GetTempPath()) ('satcomp-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
    if (-not $Zip) {
        $api = if ($Version) { "https://api.github.com/repos/$repo/releases/tags/$Version" } else { "https://api.github.com/repos/$repo/releases/latest" }
        $rel = Invoke-RestMethod -Uri $api -Headers @{ 'User-Agent' = 'satcomp-installer' }
        $tag = $rel.tag_name
        $name = "SatComp-Suite-$tag-$plat.zip"
        $asset = $rel.assets | Where-Object { $_.name -eq $name } | Select-Object -First 1
        if (-not $asset) { throw "release $tag has no $name (suite releases start at v0.6.0)" }
        $Zip = Join-Path $work $name
        Write-Host "Downloading $name"
        Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $Zip -UseBasicParsing
        $sums = $rel.assets | Where-Object { $_.name -eq 'SHA256SUMS' } | Select-Object -First 1
        if ($sums) {
            $text = (Invoke-WebRequest -Uri $sums.browser_download_url -UseBasicParsing).Content
            if ($text -is [byte[]]) { $text = [Text.Encoding]::UTF8.GetString($text) }
            $want = ($text -split "`n" | Where-Object { $_ -match "^([0-9a-f]{64})\s+\*?$([regex]::Escape($name))\s*$" } | ForEach-Object { $Matches[1] }) | Select-Object -First 1
            $got = (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash.ToLowerInvariant()
            if (-not $want -or $want -ne $got) { throw "checksum mismatch for ${name}: not installing" }
            Write-Host '  checksum ok'
        } else {
            Write-Host '  (this release has no SHA256SUMS: checksum not checked)'
        }
    }
    $x = Join-Path $work 'x'
    Expand-Archive -LiteralPath $Zip -DestinationPath $x -Force
    $inner = Join-Path $x 'install.ps1'
    if (-not (Test-Path -LiteralPath $inner)) { throw "$(Split-Path -Leaf $Zip) is not a Windows suite zip (no install.ps1)" }
    Get-ChildItem -LiteralPath $x -Recurse -File | Unblock-File

    # the zip's own installer does the copying; run it as administrator for an all-users install, and wait for it
    $a = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$inner`"", '-NoPause')
    if ($User) { $a += '-User' }
    if ($Uninstall) { $a += '-Uninstall' }
    if ($Only.Count -gt 0) { $a += $Only }
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    $admin = (New-Object Security.Principal.WindowsPrincipal $id).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if ($User -or $admin) {
        & powershell.exe @a
        if ($LASTEXITCODE -ne 0) { throw 'the installer did not finish (see above)' }
    } else {
        Write-Host 'Asking for administrator permission (all users). For your user only, run this again with -User.'
        $a = $a | Where-Object { $_ -ne '-NoPause' }   # the admin window keeps its result on screen until Enter
        try { $p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -ArgumentList $a -Wait -PassThru }
        catch { throw 'Administrator permission was not given, so nothing was changed.' }
        if ($p.ExitCode -ne 0) { throw 'the installer did not finish (see its window)' }
    }

    $bin = Join-Path $env:LOCALAPPDATA 'Programs\SatComp'
    if ($Uninstall -and $Only.Count -eq 0 -and (Test-Path -LiteralPath (Join-Path $bin 'satcomp.exe'))) {
        Remove-Item -LiteralPath $bin -Recurse -Force
        Write-Host "  removed  $bin"
    } elseif ($WithCli -and -not $Uninstall) {
        $exe = Get-ChildItem -LiteralPath (Join-Path $x 'CLI') -Filter 'satcomp.exe' -File -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($exe) {
            New-Item -ItemType Directory -Force -Path $bin | Out-Null
            Copy-Item -LiteralPath $exe.FullName -Destination $bin -Force
            Write-Host "  CLI   $bin\satcomp.exe (experimental beta)"
            $path = [Environment]::GetEnvironmentVariable('Path', 'User')
            if (($path -split ';') -notcontains $bin) {
                [Environment]::SetEnvironmentVariable('Path', ($(if ($path) { "$path;" } else { '' }) + $bin), 'User')
                Write-Host '        added to your PATH (open a new terminal to use it)'
            }
        }
    }
} catch {
    Write-Host ''
    Write-Host "SatComp install: $($_.Exception.Message)" -ForegroundColor Red
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}

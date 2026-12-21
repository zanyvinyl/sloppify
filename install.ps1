<#
Installs sloppify on Windows 10/11 together with ffmpeg and yt-dlp (needed for video backgrounds and the
youtube downloader). Run it from PowerShell:

    powershell -ExecutionPolicy Bypass -File .\install.ps1

or in one line, downloading the latest release (no compiling):

    $env:SLOPPIFY_REPO="OWNER/REPO"; irm https://raw.githubusercontent.com/OWNER/REPO/main/install.ps1 | iex

(there is also a normal setup wizard, sloppify-setup.exe, on the releases page)

It uses the sloppify.exe that sits next to this script (or in .\windows). If there is none it downloads the
latest release from GitHub (-Repo owner/name), and as a last resort builds it from the source (-Build).

Options:  -Repo owner/name   GitHub repository to download a release from
          -Build             build from source (installs Rust and the Visual Studio C++ build tools)
          -DryRun            only print what would be done
#>
param(
    [string]$Repo = "",
    [switch]$Build,
    [switch]$DryRun
)
$ErrorActionPreference = "Stop"
# MyCommand.Path is empty when the script is piped into iex
$here = if ($MyInvocation.MyCommand.Path) { Split-Path -Parent $MyInvocation.MyCommand.Path } else { (Get-Location).Path }
if (-not $Repo -and $env:SLOPPIFY_REPO) { $Repo = $env:SLOPPIFY_REPO }
if (-not $Repo) { $Repo = "YOURNAME/sloppify" }

function Step($t) { Write-Host "`n==> $t" -ForegroundColor Cyan }
function Run([scriptblock]$b, [string]$what) {
    if ($DryRun) { Write-Host "+ $what" } else { & $b }
}
function Have($n) { return [bool](Get-Command $n -ErrorAction SilentlyContinue) }

function WingetInstall($id) {
    if (-not (Have "winget")) {
        throw "winget was not found. Install 'App Installer' from the Microsoft Store (or update Windows) and run this again."
    }
    Run { winget install -e --id $id --accept-source-agreements --accept-package-agreements --silent } "winget install $id"
}

# ---------------------------------------------------------------- ffmpeg and yt-dlp
Step "ffmpeg"
if (-not (Have "ffmpeg")) { WingetInstall "Gyan.FFmpeg" } else { Write-Host "already installed" }
Step "yt-dlp"
if (-not (Have "yt-dlp")) { WingetInstall "yt-dlp.yt-dlp" } else { Write-Host "already installed" }

# ---------------------------------------------------------------- get sloppify.exe
$dest = Join-Path $env:LOCALAPPDATA "Programs\Sloppify"
$exe = $null
foreach ($c in @((Join-Path $here "sloppify.exe"), (Join-Path $here "windows\sloppify.exe"))) {
    if ((-not $Build) -and (Test-Path $c)) { $exe = $c; break }
}

if (-not $exe -and -not $Build -and $Repo -and $Repo -notlike "YOURNAME/*") {
    Step "downloading the latest release of $Repo"
    $tmp = Join-Path $env:TEMP "sloppify-release.exe"
    $url = "https://github.com/$Repo/releases/latest/download/sloppify.exe"
    Run { Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing } "download $url"
    if ($DryRun -or (Test-Path $tmp)) { $exe = $tmp }
}

if (-not $exe) {
    Step "building from source"
    if (-not (Test-Path (Join-Path $here "Cargo.toml"))) {
        throw "No sloppify.exe found and no source here. Set SLOPPIFY_REPO (or pass -Repo owner/name) to the GitHub repository that has the releases, or put sloppify.exe next to this script."
    }
    if (-not (Have "cargo")) { WingetInstall "Rustlang.Rustup" }
    # the C++ build tools are needed by Rust on Windows
    Run {
        winget install -e --id Microsoft.VisualStudio.2022.BuildTools --accept-source-agreements --accept-package-agreements `
            --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
    } "winget install Microsoft.VisualStudio.2022.BuildTools (C++ workload)"
    $env:Path += ";$env:USERPROFILE\.cargo\bin"
    Run { Push-Location $here; try { cargo build --release --locked } finally { Pop-Location } } "cargo build --release --locked"
    $exe = Join-Path $here "target\release\sloppify.exe"
}

# ---------------------------------------------------------------- install
Step "installing to $dest"
Run {
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    Copy-Item -Force $exe (Join-Path $dest "sloppify.exe")
} "copy $exe to $dest"

Step "start menu shortcut"
Run {
    $lnk = Join-Path ([Environment]::GetFolderPath("Programs")) "Sloppify.lnk"
    $sh = New-Object -ComObject WScript.Shell
    $s = $sh.CreateShortcut($lnk)
    $s.TargetPath = Join-Path $dest "sloppify.exe"
    $s.WorkingDirectory = $dest
    $s.Save()
} "create the start menu shortcut"

Step "start menu shortcut for the song server (opens a window and asks for your music folder)"
Run {
    $lnk = Join-Path ([Environment]::GetFolderPath("Programs")) "Sloppify Server.lnk"
    $sh = New-Object -ComObject WScript.Shell
    $s = $sh.CreateShortcut($lnk)
    $s.TargetPath = Join-Path $dest "sloppify.exe"
    $s.Arguments = "--serve"
    $s.WorkingDirectory = $dest
    $s.Save()
} "create the song server shortcut"

Step "opening .zcfg profile files with sloppify"
Run {
    $cmd = '"' + (Join-Path $dest "sloppify.exe") + '" "%1"'
    New-Item -Force -Path "HKCU:\Software\Classes\.zcfg" -Value "Sloppify.Profile" | Out-Null
    New-Item -Force -Path "HKCU:\Software\Classes\Sloppify.Profile\shell\open\command" -Value $cmd | Out-Null
} "register the .zcfg file type"

Step "done"
Write-Host "Sloppify is in your start menu. If ffmpeg or yt-dlp were just installed, open a new window or sign out and in so they are found."

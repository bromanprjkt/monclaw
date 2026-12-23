# Instal MonClaw (Windows PowerShell).
#   irm https://raw.githubusercontent.com/bromanprjkt/monclaw/main/install.ps1 | iex
# Opsi lingkungan:
#   $env:MONCLAW_VERSION = "v0.1.0"
#   $env:MONCLAW_INSTALL_DIR = "$HOME\bin"
$ErrorActionPreference = "Stop"

$Repo = "bromanprjkt/monclaw"
$InstallDir = if ($env:MONCLAW_INSTALL_DIR) { $env:MONCLAW_INSTALL_DIR }
              else { Join-Path $env:LOCALAPPDATA "Programs\MonClaw" }
$Target = "x86_64-pc-windows-msvc"

$Version = $env:MONCLAW_VERSION
if (-not $Version) {
    $Release = Invoke-RestMethod "https://api.github.com/repos/$Repo/releases/latest"
    $Version = $Release.tag_name
}
if (-not $Version.StartsWith("v")) { $Version = "v$Version" }

$Archive = "monclaw-$Version-$Target.zip"
$Base = "https://github.com/$Repo/releases/download/$Version"
$Tmp = Join-Path ([IO.Path]::GetTempPath()) ("monclaw-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Force $Tmp | Out-Null

try {
    Write-Host "Mengunduh MonClaw $Version ($Target)..."
    Invoke-WebRequest "$Base/$Archive" -OutFile (Join-Path $Tmp $Archive)

    try {
        Invoke-WebRequest "$Base/$Archive.sha256" -OutFile (Join-Path $Tmp "$Archive.sha256")
        $Expected = ((Get-Content (Join-Path $Tmp "$Archive.sha256")) -split '\s+')[0].ToLower()
        $Actual = (Get-FileHash (Join-Path $Tmp $Archive) -Algorithm SHA256).Hash.ToLower()
        if ($Expected -ne $Actual) { throw "Checksum tidak cocok." }
        Write-Host "Checksum terverifikasi."
    } catch {
        if ($_.Exception.Message -eq "Checksum tidak cocok.") { throw }
        Write-Warning "Checksum tidak tersedia, melanjutkan tanpa verifikasi."
    }

    Expand-Archive (Join-Path $Tmp $Archive) -DestinationPath $Tmp -Force
    New-Item -ItemType Directory -Force $InstallDir | Out-Null
    Copy-Item (Join-Path $Tmp "monclaw.exe") (Join-Path $InstallDir "monclaw.exe") -Force

    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (($UserPath -split ';') -notcontains $InstallDir) {
        [Environment]::SetEnvironmentVariable("Path", "$UserPath;$InstallDir", "User")
        $env:Path = "$env:Path;$InstallDir"
        Write-Host "$InstallDir ditambahkan ke PATH pengguna."
    }
    Write-Host "MonClaw $Version terpasang di $InstallDir\monclaw.exe"
    Write-Host "Mulai dengan: monclaw config init"
} finally {
    Remove-Item $Tmp -Recurse -Force -ErrorAction SilentlyContinue
}

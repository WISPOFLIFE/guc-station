#Requires -Version 7
# Puts a release build and its read-mes in the folder people get, and zips it.
# Run `cargo build --release` first. The app's updater relies on these names.
param(
    [string] $Exe = "target/release/guc-station.exe",
    [string] $Out = "dist"
)
$ErrorActionPreference = "Stop"
Push-Location (Join-Path $PSScriptRoot "../..")

$stage = Join-Path ([IO.Path]::GetTempPath()) "guc-station-$([guid]::NewGuid())"
$folder = Join-Path $stage "GUC Station"
try {
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
    $built = (Get-Item $Exe).VersionInfo.ProductVersion
    if ($built -ne $version) { throw "$Exe is version $built, but Cargo.toml says $version." }
    $readme = Get-Content packaging/windows/README.txt -TotalCount 1
    if ($readme -ne "GUC Station $version") { throw "The first line of packaging/windows/README.txt says '$readme', not 'GUC Station $version'." }

    New-Item -ItemType Directory $folder | Out-Null
    Copy-Item $Exe "$folder/GUC Station.exe"
    Copy-Item packaging/windows/README.txt, LICENSE, assets/fonts/LICENSE-IBM-Plex.txt $folder
    Rename-Item "$folder/LICENSE" "LICENSE.txt"

    New-Item -ItemType Directory -Force $Out | Out-Null
    $zip = Join-Path $Out "GUC-Station-$version-windows-x64.zip"
    Compress-Archive -Path $folder -DestinationPath $zip -CompressionLevel Optimal -Force
    Write-Host "$zip  sha256 $((Get-FileHash $zip).Hash.ToLower())"
}
finally {
    Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
    Pop-Location
}

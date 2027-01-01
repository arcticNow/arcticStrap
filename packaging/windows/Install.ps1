$ErrorActionPreference = 'Stop'

$packageManifestPath = Join-Path $PSScriptRoot 'package.json'
$sourceExecutable = Join-Path $PSScriptRoot 'arcticstrap.exe'

function Assert-NotReparsePoint([string] $Path) {
    if (Test-Path -LiteralPath $Path) {
        $item = Get-Item -LiteralPath $Path -Force
        if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Refusing to use a reparse point at $Path."
        }
    }
}

Assert-NotReparsePoint $packageManifestPath
Assert-NotReparsePoint $sourceExecutable
if (-not (Test-Path -LiteralPath $packageManifestPath -PathType Leaf)) {
    throw 'Package metadata is missing. Extract the complete arcticStrap package and run Install.ps1 again.'
}
if (-not (Test-Path -LiteralPath $sourceExecutable -PathType Leaf)) {
    throw 'The arcticStrap executable is missing. Extract the complete package and run Install.ps1 again.'
}

$manifest = Get-Content -LiteralPath $packageManifestPath -Raw | ConvertFrom-Json
if ($manifest.schemaVersion -ne 1 -or $manifest.application -ne 'arcticStrap') {
    throw 'The package metadata is unsupported.'
}
if ($manifest.version -notmatch '^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$') {
    throw 'The package version is invalid.'
}
if ($manifest.architecture -ne 'x86_64' -or $manifest.platform -ne 'windows') {
    throw 'This package is not for 64-bit Windows.'
}
if ($manifest.executable -cne 'arcticstrap.exe') {
    throw 'The package executable name is invalid.'
}
if ($manifest.executableSha256 -notmatch '^[0-9A-Fa-f]{64}$') {
    throw 'The package executable digest is invalid.'
}

$sourceHash = (Get-FileHash -LiteralPath $sourceExecutable -Algorithm SHA256).Hash
if ($sourceHash -ine $manifest.executableSha256) {
    throw 'The executable does not match the package checksum. Installation was stopped.'
}

$localAppDataRoot = [System.IO.Path]::GetFullPath($env:LOCALAPPDATA)
$programsRoot = [System.IO.Path]::GetFullPath((Join-Path $localAppDataRoot 'Programs'))
$applicationRoot = Join-Path $programsRoot 'arcticStrap'
$versionsRoot = Join-Path $applicationRoot 'versions'
$versionDirectory = Join-Path $versionsRoot $manifest.version
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$shortcutPath = Join-Path $startMenu 'arcticStrap.lnk'
$executablePath = Join-Path $versionDirectory 'arcticstrap.exe'

Assert-NotReparsePoint $localAppDataRoot
Assert-NotReparsePoint $applicationRoot
Assert-NotReparsePoint $versionsRoot
Assert-NotReparsePoint $versionDirectory
Assert-NotReparsePoint $shortcutPath
Assert-NotReparsePoint $programsRoot
New-Item -ItemType Directory -Path $versionsRoot -Force | Out-Null
$createdVersion = $false
if (Test-Path -LiteralPath $versionDirectory) {
    Assert-NotReparsePoint $executablePath
    if (-not (Test-Path -LiteralPath $executablePath -PathType Leaf)) {
        throw "An incomplete installation already exists at $versionDirectory. Remove that version directory and retry."
    }
    $installedHash = (Get-FileHash -LiteralPath $executablePath -Algorithm SHA256).Hash
    if ($installedHash -ine $manifest.executableSha256) {
        throw "Version $($manifest.version) is already installed with different contents. Remove it from the install directory before retrying."
    }
} else {
    $stagingDirectory = Join-Path $versionsRoot ('.stage-' + [Guid]::NewGuid().ToString('N'))
    try {
        New-Item -ItemType Directory -Path $stagingDirectory | Out-Null
        $stagedExecutable = Join-Path $stagingDirectory 'arcticstrap.exe'
        Copy-Item -LiteralPath $sourceExecutable -Destination $stagedExecutable
        $stagedHash = (Get-FileHash -LiteralPath $stagedExecutable -Algorithm SHA256).Hash
        if ($stagedHash -ine $manifest.executableSha256) {
            throw 'The staged executable failed checksum verification.'
        }
        [System.IO.Directory]::Move($stagingDirectory, $versionDirectory)
        $createdVersion = $true
    } catch {
        if (Test-Path -LiteralPath $stagingDirectory) {
            Remove-Item -LiteralPath $stagingDirectory -Recurse -Force -ErrorAction SilentlyContinue
        }
        throw
    }
}

try {
    New-Item -ItemType Directory -Path $startMenu -Force | Out-Null
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($shortcutPath)
    $shortcut.TargetPath = $executablePath
    $shortcut.WorkingDirectory = $versionDirectory
    $shortcut.Description = 'arcticStrap Roblox companion'
    $shortcut.Save()
} catch {
    if ($createdVersion) {
        Remove-Item -LiteralPath $versionDirectory -Recurse -Force -ErrorAction SilentlyContinue
    }
    throw "Could not create the arcticStrap Start Menu shortcut: $_"
}

Write-Host "Installed arcticStrap $($manifest.version) for the current Windows user."
Write-Host "Application: $executablePath"
Write-Host 'Previous versions and user data were preserved.'

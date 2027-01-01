$ErrorActionPreference = 'Stop'

$localAppDataRoot = [System.IO.Path]::GetFullPath($env:LOCALAPPDATA).TrimEnd('\')
$programsRoot = [System.IO.Path]::GetFullPath((Join-Path $localAppDataRoot 'Programs')).TrimEnd('\')
$applicationRoot = [System.IO.Path]::GetFullPath((Join-Path $programsRoot 'arcticStrap')).TrimEnd('\')
$programsPrefix = $programsRoot + [System.IO.Path]::DirectorySeparatorChar
$shortcutPath = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\arcticStrap.lnk'

if (-not $applicationRoot.StartsWith($programsPrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw 'The install directory did not match the expected per-user path. No files were removed.'
}

foreach ($ancestor in @($localAppDataRoot, $programsRoot)) {
    if (Test-Path -LiteralPath $ancestor) {
        $ancestorItem = Get-Item -LiteralPath $ancestor -Force
        if (($ancestorItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Install ancestor is a reparse point at $ancestor. No files were removed."
        }
    }
}

if (Test-Path -LiteralPath $shortcutPath) {
    $shortcut = Get-Item -LiteralPath $shortcutPath -Force
    if (($shortcut.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
        throw 'The Start Menu shortcut is a reparse point. No files were removed.'
    }
}

$running = Get-Process -Name 'arcticstrap' -ErrorAction SilentlyContinue
if ($null -ne $running) {
    throw 'Close arcticStrap before uninstalling it. No files were removed.'
}

if (Test-Path -LiteralPath $applicationRoot) {
    $rootItem = Get-Item -LiteralPath $applicationRoot -Force
    if (($rootItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
        throw 'The install directory is a reparse point. No application files were removed.'
    }
    $pendingDirectories = [System.Collections.Generic.Stack[string]]::new()
    $pendingDirectories.Push($applicationRoot)
    while ($pendingDirectories.Count -gt 0) {
        $directory = $pendingDirectories.Pop()
        foreach ($item in (Get-ChildItem -LiteralPath $directory -Force)) {
            if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                throw "A reparse point was found inside the install directory at $($item.FullName). No files were removed."
            }
            if ($item.PSIsContainer) {
                $pendingDirectories.Push($item.FullName)
            }
        }
    }
}

if (Test-Path -LiteralPath $applicationRoot) {
    Remove-Item -LiteralPath $applicationRoot -Recurse -Force
}
if (Test-Path -LiteralPath $shortcutPath) {
    Remove-Item -LiteralPath $shortcutPath -Force
}

Write-Host 'arcticStrap application files and its Start Menu shortcut were removed.'
Write-Host 'Configuration files and Windows Credential Manager entries were preserved.'
Write-Host 'Remove accounts in arcticStrap before uninstalling if their saved credentials should be deleted.'

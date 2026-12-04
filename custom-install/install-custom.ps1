# Installs the custom WinRust builds over an existing WinRust install (run WinRust.exe from Lemxy/WinRust first).
#   .\install-custom.ps1            install (asks for administrator rights by itself)
#   .\install-custom.ps1 -Restore   put the original programs back
param([switch]$Restore)
if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $a = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"")
    if ($Restore) { $a += '-Restore' }
    Start-Process powershell -Verb RunAs -ArgumentList $a
    exit
}
$here = Split-Path -Parent $PSCommandPath
# process name, installed path, file in this folder, start arguments
$items = @(
    @('topbar',         'C:\Program Files\topbar\topbar.exe',               'topbar.exe',         $null),
    @('rust-explorer',  'C:\Program Files\rust-explorer\rust-explorer.exe', 'rust-explorer.exe',  '--desktop'),
    @('rust-settings',  'C:\Program Files\rust-settings\rust-settings.exe', 'rust-settings.exe',  $null),
    @('rtaskmgr-win32', 'C:\Program Files\rtaskmgr\rtaskmgr-win32.exe',     'rtaskmgr-win32.exe', $null),
    @('rs-launcher',    'C:\Program Files\rs-search\rs-launcher.exe',       'rs-launcher.exe',    $null)
)
foreach ($i in $items) {
    $name, $dst, $file, $arg = $i
    if (-not (Test-Path $dst)) { Write-Host "skipped $name (not installed)"; continue }
    $was = [bool](Get-Process -Name $name -ErrorAction SilentlyContinue)
    Stop-Process -Name $name -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 800
    if ($Restore) {
        if (Test-Path "$dst.bak-orig") { Copy-Item "$dst.bak-orig" $dst -Force; Write-Host "restored $name" } else { Write-Host "no backup for $name" }
    } else {
        $src = Join-Path $here $file
        if (-not (Test-Path $src)) { Write-Host "missing $file in this folder"; continue }
        if (-not (Test-Path "$dst.bak-orig")) { Copy-Item $dst "$dst.bak-orig" -Force }
        Copy-Item $src $dst -Force
        Write-Host "installed $name"
    }
    if ($was) { if ($arg) { Start-Process $dst -ArgumentList $arg } else { Start-Process $dst } }
}
Write-Host "Done. Open the gear menu on the bar -> Language to choose Türkçe."
Write-Host "Note: WinRust's automatic update task may bring the original programs back; disable the 'WinRust-update' task in Task Scheduler to keep these."

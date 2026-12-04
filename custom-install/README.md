# Custom builds (branch `custom`)

Changes on top of Lemxy/WinRust: bar centering fix, per-monitor taskbar, desktop icon fit, blur bar (both bars), Turkish
(bar, Explorer, Settings, Search, Task Manager), menus as wide as their labels, Start logo models and own image,
clipboard history with pictures and previews, Task Manager CPU fix, second-bar right click.

## Install (nothing else needed)
Download `WinRust-custom.exe` from the Releases page of this fork and run it as administrator. It is the normal WinRust
installer (Express / Custom, restore point, Remove WinRust, uninstall entry) with these builds inside. Turkish: gear menu on
the bar -> Language. Its updater looks at this fork's releases, so the original programs are not put back.

## Already have WinRust installed?
Either run `WinRust-custom.exe` and press Update, or unzip `winrust-custom.zip` and run `install-custom.ps1`
(it keeps the originals as `*.bak-orig`; `-Restore` puts them back).

The exes are not code-signed (SmartScreen / antivirus may warn). Hashes: `SHA256SUMS.txt` in the zip.

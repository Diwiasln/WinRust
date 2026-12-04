# Custom builds (branch `custom`)

Changes on top of Lemxy/WinRust: bar centering fix, per-monitor taskbar, desktop icon fit, blur bar (both bars), Turkish
(bar, Explorer, Settings, Search, Task Manager), menus as wide as their labels, Start logo models and own image,
clipboard history with pictures and previews, Task Manager CPU total fix, second-bar right click.

## Install
1. Install WinRust from https://github.com/Lemxy/WinRust/releases/latest (Express).
2. Download `winrust-custom.zip` from the Releases page of this fork and unzip it.
3. Right click `install-custom.ps1` -> Run with PowerShell (it asks for administrator rights). The original programs are kept
   as `*.bak-orig`; `.\install-custom.ps1 -Restore` puts them back.
4. Turkish: gear menu on the bar -> Language.

The exes are not code-signed (SmartScreen / antivirus may warn). Check them against `SHA256SUMS.txt`.

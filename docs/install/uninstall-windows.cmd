@echo off
rem @NAME@ @VER@: double-click to remove the plug-ins in this folder from the all-users plug-in folders.
rem uninstall.cmd -User removes the copy installed for you only.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" -Uninstall %*

@echo off
rem @NAME@ @VER@: double-click to install the plug-ins in this folder for all users (Windows asks for administrator
rem permission). Options: install.cmd -User (only you, no admin), install.cmd satcomp sateq (only those plug-ins).
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*

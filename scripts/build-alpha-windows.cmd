@echo off
rem Alpha build for Windows: double-click to build SatGate + SatVerb and zip them into dist-alpha\.
rem Options: build-alpha-windows.cmd -Install (also install for this user), -Plugins satverb (only those).
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0build-alpha-windows.ps1" %*

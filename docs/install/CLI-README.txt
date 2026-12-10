satcomp @VER@ - command-line renderer (experimental beta)
==========================================================

satcomp renders audio files through the SatComp family offline, without a host: one plug-in or a chain
of them, with presets and settings in real units. Same engines as the plug-ins: at the same block size
the output equals the plug-in's render in a host. Written first for scripts and agents.

EXPERIMENTAL: this binary is here so you can try it without building from source. Flags, setting names
and the JSON summary may still change between releases.

Examples
--------
  satcomp -i in.wav -fx satcomp:preset=Drums_Baked thresh=-18dB -fx satlim ceiling=-1dB -o out.wav
  satcomp -i vox.wav -fx satverb:preset=Mirage -o wet.wav --tail auto:20 --fade-out 3000
  satcomp list                      the plug-ins and their versions
  satcomp params satverb            every setting: id, unit, range, default, choices
  satcomp presets satcomp           factory and user presets
  satcomp diff a.wav b.wav          null test

Input: WAV, FLAC, MP3, AAC (.m4a). Output: WAV or FLAC. --json prints a summary (loudness, true peak,
gain reduction per plug-in). Run satcomp with no arguments for the options. The full reference is
docs/CLI.md in the source: https://github.com/thomchantra/SatComp/blob/main/docs/CLI.md

Install
-------
No installer: copy the binary somewhere on your PATH, or run it from this folder.
  macOS:    the build is universal and not notarized. If macOS blocks it, run once:
              xattr -d com.apple.quarantine satcomp
  Windows:  satcomp.exe; run it from a command prompt or PowerShell.
  Linux:    chmod +x satcomp if the executable bit got lost. No system libraries needed.

User presets are read from the plug-ins' own preset folders, so a preset you save in the plug-in can be
loaded by name.

Bug reports: https://github.com/thomchantra/SatComp/issues (say "CLI", the command line and the platform).

Licence: GPL-3.0-or-later.

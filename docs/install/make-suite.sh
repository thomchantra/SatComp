#!/usr/bin/env bash
# Builds the all-in-one release files from the per-plug-in zips the bundle job made.
#   make-suite.sh <platform> <tag> <dir with the per-plug-in zips> <output dir>
# platform: macOS-universal | Windows-x64 | Linux-x64. Writes SatComp-Suite-<tag>-<platform>.zip (every VST3 / CLAP, the CLI in CLI/,
# one joint manual, a suite INSTALL.txt, install.sh on Linux), SatComp-Suite-Manual-<tag>.pdf (the joint manual: the per-plug-in manuals
# joined in suite order) and, on macOS, SatComp-Suite-<tag>-macOS-universal.pkg (installs for all users).
# Needs pdfunite (poppler) for the joint manual.
set -euo pipefail
export COPYFILE_DISABLE=1
plat="$1"; tag="$2"; zips="$3"; out="$4"
here="$(cd "$(dirname "$0")" && pwd)"
case "$plat" in macOS*) os=macOS ;; Linux*) os=Linux ;; *) os=Windows ;; esac
work="$(mktemp -d)"; dist="$work/dist"; mkdir -p "$dist" "$out"
n=0
for z in "$zips"/*-"$plat".zip; do
  case "$(basename "$z")" in SatComp-Suite*) continue ;; esac
  # the CLI's zip (CLI/satcomp + README.txt) goes in too, but is not a plug-in
  unzip -q -o "$z" -d "$dist"
  case "$(basename "$z")" in satcomp-cli-*) ;; *) n=$((n + 1)) ;; esac
done
[ "$n" -gt 0 ] || { echo "no per-plug-in zips for $plat in $zips"; exit 1; }
rm -f "$dist/INSTALL.txt" "$dist/install.sh" "$dist/install.ps1" "$dist/install.cmd" "$dist/uninstall.cmd"
# joint manual: the per-plug-in manuals (each zip carries its own) joined in suite order, replacing them in the suite zip
manuals=()
for d in SatComp SatXComp SatLim SatDiff SatEQ SatFilt SatGate SatVerb; do
  m=("$dist/$d"-Manual-v*.pdf)
  [ -f "${m[0]}" ] && manuals+=("${m[0]}")
done
if [ "${#manuals[@]}" -gt 0 ]; then
  command -v pdfunite >/dev/null || { echo "pdfunite (poppler) is needed to join the manuals"; exit 1; }
  pdfunite "${manuals[@]}" "$work/manual.pdf"
  rm -f "$dist"/*-Manual-v*.pdf
  cp "$work/manual.pdf" "$dist/SatComp-Suite-Manual-${tag}.pdf"
  cp "$work/manual.pdf" "$(cd "$out" && pwd)/SatComp-Suite-Manual-${tag}.pdf"
fi
sed -e "s/@VER@/${tag}/g" "$here/SUITE-INSTALL-${os}.txt" > "$dist/INSTALL.txt"
if [ "$os" = Linux ]; then
  sed -e "s/@VER@/${tag}/g" "$here/install-suite-linux.sh" > "$dist/install.sh"
  chmod +x "$dist/install.sh"
fi
if [ "$os" = Windows ]; then
  # the same installer as the per-plug-in zips: it installs whatever VST3 / CLAP plug-ins sit next to it
  for f in install-windows.ps1:install.ps1 install-windows.cmd:install.cmd uninstall-windows.cmd:uninstall.cmd; do
    sed -e "s/@NAME@/SatComp suite/g" -e "s/@VER@/${tag}/g" "$here/${f%%:*}" > "$dist/${f##*:}"
  done
fi
zipf="$(cd "$out" && pwd)/SatComp-Suite-${tag}-${plat}.zip"
rm -f "$zipf"
(cd "$dist" && zip -qr "$zipf" .)
echo "wrote $zipf ($n plug-ins)"
if [ "$os" = macOS ]; then
  root="$work/pkgroot/Library/Audio/Plug-Ins"
  mkdir -p "$root/VST3" "$root/CLAP"
  cp -R "$dist"/VST3/*.vst3 "$root/VST3/"
  cp -R "$dist"/CLAP/*.clap "$root/CLAP/"
  pkg="$(cd "$out" && pwd)/SatComp-Suite-${tag}-${plat}.pkg"
  pkgbuild --root "$work/pkgroot" --identifier com.thomchantra.satcomp.suite --version "${tag#v}" --install-location / "$pkg" >/dev/null
  echo "wrote $pkg"
fi
rm -rf "$work"

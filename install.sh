#!/usr/bin/env bash
# SatComp suite installer for macOS and Linux: downloads a release from GitHub and puts the VST3 and CLAP plug-ins in place,
# in a thomchantra/SatComp subfolder of your plug-in folders (hosts scan subfolders).
#
#   curl -fsSL https://raw.githubusercontent.com/thomchantra/SatComp/main/install.sh | bash
#   curl -fsSL https://raw.githubusercontent.com/thomchantra/SatComp/main/install.sh | bash -s -- [options]
#
# Options:
#   --version vX.Y.Z   that release instead of the latest
#   --only a,b         only these plug-ins (satcomp,satxcomp,satlim,satdiff,sateq,satfilt,satgate,satverb)
#   --system           for all users (macOS /Library/Audio/Plug-Ins, Linux /usr/local/lib; uses sudo)
#   --with-cli         also install the experimental satcomp command-line renderer into ~/.local/bin
#   --uninstall        remove the plug-ins (add --system for the all-users copy; --only works too)
#   --zip FILE         install from a suite zip you already have instead of downloading
#
# The download is checked against the release's SHA256SUMS. Copies from before v0.6.0 that sit straight in the VST3 / CLAP
# folders (same names only) are removed, so the host does not list them twice. Presets and themes are never touched.
set -euo pipefail

repo="thomchantra/SatComp"
all="satcomp satxcomp satlim satdiff sateq satfilt satgate satverb"
version="" only="" system=0 cli=0 uninstall=0 zip=""
while [ $# -gt 0 ]; do
  case "$1" in
    --version) version="$2"; shift ;;
    --only) only="$(echo "$2" | tr ',A-Z' ' a-z')"; shift ;;
    --system) system=1 ;;
    --with-cli) cli=1 ;;
    --uninstall) uninstall=1 ;;
    --zip) zip="$2"; shift ;;
    -h|--help) sed -n '2,19p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//' || true; exit 0 ;;
    *) echo "unknown option: $1 (see --help)"; exit 1 ;;
  esac
  shift
done
names="${only:-$all}"
for n in $names; do case " $all " in *" $n "*) ;; *) echo "unknown plug-in: $n (one of: $all)"; exit 1 ;; esac; done

case "$(uname -s)" in
  Darwin) plat=macOS-universal
    if [ $system = 1 ]; then root=/Library/Audio/Plug-Ins; else root="$HOME/Library/Audio/Plug-Ins"; fi
    vroot="$root/VST3"; croot="$root/CLAP" ;;
  Linux) plat=Linux-x64
    [ "$(uname -m)" = x86_64 ] || { echo "the Linux build is x86_64 only (this machine: $(uname -m))"; exit 1; }
    if [ $system = 1 ]; then vroot=/usr/local/lib/vst3; croot=/usr/local/lib/clap; else vroot="$HOME/.vst3"; croot="$HOME/.clap"; fi ;;
  *) echo "this script is for macOS and Linux; on Windows use install.ps1 (see the README)"; exit 1 ;;
esac
sudo=""; [ $system = 1 ] && [ "$(id -u)" != 0 ] && sudo=sudo
sub="thomchantra/SatComp"; vdir="$vroot/$sub"; cdir="$croot/$sub"

remove() { # $1 = folder; the bundles of the plug-ins named
  for n in $names; do
    [ -e "$1/$n.vst3" ] && { $sudo rm -rf "$1/$n.vst3"; echo "  removed  $1/$n.vst3"; }
    [ -e "$1/$n.clap" ] && { $sudo rm -rf "$1/$n.clap"; echo "  removed  $1/$n.clap"; }
  done
  return 0
}

if [ $uninstall = 1 ]; then
  echo "Removing the SatComp plug-ins ($names)"
  remove "$vdir"; remove "$cdir"; remove "$vroot"; remove "$croot"
  for r in "$vroot" "$croot"; do $sudo rmdir "$r/$sub" "$r/thomchantra" 2>/dev/null || true; done
  [ -e "$HOME/.local/bin/satcomp" ] && [ -z "$only" ] && { rm -f "$HOME/.local/bin/satcomp"; echo "  removed  ~/.local/bin/satcomp"; }
  echo "Done. Presets and themes are kept."
  exit 0
fi

need() { command -v "$1" >/dev/null || { echo "this script needs $1"; exit 1; }; }
need curl; need unzip
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT

if [ -z "$zip" ]; then
  if [ -n "$version" ]; then api="https://api.github.com/repos/$repo/releases/tags/$version"
  else api="https://api.github.com/repos/$repo/releases/latest"; fi
  curl -fsSL "$api" -o "$work/release.json" || { echo "could not read the release from GitHub ($api)"; exit 1; }
  tag="$(sed -n 's/^  "tag_name": "\(.*\)",$/\1/p' "$work/release.json" | head -1)"
  asset="SatComp-Suite-$tag-$plat.zip"
  url="$(grep -o "\"browser_download_url\": \"[^\"]*/$asset\"" "$work/release.json" | sed 's/.*": "//; s/"$//' || true)"
  [ -n "$url" ] || { echo "release $tag has no $asset (suite releases start at v0.6.0)"; exit 1; }
  echo "Downloading $asset"
  if [ -t 2 ]; then curl -fL --progress-bar "$url" -o "$work/$asset"; else curl -fsSL "$url" -o "$work/$asset"; fi
  sums="$(grep -o '"browser_download_url": "[^"]*/SHA256SUMS"' "$work/release.json" | sed 's/.*": "//; s/"$//' || true)"
  if [ -n "$sums" ]; then
    curl -fsSL "$sums" -o "$work/SHA256SUMS"
    want="$(awk -v f="$asset" '$2 == f || $2 == "*"f {print $1}' "$work/SHA256SUMS")"
    if command -v sha256sum >/dev/null; then got="$(sha256sum "$work/$asset" | awk '{print $1}')"; else got="$(shasum -a 256 "$work/$asset" | awk '{print $1}')"; fi
    [ -n "$want" ] && [ "$want" = "$got" ] || { echo "checksum mismatch for $asset: not installing"; exit 1; }
    echo "  checksum ok"
  else
    echo "  (this release has no SHA256SUMS: checksum not checked)"
  fi
  zip="$work/$asset"
else
  tag="$(basename "$zip" | sed -n 's/^SatComp-Suite-\(v[^-]*\(-dev\)\{0,1\}\)-.*/\1/p')"
fi
unzip -q "$zip" -d "$work/x"
[ -d "$work/x/VST3" ] || { echo "$(basename "$zip") is not a suite zip (no VST3 folder)"; exit 1; }

echo "Installing SatComp suite ${tag:-} into $vdir and $cdir"
$sudo mkdir -p "$vdir" "$cdir"
remove "$vroot"; remove "$croot" # pre-0.6.0 copies straight in the root folders
for n in $names; do
  if [ -e "$work/x/VST3/$n.vst3" ]; then
    $sudo rm -rf "$vdir/$n.vst3"; $sudo cp -R "$work/x/VST3/$n.vst3" "$vdir/"; echo "  VST3  $vdir/$n.vst3"
  fi
  if [ -e "$work/x/CLAP/$n.clap" ]; then
    $sudo rm -rf "$cdir/$n.clap"; $sudo cp -R "$work/x/CLAP/$n.clap" "$cdir/"; echo "  CLAP  $cdir/$n.clap"
  fi
done
# a curl download carries no quarantine mark, but a zip passed with --zip from a browser may
[ "$plat" = macOS-universal ] && $sudo xattr -dr com.apple.quarantine "$vdir" "$cdir" 2>/dev/null || true

if [ $cli = 1 ] && [ -e "$work/x/CLI/satcomp" ]; then
  mkdir -p "$HOME/.local/bin"
  cp "$work/x/CLI/satcomp" "$HOME/.local/bin/satcomp"; chmod +x "$HOME/.local/bin/satcomp"
  echo "  CLI   ~/.local/bin/satcomp (experimental beta)"
  case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "        ~/.local/bin is not on your PATH: add it to run satcomp by name" ;; esac
fi
[ -n "$(ls "$work/x"/*Manual*.pdf 2>/dev/null)" ] && echo "The manual is in every plug-in: About > OPEN MANUAL."
echo "Done. Rescan plug-ins in your host (REAPER: Options > Preferences > Plug-ins > VST / CLAP > Re-scan)."

#!/usr/bin/env bash
# SatComp suite @VER@ installer for Linux: copies every VST3 and CLAP plug-in in this folder into your plug-in folders, in a
# thomchantra/SatComp subfolder (hosts scan subfolders).
#   bash install.sh            install for you (~/.vst3 and ~/.clap)
#   bash install.sh --system   install for all users (/usr/local/lib/vst3 and /usr/local/lib/clap, uses sudo)
#   bash install.sh --uninstall   remove what this script installed (add --system for the all-users copy)
# Releases before v0.6.0 installed straight into ~/.vst3 and ~/.clap: copies found there (the exact names of the plug-ins in
# this folder only) are removed, so the host does not list them twice.
set -e
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sub="thomchantra/SatComp"

if [ "$1" = "--system" ] || [ "$2" = "--system" ]; then
  vst3_root=/usr/local/lib/vst3; clap_root=/usr/local/lib/clap; sudo=sudo
else
  vst3_root="$HOME/.vst3"; clap_root="$HOME/.clap"; sudo=
fi
vst3_dir="$vst3_root/$sub"; clap_dir="$clap_root/$sub"

shopt -s nullglob
vst3s=("$here"/VST3/*.vst3)
claps=("$here"/CLAP/*.clap)
[ ${#vst3s[@]} -gt 0 ] || { echo "Run this script from the unzipped folder (no VST3/*.vst3 found)."; exit 1; }

remove_old() {
  for p in "${vst3s[@]}"; do t="$vst3_root/$(basename "$p")"; if [ -e "$t" ]; then $sudo rm -rf "$t"; echo "  removed the old copy  $t"; fi; done
  for p in "${claps[@]}"; do t="$clap_root/$(basename "$p")"; if [ -e "$t" ]; then $sudo rm -f "$t"; echo "  removed the old copy  $t"; fi; done
}

if [ "$1" = "--uninstall" ] || [ "$2" = "--uninstall" ]; then
  for p in "${vst3s[@]}"; do $sudo rm -rf "$vst3_dir/$(basename "$p")"; done
  for p in "${claps[@]}"; do $sudo rm -f "$clap_dir/$(basename "$p")"; done
  remove_old
  for r in "$vst3_root" "$clap_root"; do $sudo rmdir "$r/$sub" "$r/thomchantra" 2>/dev/null || true; done
  echo "SatComp suite removed from $vst3_dir and $clap_dir"
  exit 0
fi

$sudo mkdir -p "$vst3_dir" "$clap_dir"
remove_old
for p in "${vst3s[@]}"; do
  $sudo rm -rf "$vst3_dir/$(basename "$p")"
  $sudo cp -r "$p" "$vst3_dir/"
  echo "  VST3  $vst3_dir/$(basename "$p")"
done
for p in "${claps[@]}"; do
  $sudo cp "$p" "$clap_dir/"
  echo "  CLAP  $clap_dir/$(basename "$p")"
done
echo "SatComp suite @VER@ installed. Rescan plug-ins in your host (REAPER: Options > Preferences > Plug-ins > VST/CLAP > Re-scan)."

#!/usr/bin/env bash
# @NAME@ @VER@ installer for Linux: copies the VST3 and CLAP plug-ins into your plug-in folders, in a thomchantra/SatComp
# subfolder (hosts scan subfolders).
#   bash install.sh            install for you (~/.vst3 and ~/.clap)
#   bash install.sh --system   install for all users (/usr/local/lib/vst3 and /usr/local/lib/clap, uses sudo)
#   bash install.sh --uninstall   remove what this script installed (add --system for the all-users copy)
# Releases before v0.6.0 installed straight into ~/.vst3 and ~/.clap: a copy found there (this plug-in's exact name only) is
# removed, so the host does not list the plug-in twice.
set -e
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
plugin="@PLUGIN@"
name="@NAME@"
sub="thomchantra/SatComp"

if [ "$1" = "--system" ] || [ "$2" = "--system" ]; then
  vst3_root=/usr/local/lib/vst3; clap_root=/usr/local/lib/clap; sudo=sudo
else
  vst3_root="$HOME/.vst3"; clap_root="$HOME/.clap"; sudo=
fi
vst3_dir="$vst3_root/$sub"; clap_dir="$clap_root/$sub"

# a pre-0.6.0 copy in the root folder: remove it, say so
remove_old() {
  for t in "$vst3_root/$plugin.vst3" "$clap_root/$plugin.clap"; do
    if [ -e "$t" ]; then $sudo rm -rf "$t"; echo "  removed the old copy  $t"; fi
  done
}
# drop the subfolders once they are empty (another family plug-in may still live there)
prune() {
  for r in "$vst3_root" "$clap_root"; do
    $sudo rmdir "$r/$sub" "$r/thomchantra" 2>/dev/null || true
  done
}

if [ "$1" = "--uninstall" ] || [ "$2" = "--uninstall" ]; then
  $sudo rm -rf "$vst3_dir/$plugin.vst3" "$clap_dir/$plugin.clap"
  remove_old
  prune
  echo "$name removed from $vst3_dir and $clap_dir"
  exit 0
fi

[ -d "$here/VST3/$plugin.vst3" ] || { echo "Run this script from the unzipped folder (VST3/$plugin.vst3 not found)."; exit 1; }

$sudo mkdir -p "$vst3_dir" "$clap_dir"
remove_old
$sudo rm -rf "$vst3_dir/$plugin.vst3" "$clap_dir/$plugin.clap"
$sudo cp -r "$here/VST3/$plugin.vst3" "$vst3_dir/"
$sudo cp "$here/CLAP/$plugin.clap" "$clap_dir/"

echo "$name @VER@ installed:"
echo "  VST3  $vst3_dir/$plugin.vst3"
echo "  CLAP  $clap_dir/$plugin.clap"
echo "Rescan plug-ins in your host (REAPER: Options > Preferences > Plug-ins > VST/CLAP > Re-scan)."

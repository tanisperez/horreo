#!/usr/bin/env bash
# Regenerates the screenshots of the website into site/img/, light and dark:
#
#   site/screenshots/capture.sh [SHOT...]      (make screenshots takes them all)
#
# The release binary runs in a headless sway of its own, inside bubblewrap with the made-up home of
# demo_home.py as /home/alex: nothing shows on the desktop, no real folder can appear, and the
# trash, the clipboard and the settings of the user are never touched.
# Needs sway, wtype, grim, jq, bwrap and ImageMagick.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
bin=$root/target/release/horreo
out=$root/site/img
work=$root/target/screenshots
# Logical size. At this scale the images are 1800 x 1125.
width=1200 height=750 scale=1.5
all=(hero gallery columns list quicklook find conflict settings network)

die() { echo "capture.sh: $*" >&2; exit 1; }
for tool in sway swaymsg wtype grim jq bwrap magick; do
    command -v "$tool" >/dev/null || die "$tool not found"
done
[[ -x $bin ]] || die "no release binary, run make release first"

mkdir -p "$work" "$out"
runtime=$(mktemp -d)
chmod 700 "$runtime"
sway_pid='' app_pid=''
cleanup() {
    [[ -z $app_pid ]] || kill "$app_pid" 2>/dev/null || true
    [[ -z $sway_pid ]] || kill "$sway_pid" 2>/dev/null || true
    rm -rf "$runtime"
}
trap cleanup EXIT

# The compositor.
cat >"$work/sway.conf" <<CONF
output HEADLESS-1 resolution 2100x1350 position 0 0 scale $scale
default_border none
default_floating_border none
focus_follows_mouse no
for_window [all] floating enable
seat * hide_cursor 1
CONF
export XDG_RUNTIME_DIR=$runtime
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK DBUS_SESSION_BUS_ADDRESS
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c "$work/sway.conf" >"$work/sway.log" 2>&1 &
sway_pid=$!
for _ in $(seq 50); do
    sleep 0.1
    SWAYSOCK=$(find "$runtime" -name 'sway-ipc.*.sock' | head -n 1)
    WAYLAND_DISPLAY=$(find "$runtime" -name 'wayland-?' -printf '%f\n' | head -n 1)
    [[ -z $SWAYSOCK || -z $WAYLAND_DISPLAY ]] || break
done
[[ -n $SWAYSOCK && -n $WAYLAND_DISPLAY ]] || die "sway did not start, see $work/sway.log"
export SWAYSOCK WAYLAND_DISPLAY

# keys ARGS: wtype, with a Shift first so the client takes its keymap before the keys that matter.
keys() { wtype -k Shift_L -s 120 "$@"; sleep 0.4; }
ctrl() { keys -M ctrl -k "$1" -m ctrl; }

# launch THEME VIEW FOLDER...: a fresh home and the app on it, one tab per folder.
launch() {
    local theme=$1 view=$2 home=$work/run
    shift 2
    rm -rf "$home"
    cp -a --sparse=always "$work/home" "$home"
    cat >"$home/.config/horreo/settings.toml" <<TOML
language = "en"
theme = "$theme"
view = "$view"
icon_size = ${ICON_SIZE:-84}
rounded_corners = false
check_updates = false
show_whats_new = false
favorites = ["/home/alex/Projects"]
servers = ["smb://nas.local"]
TOML
    local folders=() folder
    for folder in "$@"; do folders+=("/home/alex/$folder"); done
    bwrap --ro-bind / / --dev-bind /dev /dev --proc /proc --tmpfs /tmp --tmpfs /home --tmpfs /run \
        --bind "$home" /home/alex --ro-bind "$bin" /tmp/horreo \
        --bind "$runtime" /tmp/runtime --unshare-pid --die-with-parent --chdir /home/alex \
        --clearenv --setenv HOME /home/alex --setenv PATH /usr/bin --setenv LANG en_US.UTF-8 \
        --setenv XDG_RUNTIME_DIR /tmp/runtime --setenv WAYLAND_DISPLAY "$WAYLAND_DISPLAY" \
        /tmp/horreo "${folders[@]}" >"$work/app.log" 2>&1 &
    app_pid=$!
    local _
    for _ in $(seq 60); do
        sleep 0.25
        [[ -z $(rect) ]] || break
    done
    [[ -n $(rect) ]] || die "the window did not open, see $work/app.log"
    # The window may still be opening and miss the first one.
    for _ in $(seq 10); do
        swaymsg -q "[app_id=codes.tanis.horreo] resize set $width $height, move position 60 60"
        sleep 0.4
        [[ $(rect) != "60,60 ${width}x$height" ]] || break
    done
    [[ $(rect) == "60,60 ${width}x$height" ]] || die "the window did not take its size: $(rect)"
    sleep 1
}

# The window as grim wants it: X,Y WxH.
rect() {
    swaymsg -t get_tree | jq -r '.. | objects | select(.app_id? == "codes.tanis.horreo")
        | .rect | "\(.x),\(.y) \(.width)x\(.height)"' | head -n 1
}

quit() {
    kill "$app_pid" 2>/dev/null || true
    wait "$app_pid" 2>/dev/null || true
    app_pid=''
    sleep 0.3
}

# save NAME THEME: captures the window and closes it.
save() {
    grim -g "$(rect)" "$work/$1-$2.png"
    magick "$work/$1-$2.png" -quality 88 -define webp:method=6 "$out/$1-$2.webp"
    echo "$1-$2.webp $(magick identify -format '%wx%h' "$out/$1-$2.webp")"
    quit
}

shot() {
    local name=$1 theme=$2
    case $name in
    hero)
        ICON_SIZE=150 launch "$theme" icons Documents "Pictures/North 2026" Projects
        ctrl Tab
        ;;
    gallery)
        launch "$theme" gallery "Pictures/North 2026"
        keys "Cou"
        ;;
    columns)
        launch "$theme" columns Documents/Travel
        keys "Beach"
        ;;
    list)
        launch "$theme" list Documents
        keys "Inv" && keys -k Right
        ;;
    quicklook)
        launch "$theme" icons "Pictures/North 2026"
        keys "Fis" && sleep 1 && keys -k space
        ;;
    find)
        launch "$theme" icons Documents
        ctrl f && keys "invoice"
        ;;
    conflict)
        launch "$theme" icons Pictures "Pictures/North 2026"
        keys "Fis" && ctrl c && sleep 0.5 && ctrl Tab && ctrl v && sleep 1
        ;;
    settings)
        launch "$theme" icons "Pictures/North 2026"
        ctrl comma
        ;;
    network)
        launch "$theme" icons Documents
        ctrl k && keys "connect" && keys -k Return && sleep 2
        ;;
    *) die "unknown shot $name (${all[*]})" ;;
    esac
    sleep 1.5
    save "$name" "$theme"
}

rm -rf "${work:?}/home"
python3 "$root/site/screenshots/demo_home.py" "$work/home"
[[ $# -gt 0 ]] || set -- "${all[@]}"
for name in "$@"; do
    for theme in ${THEMES:-light dark}; do shot "$name" "$theme"; done
done

#!/usr/bin/env bash
#
# Records the README's demo, `site/content/assets/demo-light.gif` and
# `demo-dark.gif`: astli formatting, linting, checking and testing the
# example package in `counter/`, beside Neovim showing what `astli lsp`
# reports as the files change. `render.sh dark` records one of them. Needs
# vhs (and the ffmpeg it uses), tmux, Neovim 0.11 or later, Verilator, and
# the Fira Code font.
#
# The package is copied out of the checkout and recorded there, so the
# example stays unformatted. A diagnostic names a file astli found by its
# absolute path, so the copy sits where that path is short and names no one.

set -euo pipefail

cd "$(dirname "$0")/../.."
root=$PWD

if [[ -d /Users/Shared ]]; then
    default=/Users/Shared/counter
else
    default=/tmp/counter
fi
export DEMO_DIR=${DEMO_DIR:-$default}
export DEMO_HOME=$root/scripts/demo
# Where Neovim listens, so the recording can tell it which file to show.
export DEMO_NVIM=$DEMO_DIR.sock

cargo build --quiet --release -p astli-cli
export PATH=$root/target/release:$PATH

work=$(mktemp -d)
cleanup() {
    tmux -L astli-demo kill-server 2>/dev/null || true
    rm -rf "${DEMO_DIR:?}" "$DEMO_NVIM"
}
trap 'cleanup; rm -rf "${work:?}"' EXIT

# vhs fills its padding grey when its margin is an image, so it records the
# window alone, and ffmpeg sets it on the gradient: rounded, over a shadow.
# The mask that rounds it is the same for both themes.
width=$(awk '$1 == "Set" && $2 == "Width" { print $3 }' scripts/demo/demo.tape)
height=$(awk '$1 == "Set" && $2 == "Height" { print $3 }' scripts/demo/demo.tape)
margin=60 radius=12 blur=40
ffmpeg -v error -f lavfi -i "color=white:s=${width}x${height}" -frames:v 1 \
    -vf "format=gray,geq=lum='255*clip($radius+0.5-hypot(max(0,abs(X-(W-1)/2)-((W-1)/2-$radius)),max(0,abs(Y-(H-1)/2)-((H-1)/2-$radius))),0,1)'" \
    "$work/mask.png"

themes=("$@")
[[ ${#themes[@]} -gt 0 ]] || themes=(light dark)
for theme in "${themes[@]}"; do
    export DEMO_THEME=$theme
    cleanup
    cp -R scripts/demo/counter "$DEMO_DIR"

    # The tape takes the theme's colours where it marks them.
    awk -v theme="scripts/demo/$theme.tape" \
        '/^# THEME:/ { while ((getline line < theme) > 0) print line; next } { print }' \
        scripts/demo/demo.tape >"$work/$theme.tape"
    vhs "$work/$theme.tape" --output "$work/$theme.gif"

    # What stays still, the gradient and the shadow, is drawn once.
    ffmpeg -v error -y -i "scripts/demo/background-$theme.jpg" -i "$work/mask.png" -frames:v 1 \
        -filter_complex "
            [0:v]scale=$((width + 2 * margin)):$((height + 2 * margin)),format=rgba[bg];
            [1:v]format=gray,pad=$((width + 2 * blur)):$((height + 2 * blur)):$blur:$blur:black,boxblur=$((blur / 2)):2[blurred];
            color=black:s=$((width + 2 * blur))x$((height + 2 * blur)),format=rgba[black];
            [black][blurred]alphamerge,colorchannelmixer=aa=0.3[shadow];
            [bg][shadow]overlay=$((margin - blur)):$((margin - blur + 14))" \
        "$work/stage.png"
    ffmpeg -v error -y \
        -loop 1 -i "$work/stage.png" \
        -i "$work/$theme.gif" \
        -i "$work/mask.png" \
        -filter_complex "
            [1:v]format=rgba[frame];
            [2:v]format=gray[mask];
            [frame][mask]alphamerge[win];
            [0:v][win]overlay=$margin:$margin:shortest=1,split[a][b];
            [a]palettegen=stats_mode=diff[palette];
            [b][palette]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle" \
        -loop 0 "site/content/assets/demo-$theme.gif"
done

#!/usr/bin/env bash
#
# The demo's screen: a shell on the left, and on the right Neovim with
# `astli lsp`, listening where the recording can tell it which file to
# show. `render.sh` exports what it reads. `-u` because tmux otherwise
# draws a diagnostic's box characters as `_` in a terminal it cannot tell
# takes UTF-8.

set -euo pipefail

cd "$DEMO_DIR"
if [[ $DEMO_THEME == dark ]]; then
    border='#30363d'
else
    border='#d0d7de'
fi
exec tmux -u -L astli-demo -f "$DEMO_HOME/tmux.conf" new-session -s demo \
    "bash --noprofile --rcfile '$DEMO_HOME/bashrc'" \; \
    split-window -h -l 47% \
    "nvim --clean -u '$DEMO_HOME/init.lua' -i NONE --listen '$DEMO_NVIM' rtl/counter.sv" \; \
    set -g pane-border-style "fg=$border" \; \
    set -g pane-active-border-style "fg=$border" \; \
    select-pane -L

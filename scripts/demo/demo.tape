# The README's demo. `render.sh` records it and sets it on its background,
# reading the window's size from `Width` and `Height`; run that rather than
# vhs.
#
# Everything is typed in the shell on the left; Neovim on the right reads
# each file again as it changes, and shows what `astli lsp` reports.

Require tmux
Require nvim
Require astli

Set Shell "bash"
Set FontFamily "Fira Code"
Set FontSize 17
Set LineHeight 1.15
Set Width 1760
Set Height 960
Set Padding 20
Set WindowBar Colorful
Set WindowBarSize 36
Set TypingSpeed 40ms
Set Framerate 25
# THEME: `render.sh` puts `light.tape` or `dark.tape` here.

Hide
Type '"$DEMO_HOME/session.sh"'
Enter
Sleep 3s
Show

# The editor already shows what the language server finds.
Sleep 2s

Type "astli fmt"
Sleep 300ms
Enter
Sleep 1.5s

Type "astli lint"
Sleep 300ms
Enter
Sleep 3s

Type "sed -i 's/count_o = /count_o <= /' rtl/counter.sv"
Sleep 300ms
Enter
Sleep 1.8s

# Neovim turns to the testbench as the shell is cleared.
Hide
Type `nvim --server "$DEMO_NVIM" --remote-send '<Cmd>edit tb/tb_counter.sv<CR>'; clear`
Enter
Sleep 300ms
Show

Type "astli check"
Sleep 300ms
Enter
Sleep 3s

Type "sed -i 's/enable_i/en_i/' tb/tb_counter.sv && astli fmt"
Sleep 300ms
Enter
Sleep 2s

Hide
Type "clear"
Enter
Sleep 300ms
Show

Type "astli test"
Sleep 300ms
Enter
Sleep 5s

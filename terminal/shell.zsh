#!/bin/zsh -f
# The lower pane: your own zsh setup plus the home prompt. Leaving it closes the window.
YZKR_USER_ZDOTDIR=${ZDOTDIR:-$HOME} ZDOTDIR=$YZKR_TERMINAL/zsh /bin/zsh -l -i
tmux kill-session

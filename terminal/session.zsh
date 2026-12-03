#!/bin/zsh -f
# One window: a fixed header pane above a zsh pane.
export YZKR_TERMINAL=${0:A:h}
export LANG=${LANG:-en_US.UTF-8}
path=(/opt/homebrew/bin $path)
tm=(tmux -u -L ${YZKR_SOCKET:-yzkr} -f $YZKR_TERMINAL/tmux.conf)
size=(${=$(stty size)})
shell=$($tm new-session -d -P -F '#{pane_id}' -x $size[2] -y $size[1] -c $PWD \
  -e YZKR_TERMINAL=$YZKR_TERMINAL "exec $YZKR_TERMINAL/shell.zsh") || exit 1
height=8; (( size[1] < 20 )) && height=2
header=$($tm split-window -d -b -v -l $height -t $shell -P -F '#{pane_id}' "exec $YZKR_TERMINAL/header.zsh")
$tm set -p -t $header @header 1
$tm select-pane -d -t $header
$tm select-pane -t $shell
# Typing while scrolled up goes back to the prompt and types, as in other Mac terminals.
keys=(Space Enter BSpace Tab Up Down Left Right DC C-a C-c C-d C-e C-l C-r C-u C-w)
for c in {a..z} {A..Z} {0..9} . / - _ '~' '|' '=' + '*' '?' '!' ':' ',' '<' '>' '@' '%' '^' '&' '(' ')' '[' ']' '{' '}' '#' '$' '"' "'" '`' ä ö ü Ä Ö Ü ß; keys+=$c
for k in $keys; $tm bind -T copy-mode -- $k send -X cancel '\;' send-keys -- $k
exec $tm attach -t $shell ';' set destroy-unattached on

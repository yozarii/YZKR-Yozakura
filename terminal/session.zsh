#!/bin/zsh -f
# One window: asks Ghostty for the header split, then runs your shell below it.
export YZKR_TERMINAL=${0:A:h}
export LANG=${LANG:-en_US.UTF-8}
typeset -U path
path=(/opt/homebrew/bin $path)
[[ -d /opt/homebrew/opt/rustup/bin ]] && path+=(/opt/homebrew/opt/rustup/bin)
lines=$YZKR_TERMINAL/lines/target/release/yzkr-lines
header=$YZKR_TERMINAL/lines/target/release/yzkr-header
cache=${YZKR_CACHE:-$HOME/Library/Caches/yzkr-terminal}

# The header waits for this file before it looks after its own height.
own=$(tty)
ready=${TMPDIR:-/tmp}/yzkr-ready.$$
rm -f $ready
command="${(q)header} $$ $own ${(q)ready}"
if [[ ! -x $header ]]; then
  print -r -- "yzkr: no top section, build it with: cargo build --release --manifest-path $YZKR_TERMINAL/lines/Cargo.toml"
elif problem=$(osascript -l JavaScript $YZKR_TERMINAL/ghostty.js open $own $command 2>&1 >/dev/null); then
  : >| $ready
else
  print -r -- "yzkr: the top section could not be set up: ${problem##*Error: }"
fi

export YZKR_USER_ZDOTDIR=${ZDOTDIR:-$HOME}
export YZKR_SHELL_PID=$$
export ZDOTDIR=$YZKR_TERMINAL/zsh
if [[ -x $lines ]]; then
  $lines /bin/zsh -l -i
else
  print -r -- "yzkr: no line counts, build them with: cargo build --release --manifest-path $YZKR_TERMINAL/lines/Cargo.toml"
  /bin/zsh -l -i
fi
# Clean up this window's workspace and mode feeds before closing the tab.
rm -f -- "$cache/ws-$$.json" "$cache/ws-$$.json.tmp."*(N) "$cache/mode-$$" "$cache/mode-$$.tmp."*(N)
# You left the shell: close the header and this surface together.
osascript -l JavaScript $YZKR_TERMINAL/ghostty.js closetab $own &>/dev/null

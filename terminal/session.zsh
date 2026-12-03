#!/bin/zsh -f
# One window: asks Ghostty for the header split, then becomes your shell below it.
export YZKR_TERMINAL=${0:A:h}
export LANG=${LANG:-en_US.UTF-8}
path=(/opt/homebrew/bin $path)
lines=$YZKR_TERMINAL/lines/target/release/yzkr-lines

# The header touches this once it has its height, so the first prompt lands in place.
ready=${TMPDIR:-/tmp}/yzkr-ready.$$
rm -f $ready
command="/bin/zsh -f ${(q)YZKR_TERMINAL}/header.zsh $$ $(tty) ${(q)ready}"
if problem=$(osascript -l JavaScript $YZKR_TERMINAL/ghostty.js split $(tty) $command 2>&1 >/dev/null); then
  for i in {1..80}; do [[ -e $ready ]] && break; sleep 0.05; done
  rm -f $ready
else
  print -r -- "yzkr: the top section could not be set up: ${problem##*Error: }"
fi

export YZKR_USER_ZDOTDIR=${ZDOTDIR:-$HOME}
export ZDOTDIR=$YZKR_TERMINAL/zsh
[[ -x $lines ]] && exec $lines /bin/zsh -l -i
print -r -- "yzkr: no line counts, build them with: cargo build --release --manifest-path $YZKR_TERMINAL/lines/Cargo.toml"
exec /bin/zsh -l -i

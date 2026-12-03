#!/bin/zsh -f
# The pinned header, a Ghostty split above the shell. Redraws each minute and when
# the window changes size, keeps its height and never keeps the keyboard.
#   header.zsh SHELL_PID SHELL_TTY [READY_FILE]
zmodload zsh/datetime zsh/mathfunc zsh/zselect
zmodload -F zsh/stat b:zstat
shell_pid=$1 shell_tty=$2 ready=$3 own_tty=$(tty)
export LANG=${LANG:-en_US.UTF-8}
export YZKR_TERMINAL=${YZKR_TERMINAL:-${0:A:h}}
source $YZKR_TERMINAL/status.zsh

rgb() { printf '\e[38;2;%d;%d;%dm' 0x${1[1,2]} 0x${1[3,4]} 0x${1[5,6]} }
pink=$(rgb ff4fa3) yellow=$(rgb ffe680) purple=$(rgb b58cff) orange=$(rgb ffa45c)
text=$(rgb f2dcff) muted=$(rgb 9c85b8) cyan=$(rgb 7ad7ff) off=$'\e[0m' bold=$'\e[1m'

system="macOS $(sw_vers -productVersion) · zsh · $([[ $(uname -m) == arm64 ]] && print 'Apple silicon' || print Intel)"
sun=(
  "              "
  "$yellow    ▄▄▄▄▄▄    "
  "$yellow ▄██████████▄ "
  "$orange██████████████"
  "$orange▀▀▀▀▀▀▀▀▀▀▀▀▀▀"
  "$pink ▀▀▀▀▀▀▀▀▀▀▀▀ "
  "$pink   ▀▀▀▀▀▀▀▀   "
)
item() { print -n -- "$pink${(r:9:)1}$3$2" }

np_line() {
  local v=$(cached np)
  [[ $v == — ]] && item np $v $muted || item np $v $text
}
kaika_line() {
  local v=$(cached kaika)
  case $v in
    (—) item kaika $v $muted ;;
    (0) item kaika 'up to date' $text ;;
    (1) item kaika '1 upgrade' $orange ;;
    (*) item kaika "$v upgrades" $orange ;;
  esac
}
vpn_line() {
  local v=$(cached vpn)
  case $v in
    (connected) item vpn $v $cyan ;;
    (—) item vpn $v $muted ;;
    (*) item vpn $v $orange ;;
  esac
}

draw() {
  local -a size=(${=$(stty size)}) rows
  local time title gap i
  strftime -s time '%l:%M %p' $EPOCHSECONDS; time=${time# }
  title="$pink${bold}YZKR / / home base$off     $yellow●$off     ${purple}おかえり"
  # Cells used: sun 14, space 3, title 18+5+1+5+8, and one spare on the right.
  gap=$(( size[2] - 1 - 17 - 37 - $#time - 1 )); (( gap < 2 )) && gap=2
  # `running` appears once miru tracks processes; music waits for a player.
  rows=(
    "$title${(l:$gap:):-}$yellow$bold$time"
    "$purple$system"
    "$(np_line)"
    "$(kaika_line)"
    "$(vpn_line)"
    ""
    ""
  )
  # No scrollback: wipe it whenever something pushed lines up there.
  print -n '\e[?25l\e[?7l\e[3J\e[H'
  if (( size[1] < 7 )); then
    print -n -- " $rows[1]$off\e[K\e[J"
  else
    print -n '\e[K'
    for i in {1..7}; print -n -- "\n $sun[i]$off   $rows[i]$off\e[K"
    print -n '\e[J'
  fi
  # Tells Ghostty nothing is running here, so closing a window does not ask on its account.
  print -n '\e]133;A;redraw=0\a\e]133;B\a'
}

state() { print -r -- "$(stty size) $(( EPOCHSECONDS / 60 )) $(cached np) $(cached kaika) $(cached vpn)" }
ghostty() { osascript -l JavaScript $YZKR_TERMINAL/ghostty.js do "$@" &>/dev/null }
rows() { local -a size=(${=$(stty size)}); print $size[1] }
# Eight rows, or only the title in a short window.
wanted() {
  local -a below=(${=$(stty size <$shell_tty)})
  (( $(rows) + below[1] < 20 )) && print 2 || print 8
}

# Moves the divider until the header has its height. Ghostty resizes in screen
# units, so learn how many make a row from what each step did.
fit() {
  local -F per=20
  local -i i have want after
  for i in {1..6}; do
    have=$(rows) want=$(wanted)
    (( have == want )) && return
    if (( have > want )); then ghostty $own_tty resize_split:up,$(( int(rint((have - want) * per)) ))
    else ghostty $own_tty resize_split:down,$(( int(rint((want - have) * per)) )); fi
    zsleep 0.15
    after=$(rows)
    if (( after == have )); then (( per *= 1.5 ))
    else (( per *= abs(have - want) * 1.0 / abs(have - after) )); fi
  done
}
zsleep() { zselect -t $(( int($1 * 100) )) }

# Hand the keyboard back to the shell below.
give_back() { ghostty $own_tty goto_split:down }

stty -echo -icanon
# 1004 reports when the header gets focus.
print -n '\e[?1004h'
settled=$(rows)
seen=$(state)
draw
# session.zsh sizes the split; wait until it is done.
if [[ -n $ready ]]; then
  for i in {1..150}; do [[ -e $ready ]] && break; zsleep 0.02; done
  rm -f $ready
fi
fit
settled=$(rows)

while kill -0 $shell_pid 2>/dev/null; do
  refresh_all
  now=$(state)
  [[ $now != $seen ]] && { seen=$now; draw }
  # Waits half a second unless something is typed or focus changes.
  if read -r -s -k 1 -t 0.5 key; then
    if [[ $key == $'\e' ]] && read -r -s -k 2 -t 0.05 rest && [[ $rest == '[I' ]]; then give_back; fi
    continue
  fi
  # A moved divider or resized window: act once the size has stopped changing.
  have=$(rows)
  if (( have != settled )); then
    zsleep 0.3
    if (( $(rows) == have )); then fit; settled=$(rows); fi
  fi
done
# The shell is gone. Ghostty would keep this split open, so ask for it to close.
osascript -l JavaScript $YZKR_TERMINAL/ghostty.js close $own_tty &>/dev/null

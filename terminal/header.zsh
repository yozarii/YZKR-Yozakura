#!/bin/zsh -f
# The pinned header. Redraws each minute and when the window changes size.
zmodload zsh/datetime zsh/zselect
zmodload -F zsh/stat b:zstat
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
  print -n '\e[?25l\e[?7l\e[H'
  if (( size[1] < 7 )); then
    print -n -- " $rows[1]$off\e[K\e[J"
  else
    print -n '\e[K'
    for i in {1..7}; print -n -- "\n $sun[i]$off   $rows[i]$off\e[K"
    print -n '\e[J'
  fi
}

# Signals proved unreliable for noticing a resize, so look twice a second.
state() { print -r -- "$(stty size) $(( EPOCHSECONDS / 60 )) $(cached np) $(cached kaika) $(cached vpn)" }
while true; do
  refresh_all
  seen=$(state)
  draw
  while [[ $(state) == $seen ]]; do zselect -t 50; refresh_all; done
done

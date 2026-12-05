# Status values. Each is looked up in the background and cached, so the header
# never waits. Only a short state is kept: never account details or vault items.
cache=${YZKR_CACHE:-$HOME/Library/Caches/yzkr-terminal}
mkdir -p $cache

kaika=$YZKR_TERMINAL/../bin/kaika
[[ -x $kaika ]] || kaika=$HOME/YZKR/bin/kaika
[[ -x $kaika ]] || kaika=kaika

look_np() {
  local out
  out=$(command np whoami </dev/null 2>&1) || return 1
  case ${(L)out} in
    (*'session expired'*|*'not signed in'*|*'signed out'*) print 'signed out' ;;
    (*unlocked*) print unlocked ;;
    (*locked*) print locked ;;
    (*email*) print 'signed in' ;;
    (*) return 1 ;;
  esac
}

# The number of packages with a newer version.
look_kaika() {
  local out
  out=$($kaika outdated --json </dev/null 2>/dev/null) || return 1
  [[ $out == \[* ]] || return 1
  print $(( ${#${(s:"package":)out}} - 1 ))
}

# A VPN is on when the default route goes through a tunnel.
look_vpn() {
  local line
  for line in ${(f)"$(route -n get default 2>/dev/null)"}; do
    [[ $line == *interface:\ utun* ]] && { print connected; return }
    [[ $line == *interface:* ]] && { print off; return }
  done
  print offline
}

mtime() { local -a t; zstat -A t +mtime $1 2>/dev/null && print $t[1] || print 0 }

# refresh name seconds [file]: look again when that old, when file changed since,
# or when the shell left name.poke.
refresh() {
  local name=$1 ttl=$2 watch=$3 stamp=$cache/$1.stamp
  local -i last=$(mtime $stamp)
  # After a failure (offline, say) try again in ten minutes.
  [[ -e $cache/$name.failed ]] && (( ttl > 600 )) && ttl=600
  if [[ -e $cache/$name.poke ]]; then
    rm -f $cache/$name.poke
  else
    (( EPOCHSECONDS - last < ttl )) && { [[ -z $watch ]] || (( $(mtime $watch) <= last )) } && return
  fi
  : >| $stamp
  {
    if val=$(look_$name); then
      print -r -- $val >| $cache/$name.new.$$ && mv -f $cache/$name.new.$$ $cache/$name
      rm -f $cache/$name.failed
    else
      : >| $cache/$name.failed
      # An old vault state could be wrong now, so show none.
      [[ $name == np ]] && rm -f $cache/$name
    fi
    # Looking may itself touch the watched file.
    : >| $stamp
  } &>/dev/null &!
}

cached() { [[ -r $cache/$1 ]] && print -r -- "$(<$cache/$1)" || print -- — }

refresh_all() {
  refresh vpn 10
  refresh np 120
  refresh kaika 21600 $HOME/.kaika/manifest.toml
}

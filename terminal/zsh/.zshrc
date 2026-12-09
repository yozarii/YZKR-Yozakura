# Your own .zshrc, then the home prompt and the closing line.
ZDOTDIR=$YZKR_USER_ZDOTDIR
: ${HISTFILE:=$ZDOTDIR/.zsh_history}
[[ -r $ZDOTDIR/.zshrc ]] && source $ZDOTDIR/.zshrc

typeset -U path
[[ -d /opt/homebrew/opt/rustup/bin ]] && path+=(/opt/homebrew/opt/rustup/bin)

zmodload zsh/datetime
zmodload -F zsh/files b:zf_mv 2>/dev/null
setopt prompt_subst
unsetopt prompt_sp

# yzkr-lines counts the output between these two markers and answers on a pipe.
# Programs started from here are not told about it.
[[ -n $YZKR_LINES_FD ]] && typeset +x YZKR_LINES_FD

# Per-session workspace and mode feeds read by yzkr-header via kqueue (zero polling).
# Unexported so nested subshells do not overwrite or delete this tab's files.
_yzkr_cache=${YZKR_CACHE:-$HOME/Library/Caches/yzkr-terminal}
_yzkr_ws=
_yzkr_mode=
if [[ -n $YZKR_WORKSPACE ]]; then
  _yzkr_ws=$YZKR_WORKSPACE
  if [[ -n $YZKR_SHELL_PID ]]; then
    _yzkr_mode="$_yzkr_cache/mode-${YZKR_SHELL_PID}"
    typeset +x YZKR_SHELL_PID
  elif [[ ${_yzkr_ws:t} == ws-*.json ]]; then
    _yzkr_mode="${_yzkr_ws:h}/mode-${${${_yzkr_ws:t}#ws-}%.json}"
  fi
  typeset +x YZKR_WORKSPACE
elif [[ -n $YZKR_SHELL_PID ]]; then
  _yzkr_ws="$_yzkr_cache/ws-${YZKR_SHELL_PID}.json"
  _yzkr_mode="$_yzkr_cache/mode-${YZKR_SHELL_PID}"
  typeset +x YZKR_SHELL_PID
fi
_yzkr_exit=0

# Tells Ghostty the current directory (OSC 7) so ⌘T and ⌘N inherit it even with
# shell-integration = none. Pure zsh (no forks), percent-encoding unsafe bytes.
_yzkr_osc7() {
  local p=$PWD out= hex
  if [[ $p != *[^a-zA-Z0-9/._~-]* ]]; then
    printf '\e]7;file://%s%s\a' "$HOST" "$p"
    return
  fi
  local LC_ALL=C c
  local -i i
  for (( i = 1; i <= $#p; i++ )); do
    c=$p[i]
    case $c in
      ([a-zA-Z0-9/._~-]) out+=$c ;;
      (*) printf -v hex '%%%02X' "'$c"; out+=$hex ;;
    esac
  done
  printf '\e]7;file://%s%s\a' "$HOST" "$out"
}

_yzkr_preexec() {
  _yzkr_start=$EPOCHREALTIME
  local -a words=(${(z)3})
  _yzkr_np=${words[(Ie)np]}
  # 133;C: the command's output starts here.
  printf '\e]133;C\a'
  [[ -n $YZKR_LINES_FD ]] && printf '\e]7771;s\a'
}

# Sets reply=(id lines partial cleared) for the command that just ended.
_yzkr_count() {
  [[ -n $YZKR_LINES_FD ]] || return 1
  printf '\e]7771;e;%d\a' $(( ++_yzkr_seq ))
  while read -r -t 2 -u $YZKR_LINES_FD -A reply; do
    (( reply[1] == _yzkr_seq )) && return 0
  done
  return 1
}

# Prints " ─❯ done · 4 lines · 0.1s" under the command that just ended.
_yzkr_close() {
  local code=$1 took lines= word=done color='#ffe680' note=
  local -F secs=$(( EPOCHREALTIME - _yzkr_start ))
  local -i ms='secs * 1000 + 0.5'
  if (( ms < 1000 )); then
    took=${ms}ms
  elif (( secs < 60 )); then
    printf -v took '%.1fs' $secs
  else
    local -i s=secs
    took="$(( s / 60 ))m $(( s % 60 ))s"
  fi
  if _yzkr_count; then
    # `clear` gets no closing line.
    (( reply[4] )) && return 1
    lines=$reply[2]
    # Output that did not end its last line.
    (( reply[3] )) && print
  fi
  (( code )) && { word=failed color='#ff4f7b' }
  [[ $lines == 0 ]] && (( ! code )) && return 0
  [[ -n $lines ]] && (( lines > 0 )) && { note=" · $lines line"; (( lines == 1 )) || note+=s }
  print -P " %F{#b58cff}─%F{$color}❯ $word%F{#9c85b8}$note · $took%f"
}

_yzkr_json_str() {
  local s=$1
  s=${s//\\/\\\\}
  s=${s//\"/\\\"}
  s=${s//$'\n'/\\n}
  s=${s//$'\r'/\\r}
  s=${s//$'\t'/\\t}
  REPLY="\"$s\""
}

_yzkr_ws_write() {
  [[ -n $_yzkr_ws ]] || return
  local dir=${_yzkr_ws:h}
  [[ -d $dir ]] || mkdir -p -- "$dir" 2>/dev/null || return
  local tmp="${_yzkr_ws}.tmp.$$"
  local cwd_j branch_j dirty_j ab_j
  _yzkr_json_str "$PWD"; cwd_j=$REPLY
  _yzkr_json_str "$_yzkr_git_branch"; branch_j=$REPLY
  _yzkr_json_str "$_yzkr_git_dirty"; dirty_j=$REPLY
  _yzkr_json_str "$_yzkr_git_ab"; ab_j=$REPLY
  local code=${_yzkr_exit:-0}
  print -r -- "{\"cwd\":${cwd_j},\"git_branch\":${branch_j},\"git_dirty\":${dirty_j},\"git_ahead_behind\":${ab_j},\"last_exit\":${code}}" >| "$tmp" 2>/dev/null || return
  if (( $+builtins[zf_mv] )); then
    zf_mv -f -- "$tmp" "$_yzkr_ws" 2>/dev/null
  else
    command mv -f -- "$tmp" "$_yzkr_ws" 2>/dev/null
  fi
}

_yzkr_ws_cleanup() {
  [[ -n $_yzkr_ws ]] && rm -f -- "$_yzkr_ws" "${_yzkr_ws}.tmp.$$" 2>/dev/null
  [[ -n $_yzkr_mode ]] && rm -f -- "$_yzkr_mode" "${_yzkr_mode}.tmp.$$" 2>/dev/null
}

# Controls this tab's header height (toggle | strip | default | expanded | 2 | 8 | 15).
header() {
  local mode
  case ${1:-toggle} in
    (toggle) mode=toggle ;;
    (strip|2) mode=strip ;;
    (default|8) mode=default ;;
    (expand|expanded|15) mode=expanded ;;
    (-h|--help)
      print "usage: header [toggle | strip | default | expanded | 2 | 8 | 15]"
      return 0
      ;;
    (*)
      print -ru2 -- "header: unknown mode '$1' (expected: toggle, strip, default, expanded, 2, 8, 15)"
      return 2
      ;;
  esac
  [[ -n $_yzkr_mode ]] || { print -ru2 -- "header: no active YZKR header for this shell"; return 1 }
  local dir=${_yzkr_mode:h}
  [[ -d $dir ]] || mkdir -p -- "$dir" 2>/dev/null || return 1
  local tmp="${_yzkr_mode}.tmp.$$"
  print -r -- "$mode $EPOCHREALTIME" >| "$tmp" 2>/dev/null || return 1
  if (( $+builtins[zf_mv] )); then
    zf_mv -f -- "$tmp" "$_yzkr_mode" 2>/dev/null
  else
    command mv -f -- "$tmp" "$_yzkr_mode" 2>/dev/null
  fi
}

_yzkr_git() {
  _yzkr_branch=
  _yzkr_git_branch=
  _yzkr_git_dirty=
  _yzkr_git_ab=
  local -a st
  st=(${(f)"$(command git --no-optional-locks status --porcelain --branch 2>/dev/null)"})
  (( $#st )) || return
  local hdr=${st[1]#\#\# }
  local b=${hdr#No commits yet on }
  b=${b%%...*}
  [[ $b == 'HEAD (no branch)' ]] && b=$(command git rev-parse --short HEAD 2>/dev/null)
  _yzkr_git_branch=$b
  _yzkr_branch=" on ${b//\%/%%}"
  (( $#st > 1 )) && _yzkr_branch+=" !$(( $#st - 1 ))"

  # Parse ahead/behind from the branch header without extra forks.
  if [[ $hdr == *'['*']' ]]; then
    local bracket=${${hdr##*\[}%\]}
    local ab= rest=
    if [[ $bracket == *'ahead '* ]]; then
      rest=${bracket#*ahead }
      ab+="↑${rest%%[^0-9]*}"
    fi
    if [[ $bracket == *'behind '* ]]; then
      rest=${bracket#*behind }
      [[ -n $ab ]] && ab+=' '
      ab+="↓${rest%%[^0-9]*}"
    fi
    _yzkr_git_ab=$ab
  fi

  # Count modified/staged vs untracked entries from the same porcelain output.
  if (( $#st > 1 )); then
    local line
    local -i mod=0 unt=0
    for line in "${st[@]:1}"; do
      if [[ $line == '?? '* ]]; then
        (( unt++ ))
      else
        (( mod++ ))
      fi
    done
    local -a parts=()
    (( mod > 0 )) && parts+=("${mod}M")
    (( unt > 0 )) && parts+=("${unt}?")
    _yzkr_git_dirty=${(j: :)parts}
  else
    _yzkr_git_dirty=clean
  fi
}

_yzkr_chpwd() {
  _yzkr_osc7
  _yzkr_git
  _yzkr_ws_write
}

_yzkr_status() { _yzkr_exit=$? }
_yzkr_precmd() {
  if [[ -n $_yzkr_start ]]; then
    # 133;D: command finished with exit code, completing the OSC 133 cycle.
    printf '\e]133;D;%d\a' "$_yzkr_exit"
    _yzkr_close $_yzkr_exit && print
    _yzkr_start=
    # np may have signed in, locked or unlocked: have the header look again.
    if (( _yzkr_np )); then
      [[ -d $_yzkr_cache ]] && : >| $_yzkr_cache/np.poke
    fi
  fi
  _yzkr_osc7
  _yzkr_git
  _yzkr_ws_write
  # The path with ~ for home, ending in a slash.
  _yzkr_dir=${(%):-%~}
  _yzkr_dir=${_yzkr_dir%/}/
  _yzkr_dir=${_yzkr_dir//\%/%%}
  # 133;A and B mark the prompt, so ⌘↑ jumps between prompts.
  PROMPT=$'%{\e]133;A\a%}%F{#b58cff}╭─%f %F{#b58cff}%n %F{#ffe680}· %F{#ff4fa3}${_yzkr_dir}%F{#ffa45c}${_yzkr_branch}%f\n%F{#b58cff}╰─%F{#ffe680}❯%f %{\e]133;B\a%}'
  RPROMPT=
  PS2='%F{#b58cff} ─%F{#ffe680}❯%f '
}

precmd_functions=(_yzkr_status $precmd_functions _yzkr_precmd)
preexec_functions+=(_yzkr_preexec)
chpwd_functions+=(_yzkr_chpwd)
zshexit_functions+=(_yzkr_ws_cleanup)

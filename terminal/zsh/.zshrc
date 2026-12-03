# Your own .zshrc, then the home prompt and the closing line.
ZDOTDIR=$YZKR_USER_ZDOTDIR
HISTFILE=$ZDOTDIR/.zsh_history
[[ -r $ZDOTDIR/.zshrc ]] && source $ZDOTDIR/.zshrc

zmodload zsh/datetime
setopt prompt_subst
unsetopt prompt_sp

# Sets reply=(history_size cursor_y cursor_x) once tmux has taken in everything
# printed so far: it is only certain to have when it reports our latest title.
_yzkr_position() {
  local mark="yzkr-$$-$(( ++_yzkr_seq ))" out i
  printf '\e]2;%s\a' $mark
  for i in {1..200}; do
    out=$(tmux display -p -t $TMUX_PANE '#{pane_title} #{history_size} #{cursor_y} #{cursor_x}' 2>/dev/null) || return 1
    [[ $out == "$mark "* ]] && { reply=(${=out#$mark }); return 0 }
  done
  return 1
}

_yzkr_preexec() {
  _yzkr_start=$EPOCHREALTIME
  _yzkr_from=()
  _yzkr_position && _yzkr_from=($reply)
}

# Prints " ─❯ done · 4 lines · 0.1s" under the command that just ended.
_yzkr_close() {
  local code=$1 took lines= word=done color='#ffe680' note=
  local -F secs=$(( EPOCHREALTIME - _yzkr_start ))
  if (( secs < 60 )); then took=$(printf '%.1fs' $secs)
  else took="$(( int(secs) / 60 ))m $(( int(secs) % 60 ))s"; fi
  if (( $#_yzkr_from )) && _yzkr_position; then
    (( lines = reply[1] + reply[2] - _yzkr_from[1] - _yzkr_from[2] ))
    # A full scrollback drops its oldest tenth at once.
    (( lines < 0 && reply[1] < _yzkr_from[1] && reply[1] > 80000 )) && (( lines += 10000 ))
    # Output that did not end its last line.
    (( reply[3] > 0 )) && { print; (( lines++ )) }
    # `clear` moves backwards and gets no closing line.
    (( lines < 0 )) && return 1
  fi
  (( code )) && { word=failed color='#ff4f7b' }
  [[ $lines == 0 ]] && (( ! code )) && return 0
  # Output near the size of the scrollback was partly dropped: say "or more".
  local more=
  [[ -n $lines ]] && (( lines >= 80000 )) && more=+
  [[ -n $lines ]] && (( lines > 0 )) && { note=" · $lines$more line"; (( lines == 1 )) || note+=s }
  print -P " %F{#b58cff}─%F{$color}❯ $word%F{#9c85b8}$note · $took%f"
}

_yzkr_git() {
  _yzkr_branch=
  local -a st
  st=(${(f)"$(command git --no-optional-locks status --porcelain --branch 2>/dev/null)"})
  (( $#st )) || return
  local b=${st[1]#\#\# }
  b=${b#No commits yet on }
  b=${b%%...*}
  [[ $b == 'HEAD (no branch)' ]] && b=$(command git rev-parse --short HEAD 2>/dev/null)
  _yzkr_branch=" on ${b//\%/%%}"
  (( $#st > 1 )) && _yzkr_branch+=" !$(( $#st - 1 ))"
}

_yzkr_status() { _yzkr_exit=$? }
_yzkr_precmd() {
  if [[ -n $_yzkr_start ]]; then
    _yzkr_close $_yzkr_exit && print
    _yzkr_start=
  fi
  _yzkr_git
  # The path with ~ for home, ending in a slash.
  _yzkr_dir=${(%):-%~}
  _yzkr_dir=${_yzkr_dir%/}/
  _yzkr_dir=${_yzkr_dir//\%/%%}
  PROMPT=$'%F{#b58cff}╭─%f %F{#b58cff}%n %F{#ffe680}· %F{#ff4fa3}${_yzkr_dir}%F{#ffa45c}${_yzkr_branch}%f\n%F{#b58cff}╰─%F{#ffe680}❯%f '
  RPROMPT=
  PS2='%F{#b58cff} ─%F{#ffe680}❯%f '
}

precmd_functions=(_yzkr_status $precmd_functions _yzkr_precmd)
preexec_functions+=(_yzkr_preexec)

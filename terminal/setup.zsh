# Shared by install and uninstall. Flags and prompt follow kaika: -n, -y, [y/n].
dest=$HOME/.local/share/yzkr-terminal
backup=$dest/backup
config=$HOME/.config/ghostty/config
marker='# Written by YZKR terminal/install.'
ghostty=/Applications/Ghostty.app
path+=(/opt/homebrew/bin /opt/homebrew/opt/rustup/bin)

die() { print -ru2 -- "$name: $*"; exit 1 }

flags() {
  dry_run= yes=
  local flag
  for flag; do
    case $flag in
      (-n|--dry-run) dry_run=1 ;;
      (-y|--yes) yes=1 ;;
      (-h|--help) print "usage: $name [-n] [-y]\n  -n, --dry-run  show the plan and change nothing\n  -y, --yes      do not ask"; exit 0 ;;
      (*) print -ru2 -- "$name: unknown option $flag"; exit 2 ;;
    esac
  done
}

# Shows the plan in $plan, then returns if it should be carried out.
confirm() {
  print -r -- "$1"
  local step
  for step in $plan; print -r -- "  - $step"
  [[ -n $dry_run ]] && exit 0
  [[ -n $yes ]] && return
  if [[ ! -t 0 ]]; then
    print -ru2 -- "$name: confirmation needed but there is no terminal to ask; nothing changed. Re-run with -y to proceed, or -n to only see the plan"
    exit 4
  fi
  local answer
  read -r "answer?Proceed? [y/n] "
  [[ ${(L)answer} == (y|yes) ]] || { print "Cancelled; nothing changed."; exit 0 }
}

ours() { [[ -r $config && $(head -n 1 $config) == $marker ]] }

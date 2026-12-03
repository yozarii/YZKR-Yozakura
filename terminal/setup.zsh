# Shared by install and uninstall. Flags and prompt follow kaika: -n, -y, [y/n].
dest=$HOME/.local/share/yzkr-terminal
backup=$dest/backup
config=$HOME/.config/ghostty/config
marker='# Written by YZKR terminal/install.'
term=$HOME/Applications/Terminal.app
# The name an earlier install used.
old_term=$HOME/Applications/Term.app
term_id=local.yzkr.term
ghostty=${YZKR_GHOSTTY:-/Applications/Ghostty.app}
terminal=/System/Applications/Utilities/Terminal.app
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
# Is the app at $1 (default: the current one) the one we made?
our_term() { [[ $(defaults read ${1:-$term}/Contents/Info CFBundleIdentifier 2>/dev/null) == $term_id ]] }

# Opens .command and .tool files with the app at $1. macOS may ask you to confirm.
open_scripts_with() {
  APP=$1 swift -e '
import AppKit
import UniformTypeIdentifiers
let app = URL(fileURLWithPath: ProcessInfo.processInfo.environment["APP"]!)
var finished = false
var problem: Error? = nil
NSWorkspace.shared.setDefaultApplication(at: app, toOpen: UTType("com.apple.terminal.shell-script")!) {
  problem = $0
  finished = true
}
let deadline = Date().addingTimeInterval(120)
while !finished && Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.1)) }
if let problem { FileHandle.standardError.write("\(problem.localizedDescription)\n".data(using: .utf8)!) }
exit(finished && problem == nil ? 0 : 1)
'
}

# dock swap|restore: puts Ghostty where Terminal is in the Dock, or Terminal back.
dock() {
  local work=$(mktemp -d) result
  defaults export com.apple.dock $work/dock.plist || return 1
  result=$(python3 -I - $1 $work/dock.plist $backup/dock-tile.plist $ghostty $terminal <<'PY'
import os, plistlib, sys, urllib.parse
verb, dock_path, saved_path, ghostty, terminal = sys.argv[1:]
dock = plistlib.load(open(dock_path, 'rb'))
apps = dock.get('persistent-apps', [])
def at(app):
    for i, tile in enumerate(apps):
        url = tile.get('tile-data', {}).get('file-data', {}).get('_CFURLString', '')
        if urllib.parse.unquote(url).rstrip('/').removeprefix('file://') == app:
            return i
if verb == 'swap':
    i = at(terminal)
    if i is None:
        sys.exit(0)
    os.makedirs(os.path.dirname(saved_path), exist_ok=True)
    added = at(ghostty) is None
    plistlib.dump({'index': i, 'tile': apps[i], 'added': added}, open(saved_path, 'wb'))
    if added:
        url = 'file://' + urllib.parse.quote(ghostty) + '/'
        apps[i] = {'tile-type': 'file-tile', 'tile-data': {
            'file-label': 'Ghostty', 'file-data': {'_CFURLString': url, '_CFURLStringType': 15}}}
    else:
        del apps[i]
else:
    if not os.path.exists(saved_path):
        sys.exit(0)
    saved = plistlib.load(open(saved_path, 'rb'))
    if at(terminal) is None:
        ours = at(ghostty) if saved['added'] else None
        if ours is None:
            apps.insert(min(saved['index'], len(apps)), saved['tile'])
        else:
            apps[ours] = saved['tile']
    os.remove(saved_path)
dock['persistent-apps'] = apps
plistlib.dump(dock, open(dock_path, 'wb'))
print('changed')
PY
  ) || { rm -rf $work; return 1 }
  if [[ $result == changed ]]; then
    defaults import com.apple.dock $work/dock.plist && killall Dock
  fi
  rm -rf $work
}

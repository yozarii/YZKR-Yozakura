// Asks Ghostty to do something with the terminal surface on a given tty.
//   open TTY COMMAND      split a header running COMMAND above it, size it, keep focus on TTY
//   newwindow COMMAND     open a new window in the running Ghostty running COMMAND
//   do TTY ACTION         perform a Ghostty action on it
//   close TTY             close it
//   closetab TTY          close its whole tab, without asking
const shell = Application.currentApplication();
shell.includeStandardAdditions = true;

function quote(s) {
  return "'" + String(s).replace(/'/g, "'\\''") + "'";
}

function rows(tty) {
  return Number(shell.doShellScript('stty size < ' + quote(tty)).split(' ')[0]);
}

// One script from split to final height, so the divider lands in a single quick move.
function open(app, tab, terminal, command) {
  const before = tab.terminals().map(t => t.id());
  app.split(terminal, {direction: 'up', withConfiguration: {command}});
  let header, tty = '';
  for (let i = 0; i < 50; i++) {
    header = tab.terminals().find(t => !before.includes(t.id()));
    if (header) tty = header.tty() || '';
    if (tty) break;
    delay(0.02);
  }
  if (!tty) throw new Error('the new split reports no tty');
  app.performAction('goto_split:down', {on: header});
  let have = rows(tty);
  const total = have + rows(terminal.tty());
  const wanted = total < 16 ? 2 : 8; // as in yzkr-header
  let units = 17; // per row at the configured font; corrected from what each step does
  for (let i = 0; i < 5 && have !== wanted; i++) {
    app.performAction(`resize_split:${have > wanted ? 'up' : 'down'},${Math.round(Math.abs(have - wanted) * units)}`, {on: header});
    let after = have;
    for (let j = 0; j < 4 && after === have; j++) {
      delay(0.05);
      after = rows(tty);
    }
    units = after === have ? units * 1.5 : units * Math.abs(have - wanted) / Math.abs(have - after);
    have = after;
  }
}

function run([verb, tty, value]) {
  const app = Application('Ghostty');
  if (verb === 'newwindow') {
    if (!app.running()) throw new Error('Ghostty is not running');
    const cfg = app.newSurfaceConfiguration();
    cfg.command = tty;
    app.newWindow({withConfiguration: cfg});
    app.activate();
    return;
  }
  // Asking a Ghostty that is quitting would start it again.
  if (!app.running()) return;
  for (const window of app.windows())
    for (const tab of window.tabs())
      for (const terminal of tab.terminals())
        if (terminal.tty() === tty) {
          if (verb === 'open') open(app, tab, terminal, value);
          else if (verb === 'do') app.performAction(value, {on: terminal});
          else if (verb === 'close') app.close(terminal);
          else if (verb === 'closetab') app.closeTab(tab);
          else throw new Error('unknown verb ' + verb);
          return;
        }
  throw new Error('Ghostty reports no terminal on ' + tty);
}

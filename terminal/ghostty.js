// Asks Ghostty to do something with the terminal surface on a given tty.
//   open TTY COMMAND    split a header running COMMAND above it, size it, keep focus on TTY
//   do TTY ACTION       perform a Ghostty action on it
//   close TTY           close it
//   closetab TTY        close its whole tab, without asking
function rows(tty) {
  const shell = Application.currentApplication();
  shell.includeStandardAdditions = true;
  return Number(shell.doShellScript('stty size < ' + tty).split(' ')[0]);
}

// One script from split to final height, so the divider lands in a single quick move.
function open(app, tab, terminal, command) {
  const before = tab.terminals().map(t => t.id());
  app.split(terminal, {direction: 'up', withConfiguration: {command}});
  let header, tty = '';
  for (let i = 0; i < 100 && !tty; i++, delay(0.01)) {
    header = tab.terminals().find(t => !before.includes(t.id()));
    if (header) tty = header.tty() || '';
  }
  if (!tty) throw new Error('the new split reports no tty');
  app.performAction('goto_split:down', {on: header});
  const total = rows(tty) + rows(terminal.tty());
  const wanted = total < 20 ? 2 : total < 28 ? 8 : 11;  // as in yzkr-header
  let units = 17; // per row at the configured font; corrected from what each step does
  for (let i = 0; i < 5; i++) {
    const have = rows(tty);
    if (have === wanted) break;
    app.performAction(`resize_split:${have > wanted ? 'up' : 'down'},${Math.round(Math.abs(have - wanted) * units)}`, {on: header});
    let after = have;
    for (let j = 0; j < 20 && after === have; j++) { delay(0.01); after = rows(tty); }
    units = after === have ? units * 1.5 : units * Math.abs(have - wanted) / Math.abs(have - after);
  }
}

function run([verb, tty, value]) {
  const app = Application('Ghostty');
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

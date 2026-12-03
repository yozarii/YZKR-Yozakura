// Asks Ghostty to do something with the terminal surface on a given tty.
//   split TTY COMMAND   open a split above it, running COMMAND
//   do TTY ACTION       perform a Ghostty action on it
//   close TTY           close it
function run([verb, tty, value]) {
  const app = Application('Ghostty');
  // Asking a Ghostty that is quitting would start it again.
  if (!app.running()) return;
  for (const window of app.windows())
    for (const tab of window.tabs())
      for (const terminal of tab.terminals())
        if (terminal.tty() === tty) {
          if (verb === 'split') app.split(terminal, {direction: 'up', withConfiguration: {command: value}});
          else if (verb === 'do') app.performAction(value, {on: terminal});
          else if (verb === 'close') app.close(terminal);
          else throw new Error('unknown verb ' + verb);
          return;
        }
  throw new Error('Ghostty reports no terminal on ' + tty);
}

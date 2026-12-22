PuyoVS-rs test build for macOS (Apple Silicon and Intel)

This build is not signed or notarised by Apple, so macOS blocks it the first
time. Only continue if you got it from the project's own GitHub page.

Start
  1. Extract the archive (double-click it).
  2. Open Terminal, type the following with a space at the end, drag the
     extracted folder onto the Terminal window, then press Return:
         xattr -dr com.apple.quarantine 
     This removes the "downloaded from the internet" mark from that folder only.
  3. Double-click puyovs-client. A Terminal window opens beside the game; leave
     it open while you play.

  Without Terminal commands: double-click puyovs-client and close the warning.
  Then open the Apple menu > System Settings > Privacy & Security, scroll down
  to Security, click "Open Anyway" and enter your password. The button is there
  for about an hour after you tried to open the program. Do the same for
  pad-probe if you use it.

  Keep the files together: the game looks for its content and fonts beside the
  program, and writes Settings.json and User/ there.

Gamepads
  Run pad-probe, press every button, then close its window. It writes
  pad-probe.txt beside itself; send that file with a bug report.

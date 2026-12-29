# Check Mercury on a Mac

Mercury is built and tested on Linux. The Mac code is type-checked there but has never run. This list covers what only a Mac can show. It takes about ten minutes. A MacBook with a notch is best, and a second display helps.

Write down the number of any step that does not match. That is enough to start on a fix.

## Start (1 minute)

1. Run `./scripts/mac-open.sh`. Mercury builds, moves to Applications and opens. Set `APPLE_SIGNING_IDENTITY` first (see the top of the script), or macOS asks for permissions again after every build.
2. The three window buttons sit inside the 40 pt top bar, level with the search box. Nothing in the bar is under them.
3. Drag the window by an empty part of the top bar. Double-click there to zoom. Buttons and the search box in the bar still work.
4. Move and resize the window, choose Quit Mercury in the menu bar, and open Mercury again. The window is where you left it.

## Menu bar and closing (1 minute)

5. Close the window with the red button. The Mercury icon stays in the menu bar. If macOS already allows notifications from Mercury, a notice says that it is still running. The icon is readable in a light and a dark menu bar.
6. Click the Mercury icon in the Dock. The window comes back.
7. Open Mercury a second time from Applications. No second copy starts.
8. Start a long task with an agent. Choose Quit in the Dock icon's menu. Mercury asks before it quits. Choose to stay.

## Dock window (2 minutes)

9. In Settings, turn on the agent dock and open another app. The dock floats above that app at the edge of the screen. It also shows on another desktop and over a full-screen app.
10. Move the pointer over the dock without clicking. Agents light up, although the other app is still active.
11. Click an agent. Its chat opens and you can type in it at once. The menu bar still shows the other app's name, and no Mercury window comes forward.
12. Click just beside the dock. The click reaches the app behind it.

## Notch and quick ask (2 minutes)

13. Turn on the notch. Rest the pointer on the camera housing. The notch opens around it, and closes when the pointer leaves. On a display without a notch a small capsule hangs below the menu bar.
14. Press Option-Space in another app. The notch opens. Press Escape. It closes and the other app has the keyboard again.
15. Let an agent finish while another app is in front. A card drops from the notch. In Settings, Notch, choose Send a test. A sample card drops too.
16. Press Command-Shift-Space in another app. The quick-ask window opens with the cursor in the box. Send a question. Escape closes the window. With a second display, move the pointer there first. The window opens on that display.

## Permissions (2 minutes)

17. In Settings, Devices, allow the microphone. macOS asks once and the row changes to allowed. Record a short voice note in Mercury.
18. Allow screen recording. macOS asks. Refuse, then choose Allow in Mercury again. System Settings opens on the right page with Mercury in the list. Turn it on. Allow accessibility the same way. After Mercury is opened again both rows say allowed.
19. Allow full disk access the same way. The row changes after Mercury is opened again.
20. Allow notifications. Turn on banners, turn off cards in the notch, and let an agent finish while another app is in front. A banner appears. Click it. Mercury opens the task.

## Sound, power and Touch ID (2 minutes)

21. Set Keep this Mac awake to Always and start a long task. Run `pmset -g assertions | grep Mercury` in Terminal. There is one line. It is gone when the task ends. Hide Mercury with Command-H, wait a minute and run `ps -o pri= -p $(pgrep -n mercury-desktop)`. It shows a number above 20. A hidden app that macOS slows down shows 4.
22. Turn on Open when you log in. Mercury is listed in System Settings, General, Login Items, under Allow in the Background (not under Open at Login). Turn it off and the entry goes away.
23. Play a video and run `cargo run -p macos-bridge --example check` in Terminal. macOS asks for Touch ID and names the reason. It may also ask to let Terminal record the screen. Allow it and run the command again. The last line says about 5 seconds were heard, with a loudest sample above 0. The lines above it name each display, its menu bar height and its notch.

## Links and files (1 minute)

24. Click a web link in a chat. It opens in your default browser and Mercury stays where it was.
25. Download a file from Mercury. A message says it was saved and offers Show in Finder. Finder opens with the file selected.
26. In the Mercury section open Connections, MCP Clients, and connect Claude Desktop. Quit and open Claude Desktop, then ask it what is in your Mercury notes. It answers from them, and no second Mercury window opens.

## Needs the interface first

No control in Mercury uses these yet. Check them on a Mac when the controls exist.

- The folder picker and the agent's own browser window with its cookies. Both work in the Linux tests.
- Recording the computer's sound in a meeting, and Touch ID before an action. Step 23 tries the code behind them. Inside Mercury they have never run.

## Before a release

- A build from `release.yml` without the five Apple secrets is labelled unsigned. macOS blocks it on first open.
- With the secrets, download the dmg on a Mac that never had Mercury and open it. There must be no warning except the normal question about an app from the internet.

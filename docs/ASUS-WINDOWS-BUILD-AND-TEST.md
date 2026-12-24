# ASUS (Windows) build and two-PC test for branch `fix/linux-mouse-reliability`

This branch has Windows changes that are checked only by cross-compile on Linux.
They are **not tested on real Windows yet**.

## What changed on Windows

- Pointer motion keeps the fractional remainder instead of cutting each delta to
  whole pixels. Slow, high-DPI motion no longer stalls.
- Windows capture sends the delta since the last event, not the offset from the
  entry point. Fast motion is no longer over-counted.
- Windows capture event queue is 512 events instead of 10. Fast motion is not
  dropped on the hook thread.
- Injected input from Lan Mouse itself is ignored by the capture hook. Its own
  synthetic motion can no longer grab control back.
- When the hidden captured cursor reaches 8 px from the desktop edge, Windows
  capture moves it to the centre of its monitor and swallows that move.
  Long moves toward the Windows screen edge now keep going.
- Keys and buttons held by the other PC are released at once when the
  connection closes, not after the 5 s stale timeout.
- Reconnect delay caps at 5 s and resets to 1 s after any successful Pong.

## Build the Windows zip from this branch

On the ASUS, in the repo checkout (needs the GTK / MSYS2 toolchain used for
normal Windows releases, same as `.github/workflows/release.yml`):

```powershell
git fetch origin
git checkout -b fix/linux-mouse-reliability origin/fix/linux-mouse-reliability
cargo build --release
copy target\release\lan-mouse.exe dist\lan-mouse-windows-x86_64.exe
```

Then, from Git Bash or WSL in the repo root:

```sh
scripts/package-windows.sh --out dist/lan-mouse-windows-x86_64-round2.zip
```

If the GTK frontend is not needed for basic sharing, `cargo build --release
--no-default-features` builds the command line binary only.

From Linux the shared crates cross-check with:

```sh
cargo check --target x86_64-pc-windows-gnu -p input-capture -p input-emulation
```

The full app cross-check needs `x86_64-w64-mingw32-gcc` and GTK and is not
available on the Alienware.

## Install on the ASUS

Run `install-windows.ps1` from the new zip, or copy
`lan-mouse-windows-x86_64.exe` into `C:\Apps\Lan Mouse\lan-mouse.exe` and start
`lan-mouse start`. Window handoff and extras stay off. Clipboard stays on.

## Two-PC test checklist

1. Move left and right between the PCs 10 times, including 5 fast moves back
   within 1 s. The mouse must not stay on one PC and must not bounce back.
2. Move the pointer to each Windows screen edge and keep moving. The Linux
   pointer must keep moving (edge recenter). Check there is no jump or stall.
3. Slow small mouse movements on Linux -> Windows. The pointer must move
   smoothly with no dead zones. Fast circles must not overshoot.
4. Hold a key and hold the left button on Windows while the pointer is on the
   Linux PC, then pull the network cable or kill Lan Mouse on Linux. Every held
   key and button must release within about 3 s.
5. Kill Lan Mouse on Windows and start it again. The connection must come back
   in about 1 s after the Linux side notices the drop (up to ~3 s for the drop
   check plus ~1 s reconnect).
6. Idle 30 s without input, then move across the edge. Control must cross both
   ways with no reconnect.
7. Tap F1 on both PCs. Options must open on a quick tap and stay closed on an
   F1 + window drag.
8. Clipboard copy and paste must both ways. File transfer, messages, phone
   page and window handoff must stay off by default.

Report the recovery times, any stuck key or button, and the exact step that
failed.

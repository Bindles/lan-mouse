# Desk Launcher

One launcher for Lan Mouse, BuffDeck and ProjMap. It shows what is installed,
opens each app, and copies the newest build so both PCs stay on the latest
version for testing.

## Commands

```sh
desk-launcher status [--json]    # state, version and note for each app
desk-launcher open <app>         # start the app: lan-mouse, buffdeck, projmap
desk-launcher update [<app>|all] # copy the newest build to ~/.local/bin
desk-launcher sync               # update all apps, then show linked PCs
desk-launcher where              # source folders and install paths
```

Windows draft: `desk-launcher.ps1` and `desk-launcher.cmd` (same commands).

## What "latest" means

- **Linux:** the newest built binary in the app source folder
  (`target/release/<app>`). Lan Mouse also updates its settings window.
  `update` copies it to `~/.local/bin/` and restarts the Lan Mouse services.
- **Windows:** the newest `lan-mouse-windows-x86_64.exe` in the Lan Mouse
  download folder (`Downloads\Lan Mouse`, where the file share drops files)
  or `Work\lan-mouse\dist`. `update` copies it over `C:\Apps\Lan Mouse`,
  runs basic `start` (mouse, keyboard and clipboard only; window handoff and Transfer mode stay off).
- BuffDeck and ProjMap are Linux only today. On Windows they show state
  `unsupported`.

## Status JSON (schema 1)

```json
{"schema":1,"host":"pc-name","os":"linux",
 "apps":[{"id":"lan-mouse","name":"Lan Mouse","installed":true,
          "version":"lan-mouse 0.11.0","path":"/home/me/.local/bin/lan-mouse",
          "latest":"9317725b790b","state":"ok","note":"latest"}]}
```

State is one of `ok`, `update`, `missing`, `unsupported`.

## Keep two PCs in sync

- Each PC runs its own launcher and updates from its own source tree or drop
  folder.
- `sync` also lists the Lan Mouse PCs on the network and the linked peer, so
  you can see both sides before a test.
- Cross-PC file drop uses the existing Lan Mouse link (file share or the
  coming tiny PC bus). No new port.

# Lan Mouse tiny PC bus

Other tools talk between PCs with two commands. The bus uses the existing TLS
data link on TCP 4242 and the existing local IPC socket. It adds no port and
no daemon. Messages are text. Nothing in a message runs on the receiver.

## Commands

```text
lan-mouse send --to <pc> --topic <name> [text]
    (text `-` or no text = read stdin). Max 4096 bytes of UTF-8.
    No --to = the first connected peer.
    Exit 0 sent, 2 no linked PC, 3 bad argument or unknown/offline peer,
    4 too large.

lan-mouse listen --json [--topic <name>] [--once] [--timeout <sec>]
    Prints one JSON object per line to stdout.
    --once: first matching line then exit 0.
    --timeout with no line: exit 2.
    Exit 0 on SIGINT, SIGTERM, or closed stdin.
    Keep stdin open while you listen. Closed stdin is a clean stop signal.
    Works while the daemon runs.
```

`--to` accepts a configured PC name (`hostname`), an IP address, a client id,
or a key fingerprint. If the peer is unknown or offline, the command exits 3
and lists the known PCs on one line.

`--topic` on `listen` keeps only matching `message` lines. Without `--topic`,
`listen` prints every stream line (`message`, `link`, `file`, `handoff`, `transfer`).

`lan-mouse note "text"` is the same as topic `note`, plus a desktop message box
on the receiving PC. Only topic `note` shows a desktop note.

## Lines (one JSON object per line, no wrapping)

```json
{"type":"message","from":"ASUS-TUF-Z790","from_ip":"10.0.0.184","topic":"prompt","text":"hello","time":"2026-12-17T20:00:00Z"}
{"type":"link","state":"up","peer":"ASUS-TUF-Z790"}
{"type":"file","direction":"received","from":"ASUS-TUF-Z790","items":2,"bytes":38}
{"type":"handoff","state":"started","peer":"ASUS-TUF-Z790","title":"Freebuff"}
{"type":"transfer","direction":"sent","peer":"ASUS-TUF-Z790","name":"photo.jpg","items":1,"bytes":16777216,"total":41943040,"percent":40,"state":"progress"}
```

- `message`: `from`, `from_ip`, `topic`, `text`, `time` (UTC RFC 3339).
- `link`: `state` (`up` or `down`), `peer`.
- `file`: `direction` (`sent` or `received`), `from`, `items`, `bytes`.
- `handoff`: `state` (`started`, `ended`, `failed`), `peer`, `title`.
- `transfer`: `direction` (`sent` or `received`), `peer`, `name`, `items`, `bytes`,
  `total`, `percent` (0-100), `state` (`started`, `progress`, `done`,
  `cancelled`, `failed`). Progress lines are sent at most every 150 ms when the
  percent changes. The final `file` line still follows a finished transfer.

Rules:

- Only authorized peers can send or receive. TLS checks the peer fingerprint.
- A message is text and never runs on the other PC.
- Logs show topic and length only, not the payload.
- The 4096-byte limit is enforced on both sides without dropping the link.
- Updates must be on both PCs before a message is sent. An old Lan Mouse
  build does not know the `message` frame and closes the link on it. Update both
  PCs first (`lan-mouse update-on <pc>` or copy the new exe).

## Exit codes

| Code | `send` | `listen --json` |
|---|---|---|
| 0 | sent | first line with `--once`, or SIGINT/SIGTERM/closed stdin |
| 2 | no linked PC / daemon not reachable | timeout with no line, or daemon closed |
| 3 | bad argument, unknown or offline peer | bad option (for example missing `--json`) |
| 4 | message larger than 4096 bytes | not used |

## Examples

Messages go to the PC named in `--to`. Run the listener on the receiving
PC and the sender on the other PC. Replace `<receiving-pc>` with the
receiving PC's name from `lan-mouse status --json`.

### Bash

Listener on the receiving PC:

```bash
# Keep stdin open (sleep) so listen stays up until the line arrives.
lan-mouse listen --json --once --topic prompt --timeout 30 > /tmp/lm-line.json < <(sleep 35) &
listener=$!
wait "$listener"
cat /tmp/lm-line.json
```

Sender on the other PC:

```bash
lan-mouse send --to <receiving-pc> --topic prompt "hello from Bash"
```

### Python

Listener on the receiving PC:

```python
import json, subprocess
p = subprocess.Popen(
    ["lan-mouse", "listen", "--json", "--once", "--topic", "prompt", "--timeout", "30"],
    stdout=subprocess.PIPE, stdin=subprocess.PIPE, text=True)
print(json.loads(p.stdout.readline()))
p.wait(timeout=60)
```

Sender on the other PC:

```python
import subprocess
subprocess.run(["lan-mouse", "send", "--to", "<receiving-pc>", "--topic", "prompt", "hello from Python"], check=True)
```

### Go

Listener on the receiving PC:

```go
package main

import (
    "bufio"
    "fmt"
    "os/exec"
)

func main() {
    cmd := exec.Command("lan-mouse", "listen", "--json", "--once", "--topic", "prompt", "--timeout", "30")
    stdin, _ := cmd.StdinPipe() // keep stdin open until the message arrives
    out, _ := cmd.StdoutPipe()
    if err := cmd.Start(); err != nil {
        panic(err)
    }
    scanner := bufio.NewScanner(out)
    if scanner.Scan() {
        fmt.Println(scanner.Text())
    }
    _ = stdin.Close()
    _ = cmd.Wait()
}
```

Sender on the other PC:

```go
package main

import "os/exec"

func main() {
    if err := exec.Command("lan-mouse", "send", "--to", "<receiving-pc>", "--topic", "prompt", "hello from Go").Run(); err != nil {
        panic(err)
    }
}
```

## Status JSON for other apps

`lan-mouse status --json` prints schema 2. `peers[]` lists up to 3 PCs with
`name`, `ip`, `edge`, `active`, `connected`, `port`; `peer` stays as the first
active or connected peer for schema 1 readers. `handoff.targets[]` lists one
handoff target per edge (`peer`, `name`, `edge`). `self_fingerprint` is the
public certificate fingerprint. There are no secrets in the report. BuffDeck
reads schema 1 and 2.

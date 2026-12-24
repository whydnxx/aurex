# Device packs

A pack is a JSON file that teaches Aurex one USB device. Put it in `%APPDATA%\Aurex\packs`
(Devices, Brand packs, Open packs folder) and choose Reload packs.

A pack sends raw bytes to the devices it lists. Wrong bytes can confuse a device or change what it has
saved, so only use a protocol you know, and a pack from someone you trust.

[example-pack.json](example-pack.json) is a complete one:

| Field | |
| --- | --- |
| `brand`, `name` | Shown in the app |
| `kind` | `keyboard`, `mouse`, `strip`, `fans`, `memory`, `gpu`, `board`, `headset`, `mousepad` or `other` |
| `usb` | Vendor and product numbers in hex, like `"1234:5678"`. The pack never talks to anything else |
| `usage_page`, `usage`, `interface` | Optional. Pick one connection when a device has several |
| `lights` | How many lights in a row, or their places: `[[0, 0], [0.5, 0], [1, 1]]`, from the top left (0, 0) to the bottom right (1, 1) |
| `start` | Optional. Sent once after connecting |
| `packet` | How colors are sent, below |
| `end` | Optional. Sent after the colors of every frame |

`packet`:

| Field | |
| --- | --- |
| `size` | Bytes per packet, with the report number. Shorter packets are filled with zeros |
| `head` | The bytes before the colors |
| `per` | Lights per packet |
| `order` | `rgb` (default), `grb` or `bgr` |
| `feature` | `true` to send feature reports instead of normal ones |

Bytes are hex with spaces between them, and the first is the report number (`00` if there is none).
`head` can also use:

- `{packet}`: which packet of the frame this is, from 0
- `{first}`: the first light in it, from 0
- `{count}`: how many lights are in it
- `{last}`: 1 in the last packet, otherwise 0

A file with a mistake is skipped, and the reason is written to the log. To read it, start Aurex from a
terminal with its messages sent to a file:

```powershell
Start-Process .\aurex.exe -RedirectStandardError aurex.log
```

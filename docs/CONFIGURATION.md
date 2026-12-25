# Configuration

Restart the server after a change. A value that cannot be used keeps its default, and the log says
so. Amounts are written as text (`"12.50"`) or whole numbers.

## config.toml

| Key | Default | Meaning |
|---|---|---|
| `config-version` | `1` | Version of this file |
| `[messages] prefix` | `"Basics"` | Written before chat messages, up to 32 characters; `""` for none |
| `[messages] color` | `"#5ec8ff"` | Colour of the prefix, the page buttons and clickable commands: a name such as `gold`, or `"#rrggbb"` |
| `[messages] sounds` | `true` | Short sounds, heard only by the player they are for |
| `[money] starting-balance` | `0` | Balance of a new account |
| `[money] max-balance` | `"10000000000000"` | No account grows beyond this; also the highest possible value |
| `[money] minimum-pay` | `"0.01"` | Smallest `/pay` |
| `[money] currency-symbol` | `"$"` | Written before amounts |
| `[money] symbol-suffix` | `false` | Write the symbol behind the amount |
| `[money] currency-name`, `currency-name-plural` | `"Dollar"`, `"Dollars"` | Told to other plugins |
| `[money] baltop-size` | `10` | Entries per `/baltop` page (1 to 50) |
| `[teleport] warmup` | `0` | Seconds to stand still before a teleport; moving or damage cancels |
| `[teleport] cooldown` | `0` | Seconds between two teleports |
| `[teleport] invulnerability` | `4` | Seconds after arriving in which the player and other players cannot hurt each other; the world and mobs still can |
| `[teleport] safety` | `true` | Look for a safe place; creative and spectator players are not moved. Targets outside the world border are refused either way |
| `[tpa] expires` | `120` | Seconds a request waits |
| `[tpa] max-requests` | `5` | Requests that may wait for one player; the oldest goes first |
| `[homes] spawn-if-no-home` | `true` | `/home` without a home goes to spawn |
| `[home-limits] <group>` | `default = 3`, `vip = 5`, `staff = 10` | Homes with `soulbasics.sethome.multiple` (`default`) or `soulbasics.sethome.multiple.<group>`; without either a player has one |
| `[warps] per-warp-permission` | `false` | `/warp <name>` also needs `soulbasics.warps.<name>` |

## Texts

Players read English or German, as their game is set. To change a text, or to add a language, put
a file `plugins/soulbasics/lang/<locale>.json` into the server folder, for example `en_us.json`,
`de.json` (all German locales) or `fr_fr.json`. It only needs the keys you change; the others stay
as they are. The keys and the English texts are in
[lang/en_us.json](https://github.com/megapanelcloud/soulbasics/blob/main/lang/en_us.json), and
`%s` stands for a name, an amount or a command, in the order of the English text (`%1$s`, `%2$s`
to change the order).

```json
{
  "soulbasics.money.balance": "You have %s."
}
```

The message of a kit is written in `kits.toml`, not here.

## kits.toml

```toml
[kits.starter]
delay = 3600                 # seconds between two uses, -1: once per player, 0: no wait
items = [
    "minecraft:bread 16",    # item and count
    '{id:"minecraft:bow",count:1,components:{"minecraft:enchantments":{"minecraft:power":2}}}',
]
message = "&aHave fun! You have %soulbasics_balance_formatted%."   # optional, with placeholders
```

A kit is only given when the inventory has a free slot for each of its stacks. Every player may
take `tools`; other kits need `soulbasics.kits.<name>`, which operators have. When a kit was taken
is kept in the player's own data.

## Data

Accounts, homes, warps, spawn, switches and kits of `/createkit` are in
`plugins/soulbasics/data.log`. Back it up while the server is stopped, together with the worlds.

- Each change is one checksummed line. Changes made by SoulBasics' own commands are written before
  they count, so a killed server process keeps everything they told a player about. A line cut in
  half is left out, so a payment is never half done. The file is synced to disk in the background,
  so a power failure may cost the last moments.
- The file is rewritten in its shortest form at every start and stop, and in the background once
  it has grown to four times that size and at least 1 MiB.
- Damaged lines are reported in the log, and a copy of the old file is kept as
  `data.damaged-<time>.log`. A file that cannot be read stops the plugin instead of starting with
  empty accounts.
- Once SoulBasics stops, nothing more is written. A payment another plugin asks for in that moment
  is refused, so it cannot get lost when the plugin is loaded again (`plugins.development`).

### Money from a sale

What another plugin gives an online player, such as a shop paying for sold items, is first
*open*. SoulBasics puts a number on the player, saves the player's data and reads it back through
Soulshale. Once the saved data holds that number, it also holds the inventory without the sold
items. The money is *covered* when Soulshale then reports that data as written to disk.

Each payment is saved on the next tick. A jobs plugin may pay many times a second, without end,
so every player has a stock of 40 such saves, and one comes back each second. Someone paid all
the time empties it; from then on their payments are saved together, about once a second. A
series of sales stays within the stock. The number is put on the player at once in any case, so
that saves of the server's own carry it too. If such a save still takes the sold items along without the number,
the player's data is saved again as soon as no further money comes for a moment, at most once a
second. Money another plugin takes or moves between accounts is not
paced: the player's data is saved on the next tick, as the money is already gone. A second later
SoulBasics asks Soulshale whether that save is on disk, and saves again if it is not.

A save that fails or does not reach the disk is tried again after about a second, then with twice
the pause each time, up to a minute, and for all players together at most once a second. Purchases
and sales of those players wait for their next try. The log gets one warning, and one line once
player data is saved again; the server still logs each failed try itself.

- Open money shows in `/balance` and `/baltop` at once. It cannot be paid to others or spent
  until it is covered, usually within a fraction of a second, and within about a second or so
  for someone who is paid all the time. `/pay` says that the money is still being saved; a shop sees too
  little money.
- A server killed before that is sorted out at the next start: with the number in the saved data
  the money is paid out, without it the sale is undone, as the items are still in the inventory.
  The log names the player and the sum.
- A payment that is not saved yet is saved when the player leaves, by SoulBasics and by
  Soulshale, which saves a leaving player with auto saving off (`/save-off`) too. Money stays
  open only if both writes fail; then it waits for their next join, and a server killed before
  that undoes the sale.
- If a player's saved data cannot be read, the money stays open and the log says why. The server
  logs every failed read, so SoulBasics tries 1, 2, 4 and so on seconds apart, at most 30. After a
  repair it can take that long until the money can be spent. A player without saved data is
  reported once per start.
- `/eco set` and `/eco reset` replace open money too; `/eco take` takes covered money first.

What this does not cover:

- A sale can lose its money: when a world save falls between the sale and the next tick and the
  server is then killed, the saved inventory is without the items and without the number.
- With sales on every tick, a hard crash can cost the newest sale, even before the stock of saves
  is empty.
- With an empty stock, a server killed within about a second of payments can undo all of them.
- While player data cannot be saved, a crash can cost what was bought since. Once the cause is
  fixed, that is written at the player's next try: up to a minute later, and one player a second
  when many wait, those with fewer failed tries first.
- A purchase is written at once, before the bought items are saved. A kill within a fraction of a
  second can lose its price.
- Money given to a player who is offline is written at once. So is money another plugin gives
  very late while a player leaves, after SoulBasics has handled the leave; a plugin that takes
  items at that moment is not protected.
- The protection is about items taken from the seller's own inventory, or from a shop's sell
  screen, by a plugin that takes them before it pays.
- Restoring player files or worlds from a backup without `data.log` of the same moment is not
  covered.

## Deleting a player's data

`/deletedata <player>` says what would go and shows the player's UUID;
`/deletedata <uuid> confirm` deletes exactly that account (permission `soulbasics.deletedata`,
operators and the console). `confirm` after a name only shows the preview.

A name belongs to whoever used it last. When someone else has joined with a player's former name,
reach the former player's data by their UUID: `/deletedata <uuid>`. The server log shows it at each
login.

- It removes the balance with any open money, the stored name, homes, the `/back` place, the
  `/tptoggle` and `/paytoggle` switches, and waiting teleport requests and cooldown, and then
  rewrites `data.log` so that the old lines are gone from it. Their lines in `changes.log` and
  `changes.old.log` (see [Functions for AI agents](#functions-for-ai-agents)) go too.
- It is refused while the player is online.
- Warps, the spawn and kits are server settings and stay, whoever made them.
- A player who joins again gets a new account with the starting balance. So does `/pay` or `/eco`
  to their name: it creates the account and the name entry again.

What SoulBasics cannot remove:

- The server's own player file, `<world>/players/data/<uuid>.dat`, keeps the values SoulBasics
  put on the player: when they took each kit (`soulbasics:kit_<name>`) and the number of their
  newest sale (`soulbasics:credit`). Delete that file and its backup, `<uuid>.dat_old`, to remove
  them along with the inventory.
- Backups, `data.damaged-<time>.log` copies and server logs may still name the player.

## Functions for AI agents

SoulBasics offers functions as `soulbasics:tools` (version 1.2 of
[SoulKit's agreement](https://github.com/hthoene/SoulKit/blob/main/docs/tools.md)).
[SoulMCP](https://github.com/hthoene/SoulMCP) passes them to AI agents under names such as
`soulbasics_warp_set`. SoulBasics does not need it: without a reader nothing happens.

| Function | Takes | Answers |
|---|---|---|
| `warps` | `from`, `limit` | `warps` (name and place), `total`, `spawn` |
| `warp.set` | `name`, `world`, `x`, `y`, `z`, `yaw`, `pitch` | `name`, `place`, `before` |
| `warp.delete` | `name` | `name`, `place` |
| `spawn.set` | `world`, `x`, `y`, `z`, `yaw`, `pitch` | `place`, `before` |
| `homes` | `player`, `from`, `limit` | `player`, `uuid`, `homes`, `total` |
| `home.delete` | `player`, `name` | `player`, `uuid`, `name` |
| `balance` | `player` | `player`, `uuid`, `balance`, `shown` |
| `balances` | `from`, `limit` | `accounts`, `total`, `sum` |
| `money.give`, `money.take`, `money.set` | `player`, `amount` | `player`, `uuid`, `amount` |

- **Rights.** Give a SoulMCP key the functions it may use, for example
  `/soulmcp key allow helper soulbasics.warps`; a `full` key has all of them. `homes`, `balance`
  and `balances` are private: SoulMCP also asks for its right `soulmcp.see.private`, which shows
  more than these (addresses and private messages of players). The functions that change something
  answer without balances and home places, so they work without that right.
- **Restricted.** No function is open: a WebAssembly plugin needs the server owner's approval to
  call one.
- `player` is a name in full or a UUID. Amounts are texts as typed in `/eco`, never numbers.
  `balances` holds at most 100 entries, `warps` and `homes` at most 50, as SoulMCP passes on at
  most 20 kB; `from` skips the first ones. Places are rounded to two decimals, directions to one.
- `warps` is not private: it lists every warp with its place, also those that need a permission of
  their own.
- A call that asks for a preview, or with `_by.player`, `_by.area` or `_by.blocks`, is refused
  (`no-preview`, `not-heeded`): no function here can keep to them.
- Money changes exactly as with `/eco`, and an online player is told. A call that is refused has
  changed nothing. After a call without an answer, look at the balance before trying again.
- **Hidden players.** No function says who is online. The private functions find a hidden player
  by name, as `/balance` does.
- **Log.** Every change gets one line in the server log with the calling plugin, the agent's name
  and what it asked for; for a warp or the spawn also the old place. Agents with few rights may
  read that log, so balances and home places stay out of it. The balance before a change of money
  and the place of a deleted home go into `plugins/soulbasics/changes.log`, one line each with the
  time (UTC); so does the amount of `money.set`, which is the new balance. At 1 MiB the file
  becomes `changes.old.log`, which replaces the one before. SoulMCP writes its own log lines.
- `/deletedata`, kits and teleporting players are not offered.

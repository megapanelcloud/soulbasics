# Configuration

Restart the server after a change. A value that cannot be used keeps its default, and the log says
so. Amounts are written as text (`"12.50"`) or whole numbers.

## config.toml

| Key | Default | Meaning |
|---|---|---|
| `config-version` | `1` | Version of this file |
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
- When another plugin changes a balance (a shop selling or buying), SoulBasics saves that player's
  data file one tick later. Money taken is written at once, before the bought items are saved.
  Money given counts at once but is written one tick after the player file, so the sold items are
  gone from disk first. A server killed within that fraction of a second can lose a purchase or a
  sale's money, rather than leave both the items and the money.
- Limits of the above: Soulshale does not tell a plugin when a player file is on disk, so
  SoulBasics waits one tick, which was enough in tests but is not guaranteed on an overloaded
  server. A second money change on the same account within that instant (such as an immediate
  purchase) also writes the sale's money early.

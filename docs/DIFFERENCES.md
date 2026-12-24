# Differences from EssentialsX

SoulBasics 0.1.5 rebuilds money, homes, warps, spawn, teleport requests, back and kits. Command
names, permission suffixes and defaults follow EssentialsX where they fit.

## Behaves differently

| Topic | EssentialsX | SoulBasics |
|---|---|---|
| Negative balances | Possible down to `min-money` with a permission | Balances never go below zero |
| `/eco take` of more than there is | Lowers into the negative or to the minimum | Refused |
| Kit with a full inventory | Drops the rest on the ground | The kit is not given |
| Other players' homes | In the default player permissions | Operators only |
| `/return` | Another name of `/back` | Not registered: it is a Vanilla command |
| Kit items | Own item syntax with metadata | `item count` or SNBT |
| `/back` | After teleports and deaths | The same, for teleports of this plugin and deaths |
| Paying players who are offline | Needs `essentials.pay.offline` | Everyone who may pay |
| `/paytoggle`, `/tptoggle`, `/tpacancel` | Not among the default player permissions | Everyone |
| `soulbasics.sethome.multiple.<group>` | The config asks for `sethome.multiple` as well | The group permission is enough |
| Target outside the world border | Moved inside | The teleport is refused |
| `/tpahere` | To where the sender asked from | To where the sender is when the teleport happens; refused when they have left |
| Deleting a player's data | `/essentials reset` | `/deletedata`, for players who are offline |

## Not included in this version

Payments to all players and payment confirmation, `/tpaall`, `/tpauto`, `/kit` for another player,
commands and costs in kits, command costs, random teleport, spawning new players at the spawn and
respawning there, `/sell` and `/worth`, signs, nicknames, private messages, mail, moderation
commands and data import.

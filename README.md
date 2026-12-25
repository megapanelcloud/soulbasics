<p align="center"><img src="docs/images/icon.png" alt="MegaPanel" width="128"></p>

# SoulBasics

Money, homes, warps, spawn, teleport requests and kits for [Soulshale](https://github.com/hthoene/soulshale):
a native rebuild of the core of [EssentialsX](https://github.com/EssentialsX/Essentials).

![Soulshale release](https://img.shields.io/badge/Soulshale-0.1.0--beta.39-blue)
![Minecraft](https://img.shields.io/badge/Minecraft-26.4.1-green)
![License](https://img.shields.io/badge/license-GPL--3.0--or--later-lightgrey)

![Balance, payment and the richest players in chat](docs/images/money.png)

> [!TIP]
> **Need a Minecraft server?** Host your Soulshale server at [MegaPanel](https://megapanel.cloud/): free Soulshale package, plugins, console and backups in one panel.

SoulBasics is an independent rebuild. It is not made or endorsed by the EssentialsX team.

## Features

- **Money** that survives a killed server: payments are written before the player is told about
  them and are never half done. Money from a shop sale can be spent once the player's file on disk
  shows the sale, so a kill does not leave both the items and the money. For someone paid all
  the time, as by a jobs plugin, their file is written only about once a second. A kill within
  a moment of a shop deal can still lose it ([details](docs/CONFIGURATION.md#data)). Amounts
  are whole cents.
- **Economy service**: shops and other plugins use the same accounts through Soulshale's standard
  economy, for example [SoulShop](https://github.com/megapanelcloud/soulshop).
- **Homes, warps, spawn** across all worlds, with a safe landing place instead of lava, walls or
  the void.
- **Teleport requests** with clickable answers, `/back`, warmup and cooldown.
- **Kits** with permissions and waiting times, made in a file or from your inventory.
- **Clear messages**: one prefix and a few colours, errors that say what to do, clickable names
  and buttons, a few short sounds that can be turned off.
- English and German, chosen by each player's client; every text can be replaced. Placeholders
  for other plugins.
- **Functions for AI agents** with [SoulMCP](https://github.com/hthoene/SoulMCP).

![Homes, warps and kits in chat](docs/images/homes-warps-kits.png)

![A teleport request with accept and deny buttons](docs/images/teleport-request.png)

## Install

1. Put `soulbasics-<version>.soul` from the releases into the server's `plugins/` folder.
2. Restart the server. `plugins/soulbasics/` gets `config.toml` and `kits.toml`.

The release package is built for Linux x86_64. It needs Soulshale `v0.1.0-beta.39+mc26.4.1` or
newer and was tested with that release; the library needs glibc 2.28 or newer. Do not run it together with another economy or home
plugin that uses the same commands.

## Commands

Everyone may use the commands marked "everyone"; the others need operator status or the permission
from a permission plugin.

| Command | Does | Permission (`soulbasics.`) | Default |
|---|---|---|---|
| `/balance [player]`, `/bal`, `/money` | Shows a balance | `balance`, `balance.others` | everyone |
| `/pay <player> <amount>` | Pays another player; `1k`, `2.5m`, `1,000` work, cents follow a point | `pay` | everyone |
| `/paytoggle` | Stops or allows payments to you | `paytoggle` | everyone |
| `/balancetop [page]`, `/baltop` | The richest players | `balancetop` | everyone |
| `/eco give\|take\|set\|reset <player> [amount]`, `/economy` | Changes a balance; also from the console | `eco` | operators |
| `/sethome [name]`, `/createhome` | Saves where you stand | `sethome` | everyone |
| `/home [name]` | Goes home; `player:name` goes to another player's home | `home`, `home.others` | everyone, operators |
| `/homes` | Lists your homes | `home` | everyone |
| `/delhome <name>`, `/remhome`, `/rmhome`; `/renamehome <name> <new>` | Removes or renames a home | `delhome`, `renamehome` | everyone |
| `/warp [name]`, `/warps` | Goes to a warp; without a name, and `/warps`, lists them | `warp`, `warp.list` | everyone |
| `/setwarp <name>`, `/createwarp`; `/delwarp <name>`, `/remwarp`, `/rmwarp`; `/warpinfo <name>` | Manages warps | `setwarp`, `delwarp`, `warpinfo` | operators |
| `/spawn`, `/setspawn` | Goes to or sets the spawn | `spawn`, `setspawn` | everyone, operators |
| `/back` | Returns to where you teleported from, or died | `back`, `back.ondeath` | everyone |
| `/tpa <player>`, `/call`, `/tpask`; `/tpahere <player>` | Asks to go there, or to come here | `tpa`, `tpahere` | everyone |
| `/tpaccept [player]`, `/tpyes`; `/tpdeny [player]`, `/tpno`; `/tpacancel [player]` | Answers or takes back a request | `tpaccept`, `tpdeny`, `tpacancel` | everyone |
| `/tptoggle` | Stops or allows requests to you | `tptoggle` | everyone |
| `/kit [name]`, `/kits`; `/showkit <name>`, `/kitshow`, `/kitpreview`, `/preview` | Takes, lists and shows kits | `kit`, `kits.<name>` | everyone; `kits.tools` everyone, other kits operators |
| `/createkit <name> <seconds>`, `/kitcreate` | Makes a kit of everything you carry, up to 36 stacks; `-1`: once per player | `createkit` | operators |
| `/delkit <name>`, `/remkit`, `/rmkit`, `/deletekit` | Removes a kit; one created again under the name counts as a new kit | `delkit` | operators |
| `/kitreset <name> [player]`, `/resetkit` | Ends your waiting time, or that of a player who is online | `kitreset` | operators |
| `/deletedata <player> [confirm]` | Shows, then with the UUID and `confirm` deletes, everything SoulBasics has stored about a player who is offline; also from the console ([details](docs/CONFIGURATION.md#deleting-a-players-data)) | `deletedata` | operators |

Further permissions:

| Permission (`soulbasics.`) | Effect | Default |
|---|---|---|
| `sethome.multiple`, `sethome.multiple.<group>` | More than one home, see `[home-limits]` | nobody |
| `sethome.multiple.unlimited` | No home limit | operators |
| `teleport.timer.bypass`, `teleport.cooldown.bypass` | No warmup, no cooldown | operators |
| `kit.exemptdelay` | No waiting time for kits | operators |
| `warps.<name>` | Use a warp when `per-warp-permission` is on | |

A kit that was created while the server runs can be taken by operators at once; its permission
appears in permission plugins after the next restart.

Name suggestions leave out the players hidden from you, for example by a vanish plugin. A hidden
player's name typed in full still works, `/tpa` included.

## Configuration

`plugins/soulbasics/config.toml` and `kits.toml`; every key, and how to replace texts, is explained
in [docs/CONFIGURATION.md](docs/CONFIGURATION.md).

## Placeholders

With [soulshale-placeholders](https://github.com/MobilGame06/soulshale-placeholders), or any plugin
that resolves Soulshale's placeholders:

| Placeholder | Value | Example |
|---|---|---|
| `%soulbasics_balance%` | The player's balance | `1234.50` |
| `%soulbasics_balance_formatted%` | With the currency | `$1,234.50` |
| `%soulbasics_homes%` | Number of homes | `2` |
| `%soulbasics_baltop_name_1%` | Name on place 1 (any place) | `Steve` |
| `%soulbasics_baltop_balance_1%` | Balance on place 1 | `$15,480.50` |

The order of the richest is worked out in the background, so these two may be a little behind;
`/baltop` shows an order at most 5 seconds old.

## AI agents

With [SoulMCP](https://github.com/hthoene/SoulMCP) installed, an AI agent can use these
functions of SoulBasics, within the rights its key has. Without it nothing changes.

| Function | Does | Class |
|---|---|---|
| `warps` | Lists all warps with their places, also those with a permission of their own, and the spawn set with `/setspawn` | read |
| `warp.set` | Creates or moves a warp | change |
| `warp.delete` | Deletes a warp | danger |
| `spawn.set` | Moves the spawn | change |
| `homes` | Lists a player's homes | read, private |
| `home.delete` | Deletes a player's home | danger |
| `balance` | A player's balance | read, private |
| `balances` | The richest accounts and the sum of all money | read, private |
| `money.give`, `money.take`, `money.set` | Changes a balance, as `/eco` | danger |

By default SoulMCP asks a person before a `danger` function runs.
[Rights, answers and the log](docs/CONFIGURATION.md#functions-for-ai-agents).

## For plugin developers

SoulBasics provides Soulshale's economy service (`soulshale_plugin::services::Economy`) with one
currency (the empty name), two decimals and `transfer` in one step. Amounts given are rounded down
to cents, amounts taken up.

Take the items before you `deposit`. For an online player the money is open until their data is
saved ([details](docs/CONFIGURATION.md#money-from-a-sale)): `balance` includes it, while
`withdraw` and `transfer` answer `InsufficientFunds` when only open money would cover the amount.

## Differences from EssentialsX

Only the core was rebuilt, and some things behave differently; see
[docs/DIFFERENCES.md](docs/DIFFERENCES.md). Data of EssentialsX is not imported.

## Credits and license

SoulBasics rebuilds features, commands and permissions of
[EssentialsX](https://github.com/EssentialsX/Essentials), by the EssentialsX team and contributors
(Zenexer, ementalo, Aelux, Brettflan, KimKandor, snowleo, ceulemans, Xeology, KHobbits, md_5,
Iaccidentally, drtshock, vemacs, SupaHam, mdcfe, JRoy, pop4959 and others), based on Essentials,
Copyright (C) 2011 Essentials Team.

[NOTICE](NOTICE) lists the parts that follow the original closely.

This program is free software under the [GNU General Public License, version 3](LICENSE) or later,
without any warranty. Libraries in the package: [THIRD_PARTY_LICENSES](THIRD_PARTY_LICENSES).
The MegaPanel name and logo are not covered by the GPL-3.0 license.

---
Made by [MegaPanel](https://megapanel.cloud/) · Host your Soulshale server now at [megapanel.cloud](https://megapanel.cloud/)

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.

# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.3.0] - 2026-12-26

### Upgrading

- Replace the `.soul` file and restart the server. Data, config, permissions and kits stay as
  they are.

### Added

- Functions for AI agents (`soulbasics:tools`), which
  [SoulMCP](https://github.com/hthoene/SoulMCP) passes on: warps and the spawn, homes, balances,
  and giving, taking and setting money. Without a reader nothing changes. What such a change
  replaced and not everybody may read, a balance or the place of a home, is noted in
  `plugins/soulbasics/changes.log`, not in the server log.

### Changed

- The Linux library runs on systems with glibc 2.28 or newer; before, it needed 2.34.

### Fixed

- A sale of a player whose data file cannot be read no longer makes a log line every second.
  SoulBasics looks at the file 1, 2, 4 and so on seconds apart, at most 30, so after a repair it
  can take that long until the money can be spent.
- A payment another plugin made while SoulBasics was reloaded (`plugins.development`) could be
  confirmed and then lost. It is refused now.
- A refused `/eco take` no longer creates an account for a player who had none.

## [0.2.1] - 2026-12-25

### Upgrading

- Needs Soulshale `v0.1.0-beta.39+mc26.4.1` or newer; on an older server the plugin does not load.
- Replace the `.soul` file and restart the server. Data, config, permissions and kits stay as
  they are.

### Changed

- Money from a sale is covered once Soulshale reports the saved player data as written to disk.
  SoulBasics no longer reads the player files itself, and the `flate2` crate is gone.
- Name suggestions leave out the players hidden from the sender, for example by a vanish plugin.

### Fixed

- A save after money was taken, as by a purchase, that fails or does not reach the disk is made
  again after a second. Before, a crash in the following seconds could cost the buyer both the
  price and the goods. While the cause lasts, the tries come less and less often, up to a minute
  apart and at most one a second for all players, so that the server stays fast. After the cause
  is fixed it can therefore take up to a minute, or longer with many players, until everything is
  saved.
- While player data cannot be saved, SoulBasics warns once, instead of logging every try, and
  says when it works again.
- `/tpaccept` during the teleport cooldown no longer uses up the request.
- A player who joins while `/deletedata` runs gets an account.
- `/deletedata` no longer says the data could not be saved when it was deleted and only the
  rewrite of the file could not start.

## [0.2.0] - 2026-12-24

### Upgrading

- Replace the `.soul` file and restart the server. Data, commands, permissions and kits stay as
  they are.
- `config.toml` may get a new `[messages]` section (prefix, colour, sounds); without it the
  defaults apply. See [docs/CONFIGURATION.md](docs/CONFIGURATION.md).
- `plugins/soulbasics/lang/` is now read: each `<locale>.json` there replaces texts of the package.
  If the folder holds old copies of the package's files, delete them.

### Added

- A `[messages]` section in `config.toml`: the prefix, the accent colour and sounds on or off.
- Own texts: a `plugins/soulbasics/lang/<locale>.json` replaces single texts of the package.
- A command that lacks an argument says how it is written, instead of the server's "unknown
  command".
- Names in `/homes`, `/warps` and `/kits` can be clicked, `/baltop` has buttons for its pages, and
  a sent teleport request has a button to cancel it.
- Short sounds for refused commands, received money and kits, teleport requests and teleports.

### Changed

- All chat messages have one prefix and the same few colours; errors say what to do next.
- The warmup counts down above the hotbar, and "Teleported." appears there instead of in chat.
- `/showkit` names items in the reader's language, `/warpinfo` shows whole block coordinates and
  the world by its name.
- Reworded English and German texts.

## [0.1.5] - 2026-12-24

### Added

- `/deletedata <player>` shows what SoulBasics has stored about a player who is offline, with
  their UUID, and `/deletedata <uuid> confirm` deletes exactly that (permission
  `soulbasics.deletedata`). A UUID also reaches the data of someone whose name has passed to
  another player.

### Changed

- A player who is paid all the time by another plugin, as by a jobs plugin, no longer has their
  file written for every payment: after a stock of 40 writes, which fills again by one a second,
  it is written about once a second. A series of sales is written payment by payment as before.
  Money stays open until the write that covers it shows in the file. For someone paid all the
  time, a server killed up to about a second after a sale can lose it.
- The teleport cooldown starts when a teleport is accepted, not when the player arrives, and is
  taken back when the teleport fails or is cancelled.
- `/tpahere` brings the player to where the sender is at the time of the teleport, not to where
  they asked from. It is cancelled when the sender has left.
- A kit that is deleted and created again is a new kit: earlier uses do not count for it.

### Fixed

- `/warp` without a name, and its tab completion, listed the warps without
  `soulbasics.warp.list`.
- Commands entered quickly one after another got past the teleport cooldown.
- The README lists all command aliases and says that `/kitreset <name> <player>` needs the player
  to be online; `NOTICE` names the limit of waiting teleport requests taken from EssentialsX.

## [0.1.4] - 2026-12-24

### Fixed

- Money another plugin gave a player while they left could stay open and be dropped at the next
  restart, although the plugin had been told that the payment succeeded.
- With auto saving off (`/save-off`), a player who sold items and quit could keep both the items
  and the money when the server was killed.
- After a restart of the whole machine the new server process could be taken for the old one.
- A missing player file was warned about every minute.
- The log line for dropped money said that the items are back, which it did not know.

### Changed

- With auto saving off, money from a sale of a player who quit can be spent only after the next
  `/save-all`, their next join or the server stop.
- SoulBasics reads the player files itself and uses the `flate2` crate to unpack them.

## [0.1.3] - 2026-12-24

### Fixed

- A server killed after a shop sale could still come back with the sold items and the money: when
  the money was spent or paid to someone at once, and when the player's data was not on disk a
  tick after the save.
- Money from a sale was paid out even when saving the player failed, and after a write error it
  was not written again on its own.
- A power failure right after `data.log` was shortened could lose the newest changes.
- The comment on `[teleport] invulnerability` in `config.toml` described the old behaviour.

### Changed

- Money another plugin gives an online player cannot be spent or paid to others until the
  player's saved data shows the sale, usually a fraction of a second. A restart before that
  undoes the sale. Older versions ignore open money, so do not go back to them.

## [0.1.2] - 2026-12-24

### Fixed

- A server killed right after a shop sale could come back with the sold items in the inventory and
  the money on the account. Money given by another plugin is now written only after the player's
  data file. This closed most of that window, not all of it (see 0.1.3).

## [0.1.1] - 2026-12-24

### Fixed

- The protection after a teleport made a player unhurtable while they could still attack. It now
  only stops damage between players, in both directions.
- A teleport below the Nether's roof could put a player on top of it.
- After a player renamed and another took the old name, payments, `/eco`, `/balance` and
  `/home name:home` could reach the old account.
- Teleports could lead outside the world border.
- `/baltop` slowed the server down with many accounts; the order is now worked out in the
  background.
- Tab completion offered kits and warps the player may not use.
- `/createkit` saved kits of more than 36 stacks, which nobody could take.
- A target at the edge of a chunk was moved although it was safe.
- A teleport that another plugin cancelled still started the protection, the cooldown and `/back`.
- `data.log` only got shorter at a restart.
- Amounts with `$` or thousands separators were refused by the command. A comma anywhere else is
  refused: `1,50` is not 150.
- Another plugin giving less than a cent was told it had succeeded.

### Added

- `NOTICE`, which lists the parts that follow EssentialsX closely.

## [0.1.0] - 2026-12-24

First release: the core of EssentialsX as a native Soulshale plugin.

### Added

- Money with `/balance`, `/pay`, `/paytoggle`, `/baltop` and `/eco`, offered to other plugins as
  Soulshale's economy service.
- Homes, warps and spawn, with safe landing places.
- Teleport requests (`/tpa`, `/tpahere`), `/back`, warmup and cooldown.
- Kits with permissions and waiting times, `/createkit` from the inventory.
- `%soulbasics_...%` placeholders, English and German texts.

# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.1.2] - 2026-12-24

### Fixed

- A server killed right after a shop sale could come back with the sold items in the inventory and
  the money on the account. Money given by another plugin is now written only after the player's
  data file.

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

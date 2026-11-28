# Testnet-10 datadir snapshot (fast first sync)

A normal first sync checks the AstroBWTv3 proof of work of every header. On a small CPU this takes hours
(about 13 headers per second on 1 vCPU). A snapshot skips that: a new node is synced in seconds.

## Trust
A snapshot is a copy of another node's database. Your node does **not** re-verify the history inside it.
Use a snapshot only from a source you trust, and only for **testnet**. To verify everything yourself,
skip this page and let the node sync normally.

## Files (GitHub release assets)
- `zyanya-testnet10-snapshot-daa<score>-<date>.tar.zst` — pruned `datadir` of a synced testnet-10 node
- `zyanya-testnet10-snapshot-daa<score>-<date>.tar.zst.sha256`

Example: `zyanya-testnet10-snapshot-daa342618-20261128.tar.zst` (638 MB), SHA256
`7f324458c003e96108037451c2d363d834e85e41d5ae0487f13c5d313bb15d72`.

## Restore (Linux)
```bash
sha256sum -c zyanya-testnet10-snapshot-daa342618-20261128.tar.zst.sha256
sudo systemctl stop zyanyad                       # if the node runs as a service
APPDIR=~/.zyanyad/data                            # the node's --appdir (installer default)
mkdir -p "$APPDIR/zyanya-testnet-10"
rm -rf "$APPDIR/zyanya-testnet-10/datadir"        # only on a new or broken node
zstd -d -c zyanya-testnet10-snapshot-*.tar.zst | tar -C "$APPDIR/zyanya-testnet-10" -xf -
sudo systemctl start zyanyad
zyanya-query get-dag-info                         # is_synced becomes true after it fetches the newest blocks
```
Install `zstd` first if needed (`apt install zstd`). The node then downloads only the blocks made after the
snapshot. Tested 2026-11-28: empty node to synced in 9 s (unpack 4 s), against 30 min for a normal sync on
the same 4-core machine.

## Restore (Windows)
Stop `zyanyad.exe`, extract the archive with 7-Zip (zstd support) into
`<appdir>\zyanya-testnet-10\`, so that `<appdir>\zyanya-testnet-10\datadir` exists, then start the node.

## Making a snapshot (maintainers)
Stop the node first (a copy of a running RocksDB is not consistent), then:
`tar -C <appdir>/zyanya-testnet-10 -cf - datadir | zstd -T0 -10 -o <name>.tar.zst`, `sha256sum` it, start the node.

## Mainnet
Mainnet will not ship a datadir snapshot as the default path. The planned fix for slow first syncs is an
assume-valid checkpoint (skip the PoW check below a block hash built into the release), like Monero's
fast-block-sync. See the Zyanya v2 plan, decentralization roadmap.

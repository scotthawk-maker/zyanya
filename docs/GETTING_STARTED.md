# Getting Started with Zyanya

Zyanya is a proof-of-work blockchain you can run on a normal computer. Anyone can run a node or mine. There is
no sign-up and no premine. Right now the network is a **testnet** (`testnet-10`): the coins have no value, so it
is a safe place to try things.

This guide gets you from nothing to a running node, a wallet address, and (if you want) a miner.

---

## What you need
- A 64-bit computer running **Linux** or **Windows**
- **2 GB of RAM** and about **5 GB** of free disk space
- An internet connection with **IPv6**. Zyanya talks to other nodes over IPv6 only.
  Check: `curl -6 https://api64.ipify.org` should print an address with colons in it.

---

## 1. Install

### Linux: one command
```bash
curl -sSfL https://raw.githubusercontent.com/scotthawk-maker/zyanya/main/install.sh | bash -s -- --testnet
```
The script downloads the latest release from GitHub, checks its SHA256, installs the programs, sets up a
background service, and creates a wallet address for you. Want to read it first? Open
[`install.sh`](../install.sh) on GitHub. It is plain bash.

### Linux or Windows: download it yourself
1. Go to the [Releases page](https://github.com/scotthawk-maker/zyanya/releases).
2. Download the bundle for your system, `SHA256SUMS`, `SHA256SUMS.asc`, and `zyanya-release.asc` (or the `.sha256` file next to the bundle).
3. Verify the release signature and checksum before running anything:
   - Linux GPG + SHA256:
     ```bash
     gpg --import zyanya-release.asc
     gpg --verify SHA256SUMS.asc SHA256SUMS
     sha256sum -c --ignore-missing SHA256SUMS
     ```
   - Linux single-bundle checksum: `sha256sum -c zyanya-*-linux-x86_64.tar.gz.sha256`
   - Windows (PowerShell): `Get-FileHash .\zyanya-*-windows-x64.zip` and compare with the `.sha256` file (or verify `SHA256SUMS.asc` with Gpg4win/WSL `gpg --verify`)
4. Unpack it. Inside are:

| Program | What it does |
|---|---|
| `zyanyad` | The node. It keeps your copy of the chain and talks to other nodes. |
| `zyanya-tui-wallet` | Makes addresses, checks balances, sends coins |
| `zyanya-wallet` | Interactive command-line wallet (type `help` inside it) |
| `zyanya-miner` | CPU miner |
| `zyanya-query` | Asks your node questions (is it synced, how many peers) |
| `zyanya-explorer` | Optional local block explorer |

---

## 2. Run a node

If you used the one-command install, the node is already running as a service. Skip to step 3.

Otherwise, start it yourself:
```bash
./zyanyad --testnet --utxoindex --addpeer=[2001:19f0:5c00:12cb:5400:7ff:fe19:f7a2]:18211
```
- `--testnet` joins the testnet.
- `--utxoindex` lets the wallet check balances.
- `--addpeer` gives the node a first peer to talk to (our seed node in Chicago). After that it finds others.

Windows is the same, with `zyanyad.exe`.

### How long does the first sync take?
The first time, your node checks the work behind every block header. That uses a lot of CPU, so it is slow
on purpose. Rough times:

| Computer | First sync |
|---|---|
| 4+ cores | about 30 minutes |
| 1 small core (cheap VPS) | a few hours |

**Want it in seconds instead?** Load a snapshot. See [TESTNET_SNAPSHOT.md](TESTNET_SNAPSHOT.md).
The trade-off: you trust whoever made the snapshot instead of checking everything yourself.

---

## 3. Check that it works
Open a second terminal:
```bash
./zyanya-query --testnet get-info                 # look for: isSynced: true
./zyanya-query --testnet get-dag-info             # blockCount goes up about once a second
./zyanya-query --testnet get-connected-peer-info  # the peers you are connected to
```
Always add `--testnet`. Without it, the tools look for a mainnet node.

---

## 4. Get a wallet address
```bash
./zyanya-tui-wallet --testnet --generate-key
```
You get an address that starts with `zyanyatest:`. Your private key is saved to `~/.zyanya/wallet.key`
(on Windows, `C:\Users\<you>\.zyanya\wallet.key`).

> **Back up that file and never share it.** Whoever has it controls the coins. The wallet will not
> overwrite an existing key by accident.

Check your balance any time:
```bash
./zyanya-tui-wallet --testnet --balance
```

### Interactive CLI wallet (public node, no extra flags)
To connect straight to a public `testnet-10` node without running your own node first, launch `zyanya-wallet` with no flags:
```bash
./zyanya-wallet
```
Inside the prompt, type:
```text
connect
wallet create
```
It resolves a public endpoint automatically via `https://resolver.zyanya.dev` on `testnet-10`.

---

## 5. Mine (optional)
The node must be running and synced.
```bash
./zyanya-miner --testnet --mining-address zyanyatest:YOUR_ADDRESS --threads 4
```
- `--threads`: how many CPU cores to use. Leave one free if you use the computer for other things.
- `--cpu-percent 50`: run at half speed instead, to keep the computer quiet and cool.

Every coin you mine goes to your address. There is no hidden fee.

New blocks pay **50 ZYAN**. Half can be spent right away, and half unlocks slowly over 12 months.
Mined coins can be spent after 100 more blocks (about 2 minutes).

---

## 6. Help the network (optional)
If other nodes can reach yours, the network gets stronger. Allow **inbound TCP port 18211 over IPv6** in your
firewall or router. Nothing else needs to be open.

- **Do open:** `18211` (peer-to-peer)
- **Do not open:** `18210` (your node's control port). Keep it on your own computer.

---

## Common problems

**"No peers" or the node never syncs**
- Check IPv6: `curl -6 https://api64.ipify.org`. If that fails, your internet has no IPv6, and Zyanya
  cannot connect yet.
- Make sure you started with the `--addpeer` line from step 2.

**"IPv6 /64 subnet active inbound slot limit reached"**
Each node accepts only one connection from any one home network. This protects the network from one person
surrounding a node with fake peers. If you run two nodes at home, connect them to different peers.

**The first sync is slow**
That is expected (see step 2). Use a snapshot to skip it.

**The wallet shows 0 after mining**
Check that the miner used the same address as your wallet. New coins also need 100 blocks before they show
as spendable.

---

## More reading
- [TESTNET_SNAPSHOT.md](TESTNET_SNAPSHOT.md): fast first sync
- [MINING_QUICKSTART.md](MINING_QUICKSTART.md): mining in more detail
- [NETWORK.md](NETWORK.md): ports and IPv6 networking
- [SECURITY.md](SECURITY.md): how to report a security problem

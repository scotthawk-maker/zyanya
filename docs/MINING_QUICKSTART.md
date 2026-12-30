# Zyanya Mining Quickstart (60 Seconds to CPU Mining)

Solo mining on Zyanya requires zero AI agents, zero specialized ASICs, and zero cloud accounts. Anyone with a modern 64-bit CPU can run a sovereign node and mine native ZYAN coins using the AstroBWTv3 proof-of-work algorithm.

---

### 1. Download Official Release Binaries (v0.5.0-testnet)

Only the testnet runs. Mainnet is not open, and testnet coins have no value.

Choose the release package for your operating system:

- 🐧 **Linux x86_64 Bundle**:
  • Download: `https://github.com/scotthawk-maker/zyanya/releases/download/v0.5.0-testnet/zyanya-v0.5.0-testnet-linux-x86_64.tar.gz`
  • Includes: `zyanyad`, `zyanya-miner`, `zyanya-wallet`, `zyanya-tui-wallet`, `zyanya-query`, `zyanya-explorer`

- 🪟 **Windows x64 Bundle**:
  • Download: `https://github.com/scotthawk-maker/zyanya/releases/download/v0.5.0-testnet/zyanya-v0.5.0-testnet-windows-x64.zip`
  • Includes: `zyanyad.exe`, `zyanya-miner.exe`, `zyanya-wallet.exe`, `zyanya-tui-wallet.exe`, `zyanya-query.exe`, `zyanya-explorer.exe`

Check the download against the `.sha256` file on the [release page](https://github.com/scotthawk-maker/zyanya/releases/tag/v0.5.0-testnet) before you run it.

---

### 2. Extract Archive

- **Linux**:
  ```bash
  tar -xzvf zyanya-v0.5.0-testnet-linux-x86_64.tar.gz
  cd zyanya-v0.5.0-testnet-linux-x86_64
  chmod +x zyanyad zyanya-miner zyanya-wallet zyanya-tui-wallet zyanya-query zyanya-explorer
  ```

- **Windows**:
  Right-click `zyanya-v0.5.0-testnet-windows-x64.zip` and select **Extract All**, then open PowerShell in the extracted folder:
  ```powershell
  cd zyanya-v0.5.0-testnet-windows-x64
  ```

---

### 3. Network: Testnet-10

- 🧪 **Testnet (Live Today - Testnet-10)**:
  • Daemon: `./zyanyad --testnet --utxoindex` (RPC: `18210`, P2P: `18211`)
  • Miner: `./zyanya-miner --testnet --mining-address zyanyatest:...`
  • Address prefix: `zyanyatest:`

---

### 4. Generate Your Sovereign Mining Address

Run the wallet to create a new address. Keep the key it makes private:

- **Linux / macOS**:
  ```bash
  # Testnet
  ./zyanya-tui-wallet --testnet --generate-key
  ```

- **Windows (PowerShell)**:
  ```powershell
  # Testnet
  .\zyanya-tui-wallet.exe --testnet --generate-key
  ```

Save your generated payout address (`zyanyatest:...`).

---

### 5. Start Your Sovereign Node Daemon

Launch the node with the UTXO index enabled:

- **Linux**:
  ```bash
  # Testnet
  ./zyanyad --testnet --utxoindex
  ```

- **Windows (PowerShell)**:
  ```powershell
  # Testnet
  .\zyanyad.exe --testnet --utxoindex
  ```

Wait 10 to 30 seconds for your node to connect to the peer network and sync the latest GHOSTDAG blocks.

---

### 6. Launch AstroBWTv3 CPU Miner

Open a second terminal window and point the standalone miner to your local node:

- **Linux (Interactive)**:
  ```bash
  # Testnet
  ./zyanya-miner --testnet --threads 8 --mining-address <YOUR_ZYANYATEST_ADDRESS>
  ```

- **Windows (PowerShell)**:
  ```powershell
  # Testnet
  .\zyanya-miner.exe --testnet --threads 8 --mining-address <YOUR_ZYANYATEST_ADDRESS>
  ```

---

### 7. Run Miner as a 24/7 Background Service (Linux systemd)

To keep your miner running continuously in the background on Ubuntu, Debian, Arch, or CachyOS:

1. Create a systemd service file:
   ```bash
   sudo nano /etc/systemd/system/zyanya-miner.service
   ```

2. Paste the following configuration (replace `<YOUR_USER>` and `<YOUR_ZYANYATEST_ADDRESS>`):
   ```ini
   [Unit]
   Description=Zyanya AstroBWTv3 CPU Miner
   After=network.target zyanyad.service

   [Service]
   Type=simple
   User=<YOUR_USER>
   WorkingDirectory=/opt/zyanya
   ExecStart=/opt/zyanya/zyanya-miner --testnet --mining-address <YOUR_ZYANYATEST_ADDRESS> --cpu-percent 50 --dynamic
   Restart=always
   RestartSec=10
   LimitNOFILE=65535

   [Install]
   WantedBy=multi-user.target
   ```

3. Enable and start the service:
   ```bash
   sudo systemctl daemon-reload
   sudo systemctl enable --now zyanya-miner
   sudo journalctl -u zyanya-miner -f
   ```

---

### 8. HiveOS & Dedicated Mining Rigs

For headless mining rigs or HiveOS custom miner integration:

- **Miner Command (Testnet)**:
  ```bash
  ./zyanya-miner --testnet --zyanyad-address <NODE_IP> --port 18210 --mining-address <YOUR_ZYANYATEST_ADDRESS> --threads $(nproc)
  ```

- **Key Parameters**:
  • `--zyanyad-address`: IP of your Zyanya node daemon (default `127.0.0.1`, brackets supported for IPv6: `[2606:...]`).
  • `--port`: gRPC RPC port (`18210` for testnet).
  • `--mining-address`: Payout address receiving 50 ZYAN block rewards directly on-chain.
  • `--threads`: CPU worker thread count.
  • `--cpu-percent`: Target CPU load percentage (1-100).
  • `--dynamic`: Automatically scale threads based on host system load.
  • `--mine-when-not-synced`: Mine even when the node is synchronizing initial blocks.

---

### 9. Verification & Live Explorer

Track your mined blocks, DAG height, and network difficulty on the live block explorer:

- 🌐 **Web Explorer**: `https://zyanya.scottcloudhawk.org`
- 📊 **Network Info**: `https://zyanya.scottcloudhawk.org/api/info`
- 🤖 **WebMCP Gateway**: `https://zyanya.scottcloudhawk.org/mcp/rpc`

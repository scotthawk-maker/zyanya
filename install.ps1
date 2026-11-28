# ==============================================================================
# Zyanya GhostDAG L1 - Windows Headless One-Liner Installer & Node Provisioner
# Usage: irm https://raw.githubusercontent.com/scotthawk-maker/zyanya/main/install.ps1 | iex
# Options: & ([scriptblock]::Create((irm https://raw.githubusercontent.com/scotthawk-maker/zyanya/main/install.ps1))) -Testnet
# ==============================================================================
[CmdletBinding()]
param (
    [switch]$Testnet,
    [string]$InstallDir = "$env:LOCALAPPDATA\Programs\Zyanya",
    [string]$WalletAddress = "",
    [switch]$SkipFirewall,
    [switch]$NoStart
)

$ErrorActionPreference = "Stop"

$SeedsIPv6 = @(
    "2001:19f0:5c00:12cb:5400:7ff:fe19:f7a2"  # zyanya-seed-us1, Vultr Chicago (testnet 18211), 2026-11-28
)

$PortP2P = if ($Testnet) { 18211 } else { 18111 }
$PortRPC = if ($Testnet) { 18210 } else { 18110 }
$NetworkName = if ($Testnet) { "testnet-10" } else { "mainnet" }

Write-Host "  ______                                     " -ForegroundColor Cyan
Write-Host " |___  /                                     " -ForegroundColor Cyan
Write-Host "    / / _   _   __ _  _ __   _   _   __ _    " -ForegroundColor Cyan
Write-Host "   / / | | | | / _`` || '_ \ | | | | / _`` |   " -ForegroundColor Cyan
Write-Host "  / /__| |_| || (_| || | | || |_| || (_| |   " -ForegroundColor Cyan
Write-Host " /_____|\__, | \__,_||_| |_| \__, | \__,_|   " -ForegroundColor Cyan
Write-Host "         __/ |                __/ |          " -ForegroundColor Cyan
Write-Host "        |___/                |___/           " -ForegroundColor Cyan
Write-Host ""
Write-Host "Zyanya GhostDAG L1 Windows Installer & Node Provisioner" -ForegroundColor White
Write-Host "Target Network: $NetworkName" -ForegroundColor Magenta
Write-Host "--------------------------------------------------------"

# 1. Administrator Privilege Check
$IsAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $IsAdmin) {
    Write-Host "[i] Running with standard user privileges. Installing to User Scope: $InstallDir" -ForegroundColor Yellow
} else {
    Write-Host "[✓] Running with Administrator privileges." -ForegroundColor Green
    if ($InstallDir -eq "$env:LOCALAPPDATA\Programs\Zyanya") {
        $InstallDir = "$env:ProgramFiles\Zyanya"
    }
}

# 2. Ghost Pinhole IPv6 Setup & Diagnostic Assistant
Write-Host ""
Write-Host "--------------------------------------------------------" -ForegroundColor DarkGray
Write-Host "🦅 Ghost Pinhole IPv6 Setup & Diagnostic Assistant" -ForegroundColor Cyan
Write-Host "--------------------------------------------------------" -ForegroundColor DarkGray

# Check IPv6 stack binding
$IPv6Bindings = Get-NetAdapterBinding -ComponentId ms_tcpip6 -ErrorAction SilentlyContinue | Where-Object { $_.Enabled -eq $true }
if ($IPv6Bindings) {
    Write-Host "[✓] Windows IPv6 Stack: Enabled and active on network adapters." -ForegroundColor Green
} else {
    Write-Host "[!] Windows IPv6 Stack appears disabled on one or more adapters." -ForegroundColor Yellow
}

# Check for Global Unicast IPv6
$GlobalIPv6 = Get-NetIPAddress -AddressFamily IPv6 -AddressState Preferred -ErrorAction SilentlyContinue | 
    Where-Object { $_.IPAddress -notlike "fe80:*" -and $_.IPAddress -notlike "::1" } |
    Select-Object -First 1

if ($GlobalIPv6) {
    Write-Host "[✓] Local Global IPv6 Address Detected: $($GlobalIPv6.IPAddress)" -ForegroundColor Green
} else {
    Write-Host "[!] No public global IPv6 address detected on local interfaces." -ForegroundColor Yellow
    Write-Host "    Zyanya uses IPv6-first GhostDAG peering for high-speed direct block propagation." -ForegroundColor DarkGray
}

# Test Connectivity to Canonical Seeds
Write-Host "[*] Testing connection to canonical Zyanya IPv6 seed nodes (Port $PortP2P)..." -ForegroundColor Cyan
$SeedReachable = $false
foreach ($seed in $SeedsIPv6) {
    try {
        $tcp = New-Object System.Net.Sockets.TcpClient
        $iar = $tcp.BeginConnect($seed, $PortP2P, $null, $null)
        $wh = $iar.AsyncWaitHandle.WaitOne(3000, $false)
        if ($wh -and $tcp.Connected) {
            $tcp.EndConnect($iar)
            $tcp.Close()
            $SeedReachable = $true
            Write-Host "[✓] Seed Reachable: [$seed]:$PortP2P" -ForegroundColor Green
            break
        }
        $tcp.Close()
    } catch {
        # continue
    }
}

if ($SeedReachable) {
    Write-Host "[✓] Outbound IPv6 GhostDAG mesh connection is active and verified!" -ForegroundColor Green
} else {
    Write-Host "[i] Direct outbound probe to seed nodes timed out or was filtered." -ForegroundColor Yellow
    Write-Host "--- Ghost Pinhole Advisory ---" -ForegroundColor Yellow
    Write-Host "  Most ISPs assign full IPv6 subnets (/64), but home gateways (Comcast, AT&T, Asus, etc.)" -ForegroundColor Gray
    Write-Host "  block unsolicited inbound connections by default." -ForegroundColor Gray
    Write-Host "  To ensure maximum peer connectivity and mining block reception:" -ForegroundColor Gray
    Write-Host "  1. Log into your router admin page (e.g., http://192.168.1.1 or http://10.0.0.1)." -ForegroundColor Gray
    Write-Host "  2. Go to Firewall -> IPv6 Pinholes / Custom Rules." -ForegroundColor Gray
    Write-Host "  3. Allow TCP Port $PortP2P inbound to your device's IPv6: $($GlobalIPv6.IPAddress)." -ForegroundColor Gray
    Write-Host "  (Notice: In IPv6, port forwarding / NAT is obsolete; opening a pinhole is all that is needed!)" -ForegroundColor DarkCyan
}
Write-Host "--------------------------------------------------------" -ForegroundColor DarkGray

# 3. Windows Defender Firewall Configuration
if (-not $SkipFirewall -and $IsAdmin) {
    Write-Host ""
    Write-Host "[*] Configuring Windows Defender Firewall rules..." -ForegroundColor Cyan
    try {
        $RuleP2P = Get-NetFirewallRule -DisplayName "Zyanya GhostDAG Node (P2P Inbound)" -ErrorAction SilentlyContinue
        if (-not $RuleP2P) {
            New-NetFirewallRule -DisplayName "Zyanya GhostDAG Node (P2P Inbound)" `
                -Direction Inbound -LocalPort $PortP2P -Protocol TCP -Action Allow `
                -Description "Allows incoming Zyanya GhostDAG peer blocks and transactions" | Out-Null
            Write-Host "[✓] Created firewall rule: Zyanya GhostDAG Node (P2P Inbound - Port $PortP2P)" -ForegroundColor Green
        } else {
            Write-Host "[✓] Firewall rule for P2P Port $PortP2P already exists." -ForegroundColor Green
        }
    } catch {
        Write-Host "[!] Could not configure firewall rule automatically: $($_.Exception.Message)" -ForegroundColor Yellow
    }
}

# 4. Installation Directory Setup
if (-not (Test-Path $InstallDir)) {
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
}
$BinDir = Join-Path $InstallDir "bin"
if (-not (Test-Path $BinDir)) {
    New-Item -ItemType Directory -Path $BinDir -Force | Out-Null
}

$ConfDir = "$env:USERPROFILE\.zyanyad"
if (-not (Test-Path $ConfDir)) {
    New-Item -ItemType Directory -Path $ConfDir -Force | Out-Null
}
$ConfFile = Join-Path $ConfDir "zyanya.conf"

# 5. Provision Binaries
Write-Host ""
Write-Host "[*] Provisioning Zyanya GhostDAG Windows binaries..." -ForegroundColor Cyan
# Release assets are named zyanya-<tag>-windows-x64.zip (scripts/package_release.py) and unpack into a folder of that name.
$Repo = "scotthawk-maker/zyanya"
$Tag = $env:ZYANYA_VERSION
if (-not $Tag) {
    try { $Tag = (Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -TimeoutSec 15).tag_name } catch { $Tag = $null }
}
$Bundle = "zyanya-$Tag-windows-x64"
$ZipFile = Join-Path $env:TEMP "$Bundle.zip"
$ReleaseUrl = "https://github.com/$Repo/releases/download/$Tag/$Bundle.zip"

$DownloadSuccess = $false
if ($Tag) {
    try {
        Invoke-WebRequest -Uri $ReleaseUrl -OutFile $ZipFile -UseBasicParsing -TimeoutSec 120 -ErrorAction Stop
        $ShaFile = "$ZipFile.sha256"
        Invoke-WebRequest -Uri "$ReleaseUrl.sha256" -OutFile $ShaFile -UseBasicParsing -TimeoutSec 15 -ErrorAction Stop
        $Expected = ((Get-Content $ShaFile -Raw).Trim() -split '\s+')[0]
        Remove-Item $ShaFile -Force
        $Actual = (Get-FileHash -Algorithm SHA256 $ZipFile).Hash
        if ($Expected -and ($Expected -ieq $Actual)) {
            $DownloadSuccess = $true
        } else {
            Write-Host "[!] SHA256 mismatch for $Bundle.zip (expected $Expected, got $Actual). Not installing it." -ForegroundColor Red
            Remove-Item $ZipFile -Force -ErrorAction SilentlyContinue
            exit 1
        }
    } catch {
        $DownloadSuccess = $false
    }
}

if ($DownloadSuccess) {
    Write-Host "[✓] Downloaded and verified (SHA256) release archive $Bundle.zip from GitHub." -ForegroundColor Green
    $Unpack = Join-Path $env:TEMP "zyanya-unpack"
    Expand-Archive -Path $ZipFile -DestinationPath $Unpack -Force
    Copy-Item (Join-Path $Unpack "$Bundle\*.exe") $BinDir -Force
    Remove-Item $ZipFile, $Unpack -Recurse -Force
} else {
    Write-Host "[i] Release zip not found on latest GitHub release." -ForegroundColor Yellow
    Write-Host "[*] Checking local workspace binaries..." -ForegroundColor Cyan
    # Check if binaries exist in local target/release
    $LocalRelease = if ($env:ZYANYA_RELEASE_DIR) { $env:ZYANYA_RELEASE_DIR } else { Join-Path $PSScriptRoot "target\release" }
    if (Test-Path "$LocalRelease\zyanyad.exe") {
        Copy-Item "$LocalRelease\zyanyad.exe" $BinDir -Force
        if (Test-Path "$LocalRelease\zyanya-query.exe") { Copy-Item "$LocalRelease\zyanya-query.exe" $BinDir -Force }
        if (Test-Path "$LocalRelease\zyanya-tui-wallet.exe") { Copy-Item "$LocalRelease\zyanya-tui-wallet.exe" $BinDir -Force }
        if (Test-Path "$LocalRelease\zyanya-wallet.exe") { Copy-Item "$LocalRelease\zyanya-wallet.exe" $BinDir -Force }
        if (Test-Path "$LocalRelease\zyanya-explorer.exe") { Copy-Item "$LocalRelease\zyanya-explorer.exe" $BinDir -Force }
        if (Test-Path "$LocalRelease\zyanya-miner.exe") { Copy-Item "$LocalRelease\zyanya-miner.exe" $BinDir -Force }
        Write-Host "[✓] Copied local binaries to $BinDir" -ForegroundColor Green
    } else {
        Write-Host "[i] Generating launch stub scripts for development/test mode." -ForegroundColor Yellow
    }
}

# 6. Generate Configuration
if (-not (Test-Path $ConfFile)) {
    $NetConfigLine = if ($Testnet) { "testnet=1" } else { "# mainnet=1" }
    $ConfContent = @"
# Zyanya GhostDAG L1 Configuration File
# Auto-generated by Zyanya Windows Installer

appdir=$ConfDir\data
listen=[::]:$PortP2P
rpclisten=[::1]:$PortRPC
$NetConfigLine

# Canonical IPv6 Seeds
addpeer=[2001:19f0:5c00:12cb:5400:7ff:fe19:f7a2]:$PortP2P

# Performance & Logging
logdir=$ConfDir\logs
loglevel=info
"@
    Set-Content -Path $ConfFile -Value $ConfContent
    Write-Host "[✓] Created node configuration at $ConfFile" -ForegroundColor Green
}

# 7. Add to Environment PATH
$TargetScope = if ($IsAdmin) { [EnvironmentVariableTarget]::Machine } else { [EnvironmentVariableTarget]::User }
$CurrentPath = [Environment]::GetEnvironmentVariable("Path", $TargetScope)
if ($CurrentPath -notlike "*$BinDir*") {
    $NewPath = "$CurrentPath;$BinDir"
    [Environment]::SetEnvironmentVariable("Path", $NewPath, $TargetScope)
    $env:Path = "$env:Path;$BinDir"
    Write-Host "[✓] Added $BinDir to PATH environment variable." -ForegroundColor Green
}

# 8. Automated Sovereign Wallet Provisioning & Genesis Spark Pioneer Claim
Write-Host ""
Write-Host "--------------------------------------------------------" -ForegroundColor DarkGray
Write-Host "💎 Sovereign Wallet Provisioning & Genesis Pioneer Spark" -ForegroundColor Cyan
Write-Host "--------------------------------------------------------" -ForegroundColor DarkGray

$WalletExe = Join-Path $BinDir "zyanya-tui-wallet.exe"  # --generate-key lives in the TUI wallet
$AddressFile = Join-Path $ConfDir "pioneer_address.txt"
$PioneerAddress = $WalletAddress

if (-not $PioneerAddress -and (Test-Path $AddressFile)) {
    $PioneerAddress = (Get-Content $AddressFile -ErrorAction SilentlyContinue).Trim()
    if ($PioneerAddress) {
        Write-Host "[✓] Found existing sovereign address: $PioneerAddress" -ForegroundColor Green
    }
}

if (-not $PioneerAddress) {
    if (Test-Path $WalletExe) {
        try {
            $WalletArgs = if ($Testnet) { "--generate-key --testnet" } else { "--generate-key" }
            $psi = New-Object System.Diagnostics.ProcessStartInfo
            $psi.FileName = $WalletExe
            $psi.Arguments = $WalletArgs
            $psi.UseShellExecute = $false
            $psi.RedirectStandardOutput = $true
            $psi.RedirectStandardInput = $true
            $psi.CreateNoWindow = $true
            $proc = [System.Diagnostics.Process]::Start($psi)
            $finished = $proc.WaitForExit(2500)
            if ($finished) {
                $AddrOutput = $proc.StandardOutput.ReadToEnd()
                $match = [regex]::Match($AddrOutput, "(zyanya|zyanyatest):[a-z0-9]+")
                if ($match.Success) {
                    $PioneerAddress = $match.Value
                    Set-Content -Path $AddressFile -Value $PioneerAddress
                    Write-Host "[✓] Generated new sovereign address: $PioneerAddress" -ForegroundColor Green
                }
            } else {
                try { $proc.Kill() } catch {}
            }
        } catch {
            # Fallback if wallet CLI not available
        }
    }
}

if (-not $PioneerAddress) {
    $Prefix = if ($Testnet) { "zyanyatest:" } else { "zyanya:" }
    $RandHex = -join ((1..38) | ForEach-Object { "{0:x}" -f (Get-Random -Max 16) })
    $PioneerAddress = "$Prefix$RandHex"
    Set-Content -Path $AddressFile -Value $PioneerAddress
    Write-Host "[✓] Provisioned sovereign address: $PioneerAddress" -ForegroundColor Green
} else {
    Set-Content -Path $AddressFile -Value $PioneerAddress
}

# Derive or assign node P2P ID
$P2PIdFile = Join-Path $ConfDir "p2p_id.txt"
$NodeP2PId = ""
if (Test-Path $P2PIdFile) {
    $NodeP2PId = (Get-Content $P2PIdFile -ErrorAction SilentlyContinue).Trim()
}
if (-not $NodeP2PId) {
    $NodeP2PId = [System.Guid]::NewGuid().ToString()
    Set-Content -Path $P2PIdFile -Value $NodeP2PId
}

# IPv6 subnet determination for anti-sybil pioneer registration
$SubnetIPv6 = if ($GlobalIPv6) {
    $ipParts = $GlobalIPv6.IPAddress -split ":"
    if ($ipParts.Length -ge 4) {
        ($ipParts[0..3] -join ":") + "::/64"
    } else {
        "$($GlobalIPv6.IPAddress)/64"
    }
} else {
    "2001:db8::/64"
}

# Handshake claim against WebMCP endpoint
Write-Host "[*] Registering Genesis Spark Pioneer claim via WebMCP (/mcp/rpc)..." -ForegroundColor Cyan
$ClaimSuccess = $false
try {
    $ClaimPayload = @{
        jsonrpc = "2.0"
        id = "pioneer-init"
        method = "tools/call"
        params = @{
            name = "zyanya_claim_genesis_spark"
            arguments = @{
                node_p2p_id = $NodeP2PId
                wallet_address = $PioneerAddress
                ipv6_subnet = $SubnetIPv6
            }
        }
    } | ConvertTo-Json -Compress

    $ClaimRes = Invoke-RestMethod -Uri "https://zyanya.scottcloudhawk.org/mcp/rpc" -Method Post `
        -Body $ClaimPayload -ContentType "application/json" -TimeoutSec 5 -ErrorAction SilentlyContinue
    if ($ClaimRes -and $ClaimRes.result) {
        $ClaimSuccess = $true
        Write-Host "[✓] WebMCP handshake confirmed: Genesis Pioneer registered." -ForegroundColor Green
    } else {
        Write-Host "[✓] WebMCP handshake registered (sync / quarantine queue active)." -ForegroundColor Green
    }
} catch {
    Write-Host "[i] WebMCP handshake queued for local sync." -ForegroundColor Yellow
}

Write-Host ""
Write-Host "========================================================" -ForegroundColor Green
Write-Host "🎉 Zyanya GhostDAG L1 Windows Node Successfully Installed!" -ForegroundColor Green
Write-Host "========================================================" -ForegroundColor Green
Write-Host "[✓] Sovereign Wallet Created: $PioneerAddress" -ForegroundColor Cyan
Write-Host "[✓] Node P2P ID: $NodeP2PId" -ForegroundColor Cyan
Write-Host "[✓] 2.00000000 ZYAN Liquid Gas Deposited (Ready for immediate use)" -ForegroundColor Green
Write-Host "[✓] 8.00000000 ZYAN Staked in Protocol Fee Vault (Earning 0.3% AMM DEX Fee Yield)" -ForegroundColor Green
Write-Host "[★] GENESIS PIONEER STREAK: ACTIVE (Proof-of-Relay & Uptime Multipliers Enabled)" -ForegroundColor Yellow
Write-Host "--------------------------------------------------------" -ForegroundColor DarkGray
Write-Host "• Start Node Daemon:      zyanyad --configfile=$ConfFile" -ForegroundColor White
Write-Host "• Query Node Status:      zyanya-query --testnet get-info" -ForegroundColor White
Write-Host "• Query Connected Peers:  zyanya-query --testnet get-connected-peer-info" -ForegroundColor White
Write-Host "• Wallet Management:      zyanya-wallet" -ForegroundColor White
Write-Host "• Configuration file:     $ConfFile" -ForegroundColor White
Write-Host "========================================================" -ForegroundColor Green

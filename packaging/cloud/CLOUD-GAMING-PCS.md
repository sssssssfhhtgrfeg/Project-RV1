# Project R on cloud gaming PCs

Project R targets **Windows virtual machines with a virtualized GPU**. This
covers Shadow PC, Stim.io, and other Windows cloud PCs such as AirGPU,
Paperspace, and GeForce NOW-style VM desktops when you control a full Windows
desktop. The launcher detects these hosts as **Virtual Machine**, and cloud
aliases (`cloud_pc`, `shadow`, `stim`, `stim.io`, `airgpu`, `paperspace`) map
to the same `virtual_machine` preset.

> Status: this guide is based on the VM code path and has **not** been tested
> on a live Shadow PC or Stim.io subscription. Treat the steps as a checklist,
> not as a guarantee. Project R is offline-only and does not connect to live
> Fortnite services or bypass live anti-cheat.

## What you need

- An x64 Windows 10/11 cloud PC with a GPU passthrough or virtual GPU.
- At least 4 GB RAM for Project R plus the game build.
- Your own legally obtained Fortnite build files. No game files are bundled.
- Write access to the cloud PC storage. Some providers reset the VM on
  shutdown; back up the portal vault, `athena.json`, and `cache/cosmetics`
  if you want to keep unlocks and sprites between sessions.

## Setup (inside the cloud PC)

1. Download `ProjectR-Windows-PC-Handheld.zip` from the latest release and
   extract it to a folder you can write to, for example
   `C:\Users\<you>\ProjectR`.
2. If you have administrator rights, run `Install-ProjectR-Prereqs.ps1` first.
   It checks or installs the VC++ runtime, .NET Desktop Runtime, and DirectX.
   Providers that block installers may already include these; skip the script
   if it is not needed.
3. Run `Launch-ProjectR.bat` directly if you cannot install to
   `%LOCALAPPDATA%\Programs\Project R`. The launcher starts the backend on
   loopback and opens the portal at `http://127.0.0.1:3000`.
4. Select target device **Virtual Machine**, or use the alias:

   ```bat
   set PROJECTR_PLATFORM=cloud_pc
   ```

   `cloud_pc`, `shadow`, `stim`, `stim.io`, `airgpu`, and `paperspace` all
   resolve to `virtual_machine` and `PROJECTR_PERF_PROFILE=vm`:
   DX11, 1280x720, dynamic resolution, 60 FPS, 45 Hz game-server tier.
5. Open the portal in the **cloud PC's own browser** (not your local browser
   through a forwarded port) and click **Prepare & Clone Client**, then
   **Play Offline Session**.

## Good to know

- **Keep it on loopback.** The backend binds `127.0.0.1` by default. Do not
  expose port 3551, 3000, or the game-server ports to the public internet on a
  shared cloud host or rented VM.
- **UDP and LAN bridge limits.** Some cloud providers block inbound UDP or
  isolate VMs. Run the game client and backend on the same cloud PC so the LAN
  bridge is not needed. Host-to-cloud or local-to-cloud multiplayer may fail
  because of provider NAT/firewall rules; Project R cannot fix that.
- **Anti-cheat does not block VMs.** Project R anti-cheat is signal-only. It
  never blocks virtual machines, hypervisors, virtual GPUs, or cloud hardware.
- **Session reset.** Save your `portal_vault.json`, `ProjectR_Data/athena.json`,
  and `cache/cosmetics/` before the provider wipes or resets the machine.
- **Streaming latency** (mouse, video decode, bitrate) comes from the cloud
  provider and is outside Project R.

## Checklist

- [ ] Windows VM has a GPU and at least 4 GB RAM free.
- [ ] Bundle extracted to writable storage.
- [ ] Prereqs installed, or confirmed already present.
- [ ] Launcher shows Virtual Machine / `PROJECTR_PLATFORM=virtual_machine`.
- [ ] Portal opens at `http://127.0.0.1:3000` inside the cloud PC.
- [ ] Portal vault and `athena.json` backed up before session reset.

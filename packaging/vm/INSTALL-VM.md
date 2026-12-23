# Project R — Virtual Machine Setup Guide

Covers VMware, VirtualBox, Hyper-V, KVM, QEMU, Proxmox, Parallels, and cloud VMs.
Use the **Virtual Machine** target device for every hypervisor.

## 1. Prepare the VM

- Give the VM at least **4 GB RAM** and 4 CPU cores if your host allows it.
- Enable **3D acceleration** (VMware SVGA3D, VirtualBox VMSVGA, virtio-gpu/VirGL,
  or your hypervisor's GPU option).
- Use a **bridged** or **host-only** network adapter on a private network for
  host-to-VM play. Do not expose Project R to the public internet.

## 2. Choose a host layout

**Option A — everything inside a Windows guest**

1. Download `ProjectR-Windows-PC-Handheld.zip` inside the guest and extract it.
2. Run `Install-ProjectR.bat`, then open `ProjectR-Launcher.exe`.
3. Select **Virtual Machine** as the target device.
4. Pick your legally obtained Fortnite build folder, click **Prepare & Clone
   Client**, pick a playlist, and click **Play Offline Session**.

**Option B — backend on the host, client in the guest**

1. Start `ProjectR-Backend` (and the portal) on the host.
2. On the host, run `ProjectR-Shield plan virtual_machine --lan-ip <host-ip>` to
   print the connection plan, environment, and ports.
3. In the guest, set `PROJECTR_BACKEND_URL=http://<host-ip>:3551` and
   `PROJECTR_PLATFORM=virtual_machine`, `PROJECTR_PERF_PROFILE=vm` before
   launching the client/launcher.
4. Allow TCP 3551, TCP 3552, and UDP 7777+ on the host's private-network
   firewall only.

## 3. What the VM profile changes

- `GameUserSettings.ini`: `PreferredRHI=DX11`, dynamic resolution, 1280×720,
  60 FPS, fullscreen.
- Launcher sets `PROJECTR_PLATFORM=virtual_machine` and
  `PROJECTR_PERF_PROFILE=vm` even if `auto` was inherited.
- Game server uses the `vm` tier: 45 Hz tick, 200000 cull distance, 12 Hz AI,
  8 Hz NPC, 120 replicated actors.
- `ProjectR-Shield plan virtual_machine` returns transport `native_dll_vm`.

## 4. Anti-cheat on a VM

Anti-cheat is enabled by default and supports virtual machines. It **never**
blocks a VM, hypervisor, or virtual hardware. VMware, VirtualBox, Hyper-V,
KVM/QEMU, Proxmox, Parallels, virtio, SVGA3D, VM tools, and virtual
audio/network/GPU drivers are allowed. It only reacts to cheat signals:
injected cheat modules, impossible movement/fire-rate/packet/inventory
anomalies, forged tokens, and bans.

See `ProjectR.toml` `[anticheat]` and `projectr_anticheat.toml`. Disable with
`enabled = false` or `PROJECTR_ANTICHEAT_ENABLED=0`.

## 5. Tips and limits

- If the game stutters, lower the guest resolution to 1280×720 and keep dynamic
  resolution on. Do not use software rendering.
- Real host-to-VM gameplay was not tested in this build environment. Validate
  DLL injection, reflection, and network latency on your own hypervisor.
- Friend sessions are still experimental. See the README friends section.

import { Shield, Cpu, HardDrive, Gamepad2, Terminal } from 'lucide-react';

const COMPONENTS = [
  {
    name: 'project-r-shared',
    stack: 'Rust Library',
    target: 'AccountVault, MCP (athena, common_core, campaign, theater0-2, outpost, creative), Locker V4, ShopAI, Shield',
    icon: Cpu,
  },
  {
    name: 'project-r-backend',
    stack: 'Rust (axum, tokio-tungstenite, redb, dashmap, quick-xml)',
    target: '127.0.0.1:3551 HTTP/EOS • 127.0.0.1:3552 XMPP WS • 127.0.0.1:3553 Admin API',
    icon: Terminal,
  },
  {
    name: 'project-r-hook',
    stack: 'Rust cdylib (retour + windows)',
    target: 'ProjectR_Hook.dll — SSL/URL redirect, Saved_ProjectR_v31 isolation, IoStore bypass, Shield, Dev Trainer',
    icon: Shield,
  },
  {
    name: 'project-r-launcher',
    stack: 'Rust GUI (eframe/egui) + CI CLI',
    target: 'ProjectR-Launcher.exe — 1-Click Setup, Admin Locker, ShopAI, Backport Studio, --e2e-test --mock-verify',
    icon: Gamepad2,
  },
  {
    name: 'project-r-backporter',
    stack: 'C# .NET 10 (CUE4Parse + UAssetAPI)',
    target: 'Extracts outfits/Kicks/emotes, downgrades to UE 5.4 (v31.40), packs ~mods\\pakchunk99-ProjectR_Backports_P',
    icon: HardDrive,
  },
  {
    name: 'project-r-gameserver',
    stack: 'C++20 MSVC x64 DLL',
    target: 'ProjectR_GS.dll — 60 Hz UDP (127.0.0.1:7777), BR/ZB/Reload/Creative/STW, AI Bots (0-99), Reward Reporting',
    icon: Cpu,
  },
];

export default function App() {
  return (
    <div className="min-h-screen bg-zinc-950 text-zinc-100 p-8">
      <div className="max-w-5xl mx-auto space-y-6">
        <header className="border-b border-zinc-800 pb-5">
          <p className="text-xs font-mono uppercase tracking-widest text-amber-400">
            Chapter 5 Season 4 • v31.40 • UE 5.4
          </p>
          <h1 className="text-3xl font-bold tracking-tight mt-1">
            Project R — Offline Preservation Suite
          </h1>
          <p className="text-sm text-zinc-400 mt-2">
            Strictly loopback isolated on <span className="font-mono text-zinc-200">127.0.0.1</span>{' '}
            (HTTP 3551, XMPP 3552, Admin 3553, GameServer UDP 7777 @ 60 Hz).
          </p>
        </header>

        <section className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {COMPONENTS.map((comp) => {
            const Icon = comp.icon;
            return (
              <div
                key={comp.name}
                className="rounded-xl border border-zinc-800 bg-zinc-900/70 p-4 space-y-2"
              >
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2 font-mono text-sm font-semibold text-zinc-100">
                    <Icon className="w-4 h-4 text-amber-400" />
                    {comp.name}
                  </div>
                  <span className="text-xs font-mono text-zinc-400">{comp.stack}</span>
                </div>
                <p className="text-xs text-zinc-400 leading-relaxed">{comp.target}</p>
              </div>
            );
          })}
        </section>
      </div>
    </div>
  );
}

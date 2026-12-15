<div align="center">

<img src=".github/media/RepoBanner.png" alt="Krylo Client Banner" />

# Krylo Client

A personal, custom-branded Minecraft launcher and client built on top of [Polyfrost/OneLauncher](https://github.com/Polyfrost/OneLauncher) (GPL-3.0).

</div>

## Features
- **Custom Branding:** Hexagonal **K** crest emblem with dynamic background-aware color tinting.
- **Krylo Dark Theme:** Deep obsidian UI (`#0A0D12`) with electric cyan (`#00E5FF`) accents.
- **Full OneClient Ecosystem:** All OneClient performance mods, Modrinth integration, and Minecraft instances out of the box.
- **Cloud Build:** Automated Windows `.exe` builds via GitHub Actions (`.github/workflows/krylo_build.yml`).

## Updating
Run the 1-click update script in PowerShell to pull the latest upstream `Polyfrost/OneLauncher` changes, keep all Krylo Client branding, and trigger a fresh cloud build:

```powershell
.\update_krylo.ps1
```

## License
Licensed under **GPL-3.0-only**, matching upstream [Polyfrost/OneLauncher](https://github.com/Polyfrost/OneLauncher).

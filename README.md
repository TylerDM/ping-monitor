# Ping Tray Monitor

A tiny Windows tray app whose icon is your current ping, in milliseconds, to a host you choose. (It was called Ping Monitor up to version 1.0.0.)

![The Stats tab: now, average, minimum, maximum and packet loss over a chart of latency and packet loss](docs/stats.png)

- **Left-click** the icon to open the Stats tab: a chart of latency and packet loss over the last 12 hours (kept in memory only, so it starts empty each time the app starts), with a summary (now, average, min, max, loss). It updates live.
- The **Settings** tab sets the host, ping interval, the icon's font family and weight, and whether it starts when you sign in, and has the Updates card. The number is always drawn as large as the icon allows, next to a small fixed-size `ms`.
- **Right-click** for a menu with Open, Settings, Check for updates and Quit.
- **Hover** for a tooltip with the last result, plus the average and packet loss over the last 60 pings.

The window is WinUI 3 (through [`windows-reactor`](https://crates.io/crates/windows-reactor)), with Windows 11's Mica backdrop, and follows the system's light or dark mode.

The number is drawn in the taskbar's own font (Segoe UI Variable) and text colour up to 50 ms, then shifts towards red, fully red at 200 ms. `×` means the request timed out and `!` means an error (hover for details). Colours follow the light or dark taskbar theme.

## Installing

Download **[PingMonitor.msi](https://github.com/TylerDM/ping-monitor/releases/latest/download/PingMonitor.msi)** from the latest release and run it. It installs for your account only (no admin prompt) into `%LOCALAPPDATA%\Programs\PingMonitor`, adds a Start Menu shortcut, starts Ping Tray Monitor at sign-in, and launches it.

The MSI isn't code-signed, so the first time, SmartScreen may say "Windows protected your PC": choose **More info**, then **Run anyway**.

Ping Tray Monitor needs the [Windows App Runtime](https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads) 2.6.4 or later (x64), which many Windows 11 PCs already have. If it's missing, Ping Tray Monitor says so when it starts and offers to open the download page.

- **Updates:** Ping Tray Monitor checks GitHub for a new release a minute after it starts and then daily. When there is one, the tray tooltip says so and the tray menu gets **Install update**; choose it (or **Install update** on the Settings tab) and it downloads, installs and restarts itself. **Check for updates** in the menu checks right away. Installing a newer MSI by hand works too.
- **Starting at sign-in:** on by default. Untick **Start Ping Tray Monitor when I sign in** on the Settings tab to stop it (Task Manager → Startup apps controls the same switch). Updates keep your choice.
- **Uninstalling:** Settings → Apps → Installed apps → Ping Tray Monitor → Uninstall. Your settings in `%APPDATA%\PingMonitor` are kept.

## Settings

Settings are stored per user in `%APPDATA%\PingMonitor\config.json`:

```json
{
  "host": "1.1.1.1",
  "interval_ms": 5000,
  "font_family": "Segoe UI Variable Text",
  "font_weight": 400
}
```

The interval can be anything from 250 ms to 1 hour. Changes made on the Settings tab take effect as soon as you choose **Save**.

## Building

You need Rust (MSVC toolchain; `rust-toolchain.toml` pins the version) and the Visual Studio Build Tools with the C++ workload. Running it needs the Windows App Runtime (see above).

```bash
cargo build --release
```

The binary ends up at `target\release\ping-monitor.exe`. The app icon (`assets\app.ico`) is drawn by `scripts/make-icon.ps1`; edit the script and rerun it to change the icon. Release builds have no console window; debug builds keep one for logging.

The installer is built with [WiX](https://wixtoolset.org/), pinned as a repo-local dotnet tool in `dotnet-tools.json` (it needs the .NET SDK). `scripts/build-msi.ps1` builds `target\wix\PingMonitor.msi`, versioned from `Cargo.toml`.

To build and install your working copy the same way a release installs, replacing whatever version is installed:

```bash
pwsh -File install.ps1
```

`install.ps1 -Uninstall` removes it.

### Microsoft Store package

`scripts/build-msix.ps1` builds `target\msix\PingMonitor.msix`, the package for the Microsoft Store, from the same exe. The manifest is `installer\msix\AppxManifest.xml`; `installer\msix\store.json` holds the package identity Partner Center assigned and the Store ID (`9NPD0ZHFHGTK`). The package is unsigned, because the Store signs it.

The release workflow builds the package for every tag too. When the repository variable `STORE_PUBLISH` is `true`, its **Submit to the Microsoft Store** job uploads it to Partner Center as a new submission and sends it for certification. That job signs in with four repository secrets from a Microsoft Entra app that has the Manager role in Partner Center: `PARTNER_CENTER_TENANT_ID`, `PARTNER_CENTER_SELLER_ID`, `PARTNER_CENTER_CLIENT_ID` and `PARTNER_CENTER_CLIENT_SECRET`. Partner Center accepts one submission at a time, so the job fails if the previous one is still in certification; re-run it once that finishes.

The exe notices when it runs from a package and behaves as a Store app should:

- the Store installs the Windows App Runtime and updates, so there's no update check, no **Check for updates** and no update prompt;
- starting at sign-in is the package's startup task instead of the `Run` key;
- Windows keeps its settings in the package's own folder, so they're separate from an MSI install's and removed when it's uninstalled.

To try the packaged app, turn on Developer Mode (Settings → System → For developers), quit any other running copy, and run `scripts/build-msix.ps1 -Register`. `Get-AppxPackage *PingTrayMonitor* | Remove-AppxPackage` removes it.

## Releasing

```bash
pwsh -File scripts/release.ps1 0.2.0
```

That bumps the version in `Cargo.toml`, commits, tags `v0.2.0` and pushes. The tag starts `.github/workflows/release.yml`, which builds the MSI and publishes the GitHub release; installed copies offer the update within a day. Versions must go up: the updater only offers a release newer than what's running, and the MSI refuses to downgrade.

## Cross-platform development

The app only runs on Windows, but the repository works the same from Linux. The goal: a file has the same bytes on Windows and Linux, and nobody ever sees a diff that is purely line endings.

**`.gitattributes`** is committed, so it applies to every clone. It sets `* text=auto eol=lf`, which **overrides** `core.autocrlf`, so it works no matter how a given machine is configured. The exceptions are `.bat` and `.cmd`, which keep CRLF because the Windows batch interpreter requires it.

**`scripts/setup-git.ts`** applies what `.gitattributes` cannot, because those settings live in `.git/config` and are not cloned. Run it once after cloning:

```bash
node scripts/setup-git.ts
```

| Setting                              | Why                                                   |
| ------------------------------------ | ----------------------------------------------------- |
| `core.autocrlf=false`, `core.eol=lf` | Let `.gitattributes` be the only authority            |
| `core.ignorecase=false`              | `Foo.rs` and `foo.rs` are different files             |
| `core.longpaths=true`                | `target/` paths can exceed the 260-char Windows limit |
| `merge.conflictstyle=zdiff3`         | Conflict markers include the common ancestor          |

`.editorconfig` covers the other half: what your editor writes. Both agree on LF, UTF-8, and a final newline.

**`rust-toolchain.toml`** pins the compiler and adds the `x86_64-pc-windows-msvc` target everywhere. On Linux you can't link the app, but you can check and lint it as Windows code:

```bash
cargo clippy --target x86_64-pc-windows-msvc
```

The VS Code settings point rust-analyzer at that target too, so it resolves the Win32 imports.

> **Case sensitivity.** `core.ignorecase=false` assumes the source directory is case-sensitive. On Windows that is a per-directory flag. Check and enable it:
>
> ```bash
> fsutil.exe file queryCaseSensitiveInfo X:\source
> ```
>
> If the directory is _not_ case-sensitive, drop `core.ignorecase` from `scripts/setup-git.ts`; otherwise git reports phantom renames.

If the whole repo ever shows as modified, it is a normalization mismatch:

```bash
git add --renormalize .
```

## Notes

- Pings use the Windows ICMP API (`IcmpSendEcho`), so no administrator rights are needed.
- Only IPv4 is supported for now. Host names resolve to their first IPv4 address.

# Nexus Tailscale GUI

Rust desktop wrapper for the Nexus self-hosted Tailscale/Headscale client.

- No command line required: fill in the auth key (or drop the JSON config exported by the cloud console) and click Connect.
- The GUI starts `tailscaled` with a dedicated local socket and runs `tailscale up` internally with the selected server, auth key, hostname, tags, accept-routes and accept-dns options.
- Requires Administrator (Windows) or root/sudo (Linux/macOS) because WireGuard TUN setup needs elevated privileges. On Windows the GUI automatically requests UAC elevation; it also hides console windows for `tailscale`/`tailscaled` commands.
- Binaries `tailscale` / `tailscaled` must be placed next to `nexus-tailscale-gui` (the Release archives already include all three). The Windows archive also includes `wintun.dll` (required by Windows TUN); keep it next to `tailscaled.exe`.
- On Windows, `tailscaled` is started with `--windows-mode=dev` using the per-user named pipe, and its output is written to `%LOCALAPPDATA%\NexusTailscale\tailscaled.log` for troubleshooting.
- On Windows the GUI automatically cleans up stale bundled `tailscaled.exe` processes and leftover Tailscale/Wintun virtual adapters before connecting, retries once after cleanup, and silently adds Windows Firewall allow rules for `tailscaled.exe` and UDP 41641. Connecting runs in the background with a progress spinner so the window does not freeze.
- The GUI embeds `assets/DroidSansFallbackFull.ttf` (Apache-2.0) as a CJK fallback font so Chinese UI labels render correctly on all platforms.

### Windows code signing

Windows Authenticode signing is performed automatically by `.github/workflows/nexus-release.yml`
when these repository secrets are configured:

- `WINDOWS_COD_SIGN_PFX_BASE64`: base64 of the company code-signing `.pfx` (or `.p12`) certificate
- `WINDOWS_COD_SIGN_PFX_PASSWORD`: certificate password

The certificate Subject/CN must be the company name shown as publisher (for example
`上海海文信息技术有限公司`). Use an EV code-signing certificate for immediate SmartScreen
trust; an OV certificate may still show SmartScreen warnings until reputation is built.
Without a trusted CA-issued certificate, Windows will continue to show the unknown-publisher
SmartScreen warning even if file metadata contains the company name.

Open-source repository: https://github.com/hwua-hi168/tailscale

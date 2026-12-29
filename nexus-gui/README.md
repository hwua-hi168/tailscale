# Nexus Tailscale GUI

Rust desktop wrapper for the Nexus self-hosted Tailscale/Headscale client.

- No command line required: fill in the auth key (or drop the JSON config exported by the cloud console) and click Connect.
- The GUI starts `tailscaled` with a dedicated local socket and runs `tailscale up` internally with the selected server, auth key, hostname, tags, accept-routes and accept-dns options.
- Requires Administrator (Windows) or root/sudo (Linux/macOS) because WireGuard TUN setup needs elevated privileges.
- Binaries `tailscale` / `tailscaled` must be placed next to `nexus-tailscale-gui` (the Release archives already include all three).

Open-source repository: https://github.com/hwua-hi168/tailscale

# Tailscale

https://tailscale.com

Private WireGuard® networks made easy


## Nexus 自建 Headscale 客户端 fork（本仓库）

这是 `hwua-hi168/tailscale` 维护的 Tailscale 开源客户端分支，目标是在**不使用 Tailscale 官方控制服务器**的情况下，配合自建 Headscale 实现零配置接入和 P2P/NAT 穿透。

- **开源仓库**：https://github.com/hwua-hi168/tailscale
- **客户端下载页**：https://hwua-hi168.github.io/tailscale/ （GitHub Pages，需在仓库 Settings → Pages 启用）
- **GitHub Releases 下载**：https://github.com/hwua-hi168/tailscale/releases/latest
  - Linux x64：https://github.com/hwua-hi168/tailscale/releases/latest/download/nexus-tailscale-linux-amd64.tar.gz
  - Linux ARM64：https://github.com/hwua-hi168/tailscale/releases/latest/download/nexus-tailscale-linux-arm64.tar.gz
  - macOS Intel：https://github.com/hwua-hi168/tailscale/releases/latest/download/nexus-tailscale-darwin-amd64.tar.gz
  - macOS Apple Silicon：https://github.com/hwua-hi168/tailscale/releases/latest/download/nexus-tailscale-darwin-arm64.tar.gz
  - Windows x64：https://github.com/hwua-hi168/tailscale/releases/latest/download/nexus-tailscale-windows-amd64.zip
  - SHA256：https://github.com/hwua-hi168/tailscale/releases/latest/download/SHA256SUMS
- **默认控制服务器**：`https://headscale.hi168.com`
- **图形客户端**：Release 压缩包内包含 `nexus-tailscale-gui`（Rust 桌面封装），可直接填写接入密钥或拖入网页导出的 `nexus-tailscale.json`，点击「连接」即可，无需命令行。
- **配置方式**：`tailscaled` 自动加载 `/etc/nexus/tailscale.json`（或 `NEXUS_TAILSCALE_CONFIG`、`/etc/tailscale/config.hujson`、`/etc/tailscale/config.json`）；支持服务端下发的 preauth key、Hostname、AdvertiseTags、AdvertiseRoutes 等，用户无需手动执行 `tailscale up --login-server ... --auth-key ...`。
- **自动构建**：推送 `v*` tag 或手动触发 `.github/workflows/nexus-release.yml`，自动编译 Linux/macOS/Windows 客户端并上传到 GitHub Releases；`.github/workflows/nexus-pages.yml` 自动部署下载页到 GitHub Pages。
- **许可**：遵循上游 Tailscale 的 BSD-3-Clause 许可证；Tailscale 名称和商标归其各自权利人所有。

配置说明见 [`docs/nexus/selfhosted.md`](docs/nexus/selfhosted.md)，配置示例见 [`nexus-tailscale-config.example.json`](nexus-tailscale-config.example.json)。

## Overview

This repository contains the majority of Tailscale's open source code.
Notably, it includes the `tailscaled` daemon and
the `tailscale` CLI tool. The `tailscaled` daemon runs on Linux, Windows,
[macOS](https://tailscale.com/kb/1065/macos-variants/), and to varying degrees
on FreeBSD and OpenBSD. The Tailscale iOS and Android apps use this repo's
code, but this repo doesn't contain the mobile GUI code.

Other [Tailscale repos](https://github.com/orgs/tailscale/repositories) of note:

* the Android app is at https://github.com/tailscale/tailscale-android
* the Synology package is at https://github.com/tailscale/tailscale-synology
* the QNAP package is at https://github.com/tailscale/tailscale-qpkg
* the Chocolatey packaging is at https://github.com/tailscale/tailscale-chocolatey

For background on which parts of Tailscale are open source and why,
see [https://tailscale.com/opensource/](https://tailscale.com/opensource/).

## Using

We serve packages for a variety of distros and platforms at
[https://pkgs.tailscale.com](https://pkgs.tailscale.com/).

## Other clients

The [macOS, iOS, and Windows clients](https://tailscale.com/download)
use the code in this repository but additionally include small GUI
wrappers. The GUI wrappers on non-open source platforms are themselves
not open source.

## Building

We always require the latest Go release, currently Go 1.27. (While we build
releases with our [Go fork](https://github.com/tailscale/go/), its use is not
required.)

```
go install tailscale.com/cmd/tailscale{,d}
```

If you're packaging Tailscale for distribution, use `build_dist.sh`
instead, to burn commit IDs and version info into the binaries:

```
./build_dist.sh tailscale.com/cmd/tailscale
./build_dist.sh tailscale.com/cmd/tailscaled
```

If your distro has conventions that preclude the use of
`build_dist.sh`, please do the equivalent of what it does in your
distro's way, so that bug reports contain useful version information.

## Bugs

Please file any issues about this code or the hosted service on
[the issue tracker](https://github.com/tailscale/tailscale/issues).

## Contributing

PRs welcome! But please file bugs. Commit messages should [reference
bugs](https://docs.github.com/en/github/writing-on-github/autolinked-references-and-urls).

We require [Developer Certificate of
Origin](https://en.wikipedia.org/wiki/Developer_Certificate_of_Origin)
`Signed-off-by` lines in commits.

See [commit-messages.md](docs/commit-messages.md) (or skim `git log`) for our commit message style.

## About Us

[Tailscale](https://tailscale.com/) is primarily developed by the
people at https://github.com/orgs/tailscale/people. For other contributors,
see:

* https://github.com/tailscale/tailscale/graphs/contributors
* https://github.com/tailscale/tailscale-android/graphs/contributors

## Legal

WireGuard is a registered trademark of Jason A. Donenfeld.

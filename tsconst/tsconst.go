// Copyright (c) Tailscale Inc & contributors
// SPDX-License-Identifier: BSD-3-Clause

// Package tsconst exports some constants used elsewhere in the
// codebase.
package tsconst

// WintunInterfaceDesc is the description attached to Tailscale
// interfaces on Windows. This is set by the WinTun driver.
const WintunInterfaceDesc = "Tailscale Tunnel"
const WintunInterfaceDesc0_14 = "Wintun Userspace Tunnel"

// WintunInterfaceGUID is the GUID of the Nexus Tailscale interface on Windows.
// Use a fork-specific GUID so it never collides with an official Tailscale or
// stale Wintun adapter.
const WintunInterfaceGUID = "{c3d4e5f6-a7b8-4c9d-8e0f-1a2b3c4d5e6f}"

// TailnetLockNotTrustedMsg is the error message used by tailnet lock
// and sniffed (via substring) out of an error sent over the network.
const TailnetLockNotTrustedMsg = "this node is not trusted by Tailnet Lock"

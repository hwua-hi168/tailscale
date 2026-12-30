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
const WintunInterfaceGUID = "{a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d}"

// TailnetLockNotTrustedMsg is the error message used by tailnet lock
// and sniffed (via substring) out of an error sent over the network.
const TailnetLockNotTrustedMsg = "this node is not trusted by Tailnet Lock"

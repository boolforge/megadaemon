//! The channels of the native SSH recovery server.
//!
//! Three channels, each one switchable on its own, each one with its own
//! posture:
//!
//! | channel    | default | knob                   | it needs                        |
//! |------------|---------|------------------------|---------------------------------|
//! | loopback   | ON      | (none)                 | nothing (the local emergency path) |
//! | lan        | OFF     | MEGADAEMON_SSH_LAN=1   | the IPv4 of the device            |
//! | tunnel     | OFF     | MEGADAEMON_SSH_TUNNEL=1| a one-time token AND a TCP tunnel |
//!
//! THE MEASURED CONSTRAINT OF THE TUNNEL
//! ------------------------------------
//! The public URL of the phone is a cloudflared QUICK tunnel
//! (`https://<algo>.trycloudflare.com`, measured in `state/channel.json`). A quick
//! tunnel proxies HTTP and HTTPS and it CANNOT carry a raw TCP stream, so it
//! CANNOT carry SSH. There is no flag, no header and no trick that turns a
//! quick tunnel into an SSH transport.
//!
//! SSH over a tunnel needs a NAMED tunnel with a TCP route:
//!
//! ```text
//! cloudflared tunnel create megadaemon-recovery
//! cloudflared tunnel route tcp megadaemon-recovery --hostname ssh.example.com
//! # in ~/.cloudflared/config.yml: an ingress rule with a service ssh://localhost:2222
//! # on the device: the named tunnel runs as a service with credentials-file
//! ```
//!
//! Until that exists, this module REFUSES to enable the tunnel channel and it
//! says why. It never pretends that a quick tunnel is an SSH transport: a
//! recovery path that cannot work is worse than no recovery path, because the
//! operator believes it is covered.

use crate::sshd_policy::{RecoveryToken, SshPolicy, RECOVERY_TOKEN_FILE};
use serde_json::{json, Value};
use std::net::Ipv4Addr;
use std::path::Path;

/// The name of the file that describes the TCP-capable tunnel.
pub const TUNNEL_DESCRIPTOR_FILE: &str = "ssh-tunnel.json";
/// The name of the file with the state of the public channel.
pub const CHANNEL_STATE_FILE: &str = "channel.json";
/// The environment variable that pins the IPv4 of the LAN channel.
pub const ENV_LAN_IP: &str = "MEGADAEMON_SSH_LAN_IP";
/// The local port of the tunnel channel when the descriptor does not say one.
pub const TUNNEL_DEFAULT_LOCAL_PORT: u16 = 2223;
/// The address that must never be bound unless the LAN channel is on.
pub const WILDCARD: &str = "0.0.0.0";
/// The address of the loopback channel.
pub const LOOPBACK: &str = "127.0.0.1";

/// The kinds of tunnel that CAN carry a raw TCP stream (and so, SSH).
pub const TCP_CAPABLE_KINDS: &[&str] = &["cloudflared-named-tcp", "wireguard", "direct-tcp"];

/// The kinds of tunnel that CANNOT carry a raw TCP stream.
pub const HTTP_ONLY_KINDS: &[&str] = &["quick", "cloudflared-quick", "http-only"];

/// A channel of the SSH server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// 127.0.0.1: the local emergency path (the one-liner and the daemon).
    Loopback,
    /// The IPv4 of the device: the path from the local network.
    Lan,
    /// The path from the outside, through a tunnel with a TCP route.
    Tunnel,
}

impl Channel {
    /// The name of the channel (as it is written in the audit).
    pub fn name(&self) -> &'static str {
        match self {
            Channel::Loopback => "loopback",
            Channel::Lan => "lan",
            Channel::Tunnel => "tunnel",
        }
    }
}

/// The plan of a channel: where it binds and whether it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelPlan {
    /// The channel.
    pub channel: Channel,
    /// The address to bind.
    pub bind: String,
    /// The port to bind.
    pub port: u16,
    /// Whether the channel is on.
    pub enabled: bool,
    /// Why the channel is off (empty when it is on).
    pub reason: String,
}

/// The description of the tunnel that carries the SSH traffic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelDescriptor {
    /// The kind of the tunnel (see `TCP_CAPABLE_KINDS`).
    pub kind: String,
    /// The public endpoint of the tunnel.
    pub endpoint: String,
    /// The local port where the SSH server listens for the tunnel.
    pub local_port: u16,
    /// When the tunnel expires (seconds since the epoch, 0 when it does not).
    pub expires_ts: u64,
}

/// What the tunnel of the device can do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelCapability {
    /// The tunnel can carry a raw TCP stream.
    Capable {
        /// The public endpoint.
        endpoint: String,
        /// The local port of the SSH server for this tunnel.
        local_port: u16,
    },
    /// The tunnel cannot carry a raw TCP stream, with the reason.
    NotCapable {
        /// Why the tunnel channel cannot be enabled.
        reason: String,
    },
}

/// The reason that the tunnel of the device cannot carry SSH (measured).
pub const QUICK_TUNNEL_REASON: &str = "the public URL of the phone is a cloudflared QUICK tunnel (HTTP only) and a quick tunnel cannot carry a raw TCP stream, so it cannot carry SSH: a NAMED tunnel with a TCP route is required (cloudflared tunnel create, a service ssh://localhost:2222 in the ingress and cloudflared tunnel route tcp), and the device must describe it in state/ssh-tunnel.json";

/// The reason that the tunnel of the device cannot be used (no descriptor).
pub const NO_TUNNEL_REASON: &str =
    "no tunnel with a TCP route is described in state/ssh-tunnel.json";

/// Reads the descriptor of the tunnel (if it exists).
pub fn read_descriptor(state_dir: &Path) -> Option<TunnelDescriptor> {
    let path = state_dir.join(TUNNEL_DESCRIPTOR_FILE);
    let text = std::fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let kind = value.get("kind").and_then(|k| k.as_str())?.to_string();
    let endpoint = value
        .get("endpoint")
        .and_then(|e| e.as_str())
        .unwrap_or("")
        .to_string();
    let local_port = value
        .get("local_port")
        .and_then(|p| p.as_u64())
        .map(|p| p as u16)
        .unwrap_or(TUNNEL_DEFAULT_LOCAL_PORT);
    let expires_ts = value
        .get("expires_ts")
        .and_then(|e| e.as_u64())
        .unwrap_or(0);
    Some(TunnelDescriptor {
        kind,
        endpoint,
        local_port,
        expires_ts,
    })
}

/// The public URL of the quick tunnel of the device (if it has one).
pub fn quick_tunnel_url(state_dir: &Path) -> Option<String> {
    let path = state_dir.join(CHANNEL_STATE_FILE);
    let text = std::fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let url = value.get("quick").and_then(|q| q.as_str())?;
    if url.trim().is_empty() {
        return None;
    }
    Some(url.trim().to_string())
}

/// What the tunnel of the device can do (and why it cannot when it cannot).
pub fn tunnel_capability(state_dir: &Path, now: u64) -> TunnelCapability {
    match read_descriptor(state_dir) {
        Some(descriptor) => {
            if HTTP_ONLY_KINDS.contains(&descriptor.kind.as_str()) {
                return TunnelCapability::NotCapable {
                    reason: format!(
                        "{} (the descriptor declares a {} tunnel)",
                        QUICK_TUNNEL_REASON, descriptor.kind
                    ),
                };
            }
            if !TCP_CAPABLE_KINDS.contains(&descriptor.kind.as_str()) {
                return TunnelCapability::NotCapable {
                    reason: format!(
                        "the tunnel kind {} is not one of the kinds that carry a TCP stream ({})",
                        descriptor.kind,
                        TCP_CAPABLE_KINDS.join(", ")
                    ),
                };
            }
            if descriptor.expires_ts > 0 && descriptor.expires_ts <= now {
                return TunnelCapability::NotCapable {
                    reason: "the tunnel that carries the SSH traffic has expired".to_string(),
                };
            }
            if descriptor.endpoint.trim().is_empty() {
                return TunnelCapability::NotCapable {
                    reason: "the tunnel descriptor has no endpoint".to_string(),
                };
            }
            TunnelCapability::Capable {
                endpoint: descriptor.endpoint,
                local_port: descriptor.local_port,
            }
        }
        None => {
            if quick_tunnel_url(state_dir).is_some() {
                TunnelCapability::NotCapable {
                    reason: QUICK_TUNNEL_REASON.to_string(),
                }
            } else {
                TunnelCapability::NotCapable {
                    reason: NO_TUNNEL_REASON.to_string(),
                }
            }
        }
    }
}

/// The IPv4 of the device (the one that leaves to the internet).
///
/// The address is resolved with the route table (a UDP socket that connects
/// without sending a single packet) and it can be pinned with the environment
/// variable `MEGADAEMON_SSH_LAN_IP`.
pub fn device_ipv4() -> Option<Ipv4Addr> {
    device_ipv4_with(|key| std::env::var(key).ok())
}

/// The IPv4 of the device, with the lookup of the environment injected.
pub fn device_ipv4_with<F>(lookup: F) -> Option<Ipv4Addr>
where
    F: Fn(&str) -> Option<String>,
{
    if let Some(value) = lookup(ENV_LAN_IP) {
        let value = value.trim();
        if let Ok(ip) = value.parse::<Ipv4Addr>() {
            return Some(ip);
        }
        return None;
    }
    primary_ipv4()
}

/// The IPv4 that the operating system would use to reach the internet.
fn primary_ipv4() -> Option<Ipv4Addr> {
    // A UDP "connect" does NOT send a packet: it only asks the kernel which
    // route and which source address it would use.
    let socket = std::net::UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let address = socket.local_addr().ok()?;
    match address.ip() {
        std::net::IpAddr::V4(v4) => Some(v4),
        std::net::IpAddr::V6(_) => None,
    }
}

/// May this address be bound?
///
/// The wildcard (`0.0.0.0`) is refused unless the LAN channel is
/// explicitly enabled: a server that grants root does not listen on every
/// interface by accident.
pub fn bind_is_allowed(bind: &str, lan_enabled: bool) -> bool {
    if bind == WILDCARD {
        return lan_enabled;
    }
    if bind.is_empty() {
        return false;
    }
    true
}

/// The plan of the three channels.
pub fn plan(
    policy: &SshPolicy,
    state_dir: &Path,
    device_ip: Option<Ipv4Addr>,
    now: u64,
) -> Vec<ChannelPlan> {
    let mut plans: Vec<ChannelPlan> = Vec::new();

    // The loopback channel: the local emergency path.
    plans.push(ChannelPlan {
        channel: Channel::Loopback,
        bind: LOOPBACK.to_string(),
        port: policy.port,
        enabled: policy.enabled,
        reason: if policy.enabled {
            String::new()
        } else {
            "the kill switch is on (MEGADAEMON_SSH=0)".to_string()
        },
    });

    // The LAN channel: the path from the local network.
    let lan_reason = if !policy.enabled {
        "the kill switch is on (MEGADAEMON_SSH=0)".to_string()
    } else if !policy.lan {
        "the LAN channel is off (it needs MEGADAEMON_SSH_LAN=1)".to_string()
    } else {
        match device_ip {
            Some(_) => String::new(),
            None => {
                "the IPv4 of the device could not be resolved (it can be pinned with                  MEGADAEMON_SSH_LAN_IP)"
                    .to_string()
            }
        }
    };
    let lan_enabled = lan_reason.is_empty();
    plans.push(ChannelPlan {
        channel: Channel::Lan,
        bind: device_ip.map(|ip| ip.to_string()).unwrap_or_default(),
        port: policy.port,
        enabled: lan_enabled,
        reason: lan_reason,
    });

    // The tunnel channel: the path from the outside.
    let tunnel_reason = if !policy.enabled {
        "the kill switch is on (MEGADAEMON_SSH=0)".to_string()
    } else if !policy.tunnel {
        "the tunnel channel is off (it needs MEGADAEMON_SSH_TUNNEL=1)".to_string()
    } else {
        let capability = tunnel_capability(state_dir, now);
        match capability {
            TunnelCapability::NotCapable { reason } => reason,
            TunnelCapability::Capable {
                endpoint,
                local_port,
            } => {
                let token = state_dir.join(RECOVERY_TOKEN_FILE);
                match RecoveryToken::load(&token) {
                    Err(reason) => format!(
                        "the one-time recovery token of the tunnel is not usable ({})",
                        reason
                    ),
                    Ok(token) => {
                        if token.is_expired(now) {
                            "the one-time recovery token of the tunnel has expired".to_string()
                        } else if local_port == policy.port {
                            format!(
                                "the local port of the tunnel ({}) collides with the loopback                                  channel",
                                local_port
                            )
                        } else {
                            let _ = endpoint;
                            String::new()
                        }
                    }
                }
            }
        }
    };
    let tunnel_enabled = tunnel_reason.is_empty();
    let tunnel_port = match tunnel_capability(state_dir, now) {
        TunnelCapability::Capable { local_port, .. } => local_port,
        TunnelCapability::NotCapable { .. } => TUNNEL_DEFAULT_LOCAL_PORT,
    };
    plans.push(ChannelPlan {
        channel: Channel::Tunnel,
        bind: LOOPBACK.to_string(),
        port: tunnel_port,
        enabled: tunnel_enabled,
        reason: tunnel_reason,
    });

    plans
}

/// The status of the channels (for the report of the daemon).
pub fn status(
    policy: &SshPolicy,
    state_dir: &Path,
    device_ip: Option<Ipv4Addr>,
    now: u64,
) -> Value {
    let plans = plan(policy, state_dir, device_ip, now);
    let items: Vec<Value> = plans
        .iter()
        .map(|p| {
            json!({
                "channel": p.channel.name(),
                "bind": p.bind,
                "port": p.port,
                "enabled": p.enabled,
                "reason": p.reason,
            })
        })
        .collect();
    json!({
        "ok": true,
        "channels": items,
        "quick_tunnel": quick_tunnel_url(state_dir),
        "tunnel_capable": matches!(tunnel_capability(state_dir, now), TunnelCapability::Capable { .. }),
    })
}

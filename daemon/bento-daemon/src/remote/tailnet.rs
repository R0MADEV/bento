//! The Mac on the tailnet: its Tailscale address, to listen on, and its
//! MagicDNS name, to link it by.

/// `Command::new("tailscale")` relies on PATH, but a GUI-launched macOS app
/// (Finder/Launchpad/Dock) gets launchd's minimal PATH — `/usr/bin:/bin:/usr/sbin:/sbin` —
/// which doesn't include where the CLI actually lives, so the plain name is
/// never found there. Check the well-known install locations directly first.
fn tailscale_binary() -> std::path::PathBuf {
    for candidate in ["/usr/local/bin/tailscale", "/opt/homebrew/bin/tailscale"] {
        if std::path::Path::new(candidate).exists() {
            return candidate.into();
        }
    }
    "tailscale".into()
}

fn tailscale_ip() -> Option<String> {
    let output = std::process::Command::new(tailscale_binary())
        .args(["ip", "-4"])
        .output()
        .ok()?;
    let ip = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if output.status.success() && !ip.is_empty() { Some(ip) } else { None }
}

/// The Mac's place on the tailnet.
pub(super) struct Tailnet {
    pub(super) ip: String,
    pub(super) name: Option<String>,
}

/// Where the Mac is on the tailnet, or None when Tailscale is not running.
pub(super) fn current() -> Option<Tailnet> {
    let ip = tailscale_ip()?;
    let status = std::process::Command::new(tailscale_binary()).args(["status", "--self", "--json"]).output().ok();
    let name = status.and_then(|output| magicdns_name(&String::from_utf8_lossy(&output.stdout)));
    Some(Tailnet { ip, name })
}

/// The MagicDNS name in `tailscale status --json`, without the final dot DNS
/// names carry; None when MagicDNS gives the Mac none or the tailnet has it
/// off (the name is reported anyway, but nobody resolves it).
fn magicdns_name(status: &str) -> Option<String> {
    let status: serde_json::Value = serde_json::from_str(status).ok()?;
    let is_magicdns_on = status["CurrentTailnet"]["MagicDNSEnabled"].as_bool() == Some(true);
    if !is_magicdns_on {
        return None;
    }
    let name = status["Self"]["DNSName"].as_str()?.trim_end_matches('.');
    (!name.is_empty()).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_magicdns_name_is_read_from_tailscale_status_without_its_final_dot() {
        let status = r#"{"CurrentTailnet":{"MagicDNSEnabled":true},"Self":{"DNSName":"mac.tail1234.ts.net.","TailscaleIPs":["100.64.0.1"]}}"#;
        assert_eq!(magicdns_name(status), Some("mac.tail1234.ts.net".into()));
        assert_eq!(magicdns_name(r#"{"CurrentTailnet":{"MagicDNSEnabled":true},"Self":{"DNSName":""}}"#), None);
        assert_eq!(magicdns_name("not json"), None);
    }

    /// Tailscale names the Mac even when the tailnet has MagicDNS off, and then
    /// nobody resolves that name: the link must keep the 100.x address.
    #[test]
    fn without_magicdns_the_name_is_not_used() {
        let off = r#"{"CurrentTailnet":{"MagicDNSEnabled":false},"Self":{"DNSName":"mac.tail1234.ts.net."}}"#;
        assert_eq!(magicdns_name(off), None);
        assert_eq!(magicdns_name(r#"{"Self":{"DNSName":"mac.tail1234.ts.net."}}"#), None, "unknown counts as off");
    }
}

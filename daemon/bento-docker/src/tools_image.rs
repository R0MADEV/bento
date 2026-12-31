//! Bento's own helper image (Alpine with iptables, socat and nginx), used by the
//! address redirect and the gateway of every worktree. Built once, by Bento,
//! with a Docker config of its own: the user's may name a credential store
//! (`"credsStore": "desktop"`) whose helper reads another app's data — on macOS
//! that asks the user for permission, and while it waits the build hangs.
//! Alpine is public, so no credentials are needed.

use std::time::{Duration, Instant};

use crate::{docker_bin, docker_output};

pub const TOOLS_IMAGE: &str = "bento-tools:2";
// A build stuck on anything (a registry, a prompt) gives up instead of
// hanging whoever asked for the image.
const BUILD_LIMIT: Duration = Duration::from_secs(300);

pub fn dockerfile() -> String {
    "FROM alpine:3.20\nRUN apk add --no-cache iptables socat nginx\n".to_string()
}

/// Bento's Docker config: no credential store, the user's CLI plugins (buildx)
/// still found.
pub fn isolated_config(home: &str) -> String {
    format!("{{\n  \"cliPluginsExtraDirs\": [\"{home}/.docker/cli-plugins\"]\n}}\n")
}

/// Bento's own docker config, apart from the user's.
const DOCKER_CONFIG: &str = "docker-config";

/// The image exists, built now if it did not.
pub fn ensure() -> bool {
    if docker_output(&["image", "inspect", TOOLS_IMAGE]).is_some() {
        return true;
    }
    let (Some(home), Some(bento)) = (bento_core::home_dir(), bento_core::bento_home()) else {
        return false;
    };
    let home = home.to_string_lossy().into_owned();
    let config_dir = bento.join(DOCKER_CONFIG);
    if std::fs::create_dir_all(&config_dir).is_err() {
        return false;
    }
    if std::fs::write(config_dir.join("config.json"), isolated_config(&home)).is_err() {
        return false;
    }
    build(&config_dir)
}

fn build(config_dir: &std::path::Path) -> bool {
    let Some(bin) = docker_bin() else {
        return false;
    };
    let child = std::process::Command::new(bin)
        .env("DOCKER_CONFIG", config_dir)
        .args(["build", "-t", TOOLS_IMAGE, "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(dockerfile().as_bytes());
    }
    let started = Instant::now();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return status.success();
        }
        if started.elapsed() > BUILD_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bentos_docker_config_has_no_credential_store_but_finds_the_users_plugins() {
        let config = isolated_config("/Users/me");
        assert!(!config.contains("credsStore"));
        assert!(!config.contains("credHelpers"));
        assert!(config.contains("\"cliPluginsExtraDirs\": [\"/Users/me/.docker/cli-plugins\"]"));
    }

    #[test]
    fn the_dockerfile_installs_the_redirect_and_gateway_tools() {
        assert_eq!(dockerfile(), "FROM alpine:3.20\nRUN apk add --no-cache iptables socat nginx\n");
    }
}

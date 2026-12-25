//! Starting the daemon and registering it as a session service, which is the
//! only thing that really differs between macOS, Linux and Windows.

use crate::addr;
use crate::i18n::{t, tf};

pub(crate) async fn daemon_start() -> std::io::Result<()> {
    use bento_core::daemon_process::{ensure_running, Running};
    let bin = daemon_binary()
        .ok_or_else(|| io_err(t("no se encuentra el binario bento-daemon junto a bento")))?;
    // Reused only when it is current and speaks this build's protocol, as the
    // app decides (`bento_core::daemon_process::ensure_running`).
    let spawn = || { let _ = bento_core::daemon_process::spawn_detached(std::process::Command::new(&bin)); };
    match ensure_running(&addr(), Some(&bin), spawn).await {
        Running::Reused => println!("{}", tf("bento-daemon ya está en marcha en {addr}", &[("addr", &addr())])),
        Running::Started => println!("{}", tf("bento-daemon arrancado en {addr}", &[("addr", &addr())])),
        Running::Upgraded => println!("{}", tf("bento-daemon actualizado en {addr} sin cerrar los terminales", &[("addr", &addr())])),
        Running::NotAnswering => eprintln!("{}", tf("bento-daemon lanzado pero aún no responde — mira {log}", &[("log", &bento_core::daemon_process::LOG_PATH)])),
    }
    Ok(())
}

/// Stops the daemon and starts it again, which is what you need every time you
/// rebuild and want the new one even though the old one still works.
pub(crate) async fn daemon_restart() -> std::io::Result<()> {
    bento_core::daemon_process::stop(&addr(), None).await;
    daemon_start().await
}

// ── Auto-start registration ───────────────────────────────────────────────────

#[cfg(target_os = "macos")]
pub(crate) fn daemon_install() -> std::io::Result<()> {
    let bin = daemon_binary()
        .ok_or_else(|| io_err(t("no se encuentra el binario bento-daemon junto a bento")))?;
    let home = home_dir()?;
    let agents_dir = home.join("Library/LaunchAgents");
    std::fs::create_dir_all(&agents_dir)?;
    let plist_path = agents_dir.join("dev.bento.daemon.plist");
    std::fs::write(&plist_path, macos_plist(bin.to_str().unwrap()))?;
    let ok = std::process::Command::new("launchctl")
        .args(["load", "-w", plist_path.to_str().unwrap()])
        .status()?
        .success();
    if ok {
        println!("{}", t("bento-daemon instalado — arranca al iniciar sesión"));
        println!("  plist:  {}", plist_path.display());
        println!("{}", tf("  binario: {path}", &[("path", &bin.display())]));
        println!("  log:    /tmp/bento-daemon.log");
    } else {
        eprintln!("{}", t("launchctl load falló — el plist está escrito pero puede que el daemon no se haya cargado"));
        eprintln!("{}", tf("  prueba: launchctl load -w {plist}", &[("plist", &plist_path.display())]));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn daemon_uninstall() -> std::io::Result<()> {
    let home = home_dir()?;
    let plist_path = home.join("Library/LaunchAgents/dev.bento.daemon.plist");
    if !plist_path.exists() {
        println!("{}", t("bento-daemon no está instalado (no hay plist)"));
        return Ok(());
    }
    let _ = std::process::Command::new("launchctl")
        .args(["unload", "-w", plist_path.to_str().unwrap()])
        .status();
    std::fs::remove_file(&plist_path)?;
    println!("{}", t("bento-daemon desinstalado — ya no arranca al iniciar sesión"));
    Ok(())
}

#[cfg(target_os = "linux")]
pub(crate) fn daemon_install() -> std::io::Result<()> {
    let bin = daemon_binary()
        .ok_or_else(|| io_err(t("no se encuentra el binario bento-daemon junto a bento")))?;
    let home = home_dir()?;
    let service_dir = home.join(".config/systemd/user");
    std::fs::create_dir_all(&service_dir)?;
    let service_path = service_dir.join("bento-daemon.service");
    std::fs::write(&service_path, linux_service(bin.to_str().unwrap()))?;
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .status();
    let ok = std::process::Command::new("systemctl")
        .args(["--user", "enable", "--now", "bento-daemon"])
        .status()?
        .success();
    if ok {
        println!("{}", t("bento-daemon instalado — arranca al iniciar sesión (systemd de usuario)"));
        println!("{}", tf("  servicio: {path}", &[("path", &service_path.display())]));
    } else {
        eprintln!("{}", t("systemctl enable falló — el servicio está escrito pero puede que el daemon no haya arrancado"));
        eprintln!("{}", t("  prueba: systemctl --user enable --now bento-daemon"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(crate) fn daemon_uninstall() -> std::io::Result<()> {
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "disable", "--now", "bento-daemon"])
        .status();
    let home = home_dir()?;
    let service_path = home.join(".config/systemd/user/bento-daemon.service");
    if service_path.exists() {
        std::fs::remove_file(&service_path)?;
    }
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .status();
    println!("{}", t("bento-daemon desinstalado"));
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn daemon_install() -> std::io::Result<()> {
    Err(io_err(t("el arranque automático no está soportado en este sistema — arranca el daemon a mano con: bento daemon start")))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn daemon_uninstall() -> std::io::Result<()> {
    Err(io_err(t("el arranque automático no está soportado en este sistema")))
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// The daemon's binary, found as every client finds it (`bento_core::daemon_process::binary`).
fn daemon_binary() -> Option<std::path::PathBuf> {
    bento_core::daemon_process::binary()
}

fn home_dir() -> std::io::Result<std::path::PathBuf> {
    std::env::var("HOME")
        .map(std::path::PathBuf::from)
        .map_err(|_| io_err(t("HOME no está definido")))
}

fn io_err(msg: &str) -> std::io::Error {
    std::io::Error::other(msg)
}

#[cfg(target_os = "macos")]
fn macos_plist(bin: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>dev.bento.daemon</string>
    <key>ProgramArguments</key>
    <array>
        <string>{bin}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>StandardOutPath</key>
    <string>/tmp/bento-daemon.log</string>
    <key>StandardErrorPath</key>
    <string>/tmp/bento-daemon.log</string>
</dict>
</plist>
"#
    )
}

#[cfg(target_os = "linux")]
fn linux_service(bin: &str) -> String {
    format!(
        "[Unit]\nDescription=Bento Daemon\n\n[Service]\nExecStart={bin}\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n"
    )
}

// ── Agent commands ────────────────────────────────────────────────────────────

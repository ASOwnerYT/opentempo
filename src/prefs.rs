//! Persistent cross-platform application preferences and OS login autostart.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPreferences {
    pub developer_mode: bool,
    pub autostart_on_login: bool,
    pub minimize_to_tray: bool,
    pub connect_usb_on_startup: bool,
    pub connect_bluetooth_on_startup: bool,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            developer_mode: false,
            autostart_on_login: false,
            minimize_to_tray: false,
            connect_usb_on_startup: true,
            connect_bluetooth_on_startup: false,
        }
    }
}

fn config_file_path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("OpenTempo")
                .join("preferences.json"),
        )
    }
    #[cfg(target_os = "windows")]
    {
        let appdata = std::env::var_os("APPDATA")?;
        Some(PathBuf::from(appdata).join("OpenTempo").join("preferences.json"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return Some(PathBuf::from(xdg).join("opentempo").join("preferences.json"));
        }
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".config")
                .join("opentempo")
                .join("preferences.json"),
        )
    }
}

impl AppPreferences {
    pub fn load() -> Self {
        let Some(path) = config_file_path() else {
            return Self::default();
        };
        let Ok(contents) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&contents).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = config_file_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}

/// Enable or disable OS login autostart for OpenTempo on macOS, Windows, and Linux.
pub fn apply_autostart(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Could not locate executable: {e}"))?;
    let exe_str = exe.to_string_lossy().to_string();

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").map_err(|_| "HOME not set".to_string())?;
        let agents_dir = PathBuf::from(home).join("Library").join("LaunchAgents");
        let plist_path = agents_dir.join("org.opentempo.app.plist");
        if enabled {
            fs::create_dir_all(&agents_dir).map_err(|e| format!("LaunchAgents error: {e}"))?;
            let escaped = exe_str
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let plist = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>org.opentempo.app</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
            );
            fs::write(&plist_path, plist).map_err(|e| format!("Failed to write LaunchAgent: {e}"))?;
        } else if plist_path.exists() {
            fs::remove_file(&plist_path)
                .map_err(|e| format!("Failed to remove LaunchAgent: {e}"))?;
        }
        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        use std::process::Command;
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let status = if enabled {
            Command::new("reg")
                .args(["add", key, "/v", "OpenTempo", "/t", "REG_SZ", "/d", &format!("\"{exe_str}\""), "/f"])
                .status()
        } else {
            Command::new("reg")
                .args(["delete", key, "/v", "OpenTempo", "/f"])
                .status()
        };
        match status {
            Ok(s) if s.success() || !enabled => Ok(()),
            Ok(s) => Err(format!("Registry update failed ({s})")),
            Err(e) => Err(format!("Registry error: {e}")),
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = std::env::var("HOME").map_err(|_| "HOME not set".to_string())?;
        let dir = PathBuf::from(home).join(".config").join("autostart");
        let desktop_path = dir.join("opentempo.desktop");
        if enabled {
            fs::create_dir_all(&dir).map_err(|e| format!("Autostart dir error: {e}"))?;
            let content = format!(
                "[Desktop Entry]\nType=Application\nName=OpenTempo\nExec=\"{exe_str}\"\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
            );
            fs::write(&desktop_path, content)
                .map_err(|e| format!("Failed to write autostart file: {e}"))?;
        } else if desktop_path.exists() {
            fs::remove_file(&desktop_path)
                .map_err(|e| format!("Failed to remove autostart file: {e}"))?;
        }
        Ok(())
    }
}

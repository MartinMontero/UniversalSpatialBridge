//! Why a phone might not reach this computer, as far as the computer can tell.
//!
//! On Windows the first listen raises the "Windows Security" firewall prompt. If it is
//! dismissed, Windows quietly adds a rule that blocks the app, and every pairing attempt
//! from the phone then times out with no hint why. This module spots that and can fix it
//! with one administrator prompt. It also reports when the network is marked Public,
//! because hotel, hostel, cafe and guest Wi-Fi usually stop devices reaching each other
//! no matter what the computer allows.
//!
//! Everything goes through PowerShell's built-in NetSecurity cmdlets, so there is no new
//! dependency. Reading needs no administrator rights; changing a rule asks Windows for
//! them (a UAC prompt the user can decline).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NetworkCheck {
    /// Name Windows gives the current network, such as the Wi-Fi name.
    pub network: String,
    /// "Public", "Private" or "DomainAuthenticated".
    pub category: String,
    /// True when Windows Firewall will drop the phone's connections on this network.
    pub firewall_blocked: bool,
}

#[cfg(target_os = "windows")]
mod imp {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    use super::NetworkCheck;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn exe_path() -> Result<String, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Ok(exe.to_string_lossy().into_owned())
    }

    /// Quote for a single-quoted PowerShell string.
    fn ps_quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "''"))
    }

    /// `-EncodedCommand` takes base64 of UTF-16LE: no quoting problems with paths.
    fn encode_command(script: &str) -> String {
        let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
        super::base64(&bytes)
    }

    fn powershell(script: &str) -> Result<String, String> {
        let out = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
            ])
            .arg(encode_command(script))
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("could not run PowerShell: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// Inbound rules for this exe that apply to the current network's profile.
    fn rules_script(exe: &str) -> String {
        format!(
            r#"
$ErrorActionPreference = 'Stop'
$exe = {exe}
$p = Get-NetConnectionProfile | Where-Object {{ "$($_.IPv4Connectivity)" -ne 'Disconnected' }} | Select-Object -First 1
if (-not $p) {{ $p = Get-NetConnectionProfile | Select-Object -First 1 }}
$cat = "$($p.NetworkCategory)"
$fwProfile = if ($cat -eq 'DomainAuthenticated') {{ 'Domain' }} else {{ $cat }}
$rules = @(Get-NetFirewallApplicationFilter | Where-Object {{ $_.Program -eq $exe }} | Get-NetFirewallRule |
  Where-Object {{ "$($_.Enabled)" -eq 'True' -and "$($_.Direction)" -eq 'Inbound' -and
    ("$($_.Profile)" -eq 'Any' -or "$($_.Profile)" -match $fwProfile) }})
"#
        )
    }

    pub fn check() -> Result<NetworkCheck, String> {
        let exe = exe_path()?;
        let script = rules_script(&ps_quote(&exe))
            + r#"
$blocked = (@($rules | Where-Object { "$($_.Action)" -eq 'Block' }).Count -gt 0) -or
           (@($rules | Where-Object { "$($_.Action)" -eq 'Allow' }).Count -eq 0)
@{ network = "$($p.Name)"; category = $cat; firewall_blocked = [bool]$blocked } | ConvertTo-Json -Compress
"#;
        let json = powershell(&script)?;
        serde_json::from_str(&json).map_err(|e| format!("unexpected answer from PowerShell: {e}: {json}"))
    }

    /// Turns off rules that block this app on the current network and adds one that
    /// allows it, TCP only, for this exe and this network profile only. Windows shows
    /// an administrator prompt; declining it returns an error and changes nothing.
    pub fn allow() -> Result<(), String> {
        let exe = exe_path()?;
        let inner = rules_script(&ps_quote(&exe))
            + r#"
$rules | Where-Object { "$($_.Action)" -eq 'Block' } | Disable-NetFirewallRule
if (@($rules | Where-Object { "$($_.Action)" -eq 'Allow' }).Count -eq 0) {
  New-NetFirewallRule -DisplayName "UniversalSpatialBridge ($fwProfile)" -Description 'Lets paired phones reach the UniversalSpatialBridge desktop app.' `
    -Direction Inbound -Action Allow -Program $exe -Protocol TCP -Profile $fwProfile | Out-Null
}
"#;
        let outer = format!(
            "$p = Start-Process -FilePath powershell.exe -Verb RunAs -Wait -PassThru -WindowStyle Hidden \
             -ArgumentList '-NoProfile','-NonInteractive','-ExecutionPolicy','Bypass','-EncodedCommand','{}'; exit $p.ExitCode",
            encode_command(&inner)
        );
        powershell(&outer).map(|_| ()).map_err(|e| {
            if e.contains("canceled by the user") || e.contains("cancelled by the user") {
                "Windows did not get administrator permission, so nothing changed.".to_string()
            } else {
                format!("Could not change the firewall: {e}")
            }
        })
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::NetworkCheck;

    pub fn check() -> Result<NetworkCheck, String> {
        Err("network check is Windows-only".into())
    }

    pub fn allow() -> Result<(), String> {
        Err("firewall changes are Windows-only".into())
    }
}

/// `None` where there is nothing to check (not Windows) or the check failed; a failed
/// check is logged and never stops pairing.
pub fn check() -> Option<NetworkCheck> {
    if !cfg!(target_os = "windows") {
        return None;
    }
    imp::check()
        .inspect_err(|e| tracing::warn!("network check failed: {e}"))
        .ok()
}

pub fn allow_through_firewall() -> Result<(), String> {
    imp::allow()
}

/// Standard base64 with padding.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        for (input, want) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(input.as_bytes()), want);
        }
    }

    #[test]
    fn check_parses_powershell_json() {
        let c: NetworkCheck = serde_json::from_str(
            r#"{"network":"HI Jericho Beach Secure","category":"Public","firewall_blocked":false}"#,
        )
        .unwrap();
        assert_eq!(c.category, "Public");
        assert!(!c.firewall_blocked);
    }
}

#[cfg(all(test, target_os = "windows"))]
mod live {
    #[test]
    #[ignore = "reads this machine's firewall"]
    fn live_check() {
        println!("{:?}", super::imp::check());
    }
}

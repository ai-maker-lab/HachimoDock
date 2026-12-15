//! Manual OS proxy for the fixed HTTPS community origin.
#[cfg(any(windows, target_os = "macos", test))]
fn endpoint(value: &str, scheme: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        return None;
    }
    let url = if value.contains("://") {
        value.to_owned()
    } else {
        format!("{scheme}://{value}")
    };
    let parsed = reqwest::Url::parse(&url).ok()?;
    (parsed.host().is_some()
        && parsed.port() != Some(0)
        && matches!(
            parsed.scheme(),
            "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h"
        ))
    .then_some(url)
}

#[cfg(any(windows, target_os = "macos", test))]
fn bypass(value: &str) -> String {
    fn cidr(item: &str) -> Option<String> {
        let mut addr = [0u8; 4];
        let mut parts = item.split('.');
        for i in 0..4 {
            let octet = parts.next()?;
            if octet == "*" {
                if i == 0 || !parts.enumerate().all(|(j, s)| i + j + 1 < 4 && s == "*") {
                    return None;
                }
                return Some(format!("{}/{}", std::net::Ipv4Addr::from(addr), 8 * i));
            }
            addr[i] = octet.parse().ok()?;
        }
        None
    }
    value
        .split([';', ','])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| {
            cidr(item).unwrap_or_else(|| item.strip_prefix("*.").unwrap_or(item).to_owned())
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(any(windows, test))]
fn windows_proxy(server: &str) -> Option<String> {
    let (mut https, mut all, mut socks) = (None, None, None);
    for entry in server.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        match entry.split_once('=') {
            Some((key, value)) if key.trim().eq_ignore_ascii_case("https") => https = Some(value),
            Some((key, value)) if key.trim().eq_ignore_ascii_case("socks") => socks = Some(value),
            Some((key, _)) if !key.contains("://") => (),
            _ => all = Some(entry),
        }
    }
    // The selector names the destination, not the transport to the proxy.
    if let Some(value) = https.or(all) {
        endpoint(value, "http")
    } else {
        endpoint(socks?, "socks5h")
    }
}

#[cfg(windows)]
pub(super) fn system_proxy() -> Option<(String, String)> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let settings = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    if settings.get_value::<u32, _>("ProxyEnable").ok()? == 0 {
        return None;
    }
    let url = windows_proxy(&settings.get_value::<String, _>("ProxyServer").ok()?)?;
    let exceptions = settings
        .get_value::<String, _>("ProxyOverride")
        .unwrap_or_default();
    Some((url, bypass(&exceptions)))
}

#[cfg(target_os = "macos")]
pub(super) fn system_proxy() -> Option<(String, String)> {
    use system_configuration::{
        core_foundation::{
            array::CFArray,
            base::{CFType, TCFType},
            number::CFNumber,
            string::CFString,
        },
        dynamic_store::SCDynamicStoreBuilder,
    };
    let settings = SCDynamicStoreBuilder::new("Hachimodock")
        .build()?
        .get_proxies()?;
    let number = |key: &str| {
        settings
            .find(&CFString::new(key))?
            .downcast::<CFNumber>()?
            .to_i32()
    };
    let (kind, scheme) = if number("HTTPSEnable") == Some(1) {
        ("HTTPS", "http")
    } else if number("SOCKSEnable") == Some(1) {
        ("SOCKS", "socks5h")
    } else {
        return None;
    };
    let host = settings
        .find(&CFString::new(&format!("{kind}Proxy")))?
        .downcast::<CFString>()?
        .to_string();
    let mut host = if let Ok(ip) = host.parse::<std::net::Ipv6Addr>() {
        format!("[{ip}]")
    } else {
        host
    };
    if let Some(port) = number(&format!("{kind}Port")) {
        let port = u16::try_from(port).ok()?;
        host.push_str(&format!(":{port}"));
    }
    let url = endpoint(&host, scheme)?;
    let mut exceptions = Vec::new();
    if let Some(items) = settings
        .find(&CFString::new("ExceptionsList"))
        .and_then(|v| v.downcast::<CFArray>())
    {
        for item in items.iter() {
            // SAFETY: SystemConfiguration returns a property-list array of CF objects.
            // Retain each borrowed value before checking its concrete type.
            let value = unsafe { CFType::wrap_under_get_rule(*item) };
            if let Some(entry) = value.downcast::<CFString>() {
                exceptions.push(entry.to_string());
            }
        }
    }
    Some((url, bypass(&exceptions.join(","))))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn system_proxy() -> Option<(String, String)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_protocol_is_not_proxy_transport() {
        for (setting, url) in [
            (
                "http=one:80; HTTPS = two:8080;socks=three:1080",
                "http://two:8080",
            ),
            ("https=https://two:8443", "https://two:8443"),
            (
                "http=http://one:80;socks=[::1]:1080",
                "socks5h://[::1]:1080",
            ),
            ("localhost:7890", "http://localhost:7890"),
        ] {
            assert_eq!(windows_proxy(setting).as_deref(), Some(url));
        }
        assert_eq!(windows_proxy("http=http://one:80"), None);
        assert_eq!(windows_proxy("https=bad:99999"), None);
    }

    #[test]
    fn bypass_keeps_cidr_and_converts_only_trailing_octets() {
        assert_eq!(
            bypass("*.example.org; 192.0.2.*;198.51.*.*;::1; 203.0.113.0/24;"),
            "example.org,192.0.2.0/24,198.51.0.0/16,::1,203.0.113.0/24"
        );
        assert_eq!(bypass("*,192.*.2.*,999.*"), "*,192.*.2.*,999.*");
    }
}

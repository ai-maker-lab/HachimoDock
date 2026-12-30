use super::*;

#[test]
fn official_quota_only_two_first_party_https_pages_can_project() {
    for site in [Site::Work, Site::Doubao] {
        let page = Url::parse(site.address()).unwrap();
        assert_eq!(Site::from_id(site.id()), Some(site));
        assert!(site.allowed(&page, true));
        assert!(site.allowed(&page, false));
        let other = if site == Site::Work {
            Site::Doubao
        } else {
            Site::Work
        };
        assert!(!other.allowed(&page, true));
        let mut login = page.join("/login").unwrap();
        assert!(site.allowed(&login, true));
        assert!(!site.allowed(&login, false));
        for altered in [
            page.as_str().replacen("https:", "http:", 1),
            page.as_str().replacen("https://", "https://user@", 1),
            page.as_str().replacen("https://", "https://user:pw@", 1),
            page.as_str()
                .replace(".com/", ".com.attacker.test/")
                .replace(".cn/", ".cn.attacker.test/"),
            "tauri://localhost/index.html".into(),
            "https://tauri.localhost/index.html".into(),
            "file:///tmp/login.html".into(),
            "data:text/html,hi".into(),
            "about:blank".into(),
        ] {
            let url = Url::parse(&altered).unwrap();
            assert!(!site.allowed(&url, true));
            assert!(!site.allowed(&url, false));
        }
        login.set_port(Some(8443)).unwrap();
        assert!(!site.allowed(&login, true));
    }
    assert!(Site::from_id("https://www.workbuddy.cn/").is_none());
}

#[test]
fn official_projection_does_not_use_private_browser_or_host_interfaces() {
    for forbidden in [
        "document.cookie",
        "localStorage",
        "sessionStorage",
        "indexedDB",
        "__TAURI",
        "postMessage",
        "XMLHttpRequest",
        "fetch =",
        "Authorization",
        "navigator.clipboard",
        "eval(",
    ] {
        assert!(!INSTALL.contains(forbidden), "{forbidden}")
    }
    assert!(INSTALL.contains("mode: 'same-origin'"));
    assert!(INSTALL.contains("redirect: 'error'"));
    assert!(INSTALL.contains("credentials: 'same-origin'"));
    assert!(INSTALL.contains("window === window.top"));
}

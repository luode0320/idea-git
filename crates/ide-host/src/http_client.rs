//! The one place the backend builds an HTTP client: TLS with the platform's
//! certificates, timeouts, and the proxy of System Settings › HTTP Proxy.
//!
//! Migrated from the removed `ide-http` crate; the settings sync and updater
//! still use this minimal HTTP support.

use ide_core::proxy_settings::{ProxyMode, ProxyRoute, ProxySettings};
use ide_core::{IdeError, IdeResult};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// `builder` routed as `proxy` says: direct, the system's proxy (reqwest's
/// default, plus the macOS PAC script when configured and no `*_PROXY` env var
/// is set), or the manual proxy except for the "No proxy for" hosts.
pub fn with_proxy(builder: reqwest::ClientBuilder, proxy: &ProxySettings) -> reqwest::ClientBuilder {
    match proxy.mode {
        #[cfg(target_os = "macos")]
        ProxyMode::Auto => crate::pac::with_system_pac(builder),
        #[cfg(not(target_os = "macos"))]
        ProxyMode::Auto => builder,
        ProxyMode::None => builder.no_proxy(),
        ProxyMode::Manual => {
            let proxy = proxy.clone();
            // A custom proxy also turns off the environment's.
            builder.proxy(reqwest::Proxy::custom(move |url| match proxy.route(url.host_str()) {
                ProxyRoute::Via(via) => Some(via),
                ProxyRoute::Direct | ProxyRoute::System => None,
            }))
        }
    }
}

/// A client for `proxy`.
pub(crate) fn build(proxy: &ProxySettings) -> IdeResult<reqwest::Client> {
    let fail = |e: String| IdeError::internal(format!("HTTP client: {e}"));
    with_proxy(base_builder()?, proxy).build().map_err(|e| fail(e.to_string()))
}

/// The backend's TLS configuration: ring with the operating system's trust store.
fn tls_config() -> IdeResult<rustls::ClientConfig> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let fail = |e: String| IdeError::internal(format!("TLS client: {e}"));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| fail(e.to_string()))?
        .with_platform_verifier()
        .map_err(|e| fail(e.to_string()))
        .map(|builder| builder.with_no_client_auth())
}

fn base_builder() -> IdeResult<reqwest::ClientBuilder> {
    let tls = tls_config()?;
    // `localhost` is tried on IPv4 first: local servers (Ollama, dev servers)
    // usually listen there, and on Windows a refused `::1` costs ~2 s before
    // the system resolver's order falls back. Ports come from the URL.
    let loopback = [
        std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0)),
        std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 0)),
    ];
    Ok(reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .redirect(reqwest::redirect::Policy::default())
        .resolve_to_addrs("localhost", &loopback)
        .connect_timeout(Duration::from_secs(30))
        .user_agent(concat!("OpenIDEA-HttpClient/", env!("CARGO_PKG_VERSION"))))
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) fn build_with_builder(
    f: impl FnOnce(reqwest::ClientBuilder) -> reqwest::ClientBuilder,
) -> IdeResult<reqwest::Client> {
    let fail = |e: String| IdeError::internal(format!("HTTP client: {e}"));
    f(base_builder()?).build().map_err(|e| fail(e.to_string()))
}

/// A client built for these proxy settings and, in Auto mode, this system proxy.
struct Cached {
    settings: Arc<ProxySettings>,
    system: Option<String>,
    client: reqwest::Client,
}

/// The client for the current proxy settings, rebuilt when they change.
pub fn shared() -> IdeResult<reqwest::Client> {
    static CLIENT: Mutex<Option<Cached>> = Mutex::new(None);
    cached_client(&CLIENT, build, system_proxy)
}

/// The system proxy (the environment's, then macOS / Windows settings, including
/// any active macOS PAC configuration) as reqwest reads it when a client is built,
/// re-read at most every few seconds. A client in Auto mode keeps the proxy it
/// was built with, so a proxy app or PAC change after launch would otherwise
/// leave downloads on the old route until a restart.
fn system_proxy() -> String {
    static LAST: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut last = LAST.lock();
    if let Some((at, seen)) = last.as_ref()
        && at.elapsed() < Duration::from_secs(3)
    {
        return seen.clone();
    }
    // Credentials are left out of the matcher's `Debug`.
    let base = format!("{:?}", hyper_util::client::proxy::matcher::Matcher::from_system());
    #[cfg(target_os = "macos")]
    let seen = match crate::pac::system_pac_fingerprint() {
        Some(pac) => format!("{base}\n{pac}"),
        None => base,
    };
    #[cfg(not(target_os = "macos"))]
    let seen = base;
    *last = Some((Instant::now(), seen.clone()));
    seen
}

fn cached_client(
    slot: &Mutex<Option<Cached>>,
    build: impl Fn(&ProxySettings) -> IdeResult<reqwest::Client>,
    system: fn() -> String,
) -> IdeResult<reqwest::Client> {
    let proxy = ide_core::proxy_settings::proxy();
    let system = (proxy.mode == ProxyMode::Auto).then(system);
    let mut cached = slot.lock();
    if let Some(c) = cached.as_ref()
        && *c.settings == *proxy
        && c.system == system
    {
        return Ok(c.client.clone());
    }
    let client = build(&proxy)?;
    *cached = Some(Cached { settings: proxy, system, client: client.clone() });
    Ok(client)
}

/// An error with its causes ("error sending request: … connection refused"), so
/// messages surfaced to the user keep the step that actually failed.
pub fn describe(e: &(dyn std::error::Error + 'static)) -> String {
    let mut msg = e.to_string();
    let mut source = e.source();
    while let Some(s) = source {
        let s_msg = s.to_string();
        if !msg.contains(&s_msg) {
            msg.push_str(": ");
            msg.push_str(&s_msg);
        }
        source = s.source();
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::proxy_settings::ProxyKind;

    /// The updater wraps reqwest in its own error type (`tauri-plugin-updater`'s
    /// `#[error(transparent)]` variant), so `describe` must follow `source` through
    /// any error, not just `reqwest::Error`.
    #[derive(Debug)]
    struct ConnectRefused;
    impl std::fmt::Display for ConnectRefused {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "tcp connect error: connection refused 127.0.0.1:55134")
        }
    }
    impl std::error::Error for ConnectRefused {}

    #[derive(Debug)]
    struct WrappedRequest {
        source: ConnectRefused,
    }
    impl std::fmt::Display for WrappedRequest {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(
                f,
                "error sending request for url (https://cnb.cool/l0ng-ai/openidea/-/releases/latest/download/latest.json)"
            )
        }
    }
    impl std::error::Error for WrappedRequest {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.source)
        }
    }

    #[test]
    fn describe_keeps_the_causes_behind_a_wrapped_error() {
        let error = WrappedRequest { source: ConnectRefused };
        assert_eq!(
            describe(&error),
            "error sending request for url (https://cnb.cool/l0ng-ai/openidea/-/releases/latest/download/latest.json): \
             tcp connect error: connection refused 127.0.0.1:55134"
        );
    }

    #[test]
    fn describe_of_an_error_without_causes_is_unchanged() {
        assert_eq!(describe(&ConnectRefused), "tcp connect error: connection refused 127.0.0.1:55134");
    }

    #[test]
    fn auto_mode_rebuilds_the_shared_client_when_the_system_proxy_changes() {
        static SYSTEM: Mutex<String> = Mutex::new(String::new());
        static BUILDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        fn system() -> String {
            SYSTEM.lock().clone()
        }
        let slot = Mutex::new(None);
        let get = || {
            cached_client(
                &slot,
                |proxy| {
                    BUILDS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    build(proxy)
                },
                system,
            )
            .unwrap()
        };
        assert_eq!(ide_core::proxy_settings::proxy().mode, ProxyMode::Auto);
        get();
        get();
        assert_eq!(BUILDS.load(std::sync::atomic::Ordering::SeqCst), 1);
        // A proxy app switches the system proxy on after launch.
        *SYSTEM.lock() = "Matcher { https: 127.0.0.1:7890 }".into();
        get();
        get();
        assert_eq!(BUILDS.load(std::sync::atomic::Ordering::SeqCst), 2);
        // A PAC URL is added, changed, and later removed.
        *SYSTEM.lock() = "Matcher {}\npac:0000000000000001".into();
        get();
        get();
        assert_eq!(BUILDS.load(std::sync::atomic::Ordering::SeqCst), 3);
        *SYSTEM.lock() = "Matcher {}\npac:0000000000000002".into();
        get();
        assert_eq!(BUILDS.load(std::sync::atomic::Ordering::SeqCst), 4);
        *SYSTEM.lock() = "Matcher {}".into();
        get();
        assert_eq!(BUILDS.load(std::sync::atomic::Ordering::SeqCst), 5);
    }

    #[test]
    fn builds_for_every_mode() {
        for mode in [ProxyMode::None, ProxyMode::Auto, ProxyMode::Manual] {
            for kind in [ProxyKind::Http, ProxyKind::Socks] {
                let p = ProxySettings { mode, kind, host: "proxy".into(), port: 3128, ..Default::default() };
                assert!(build(&p).is_ok(), "{mode:?} {kind:?}");
            }
        }
    }
}

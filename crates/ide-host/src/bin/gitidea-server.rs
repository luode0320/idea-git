//! `gitidea-server`: the headless GitIDEA backend.
//!
//! * `--stdio`: JSON-RPC over stdin/stdout for SSH remote development clients.
//! * `--version`: the server version and protocol.

use ide_host::Host;
use ide_host::HostConfig;
use ide_host::language::LanguageRegistry;
use ide_host::rpc;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

fn server_home() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_default();
    std::env::var_os("GITIDEA_SERVER_HOME")
        .or_else(|| std::env::var_os("OPENIDEA_SERVER_HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".gitidea"))
}

fn usage() {
    eprintln!("usage: gitidea-server --stdio [--home <dir>]\n       gitidea-server --version");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("gitidea-server {} (protocol {})", env!("CARGO_PKG_VERSION"), rpc::PROTOCOL_VERSION);
        return;
    }
    if !args.iter().any(|a| a == "--stdio") {
        usage();
        std::process::exit(2);
    }
    let mut base = server_home();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--home" && i + 1 < args.len() {
            base = PathBuf::from(&args[i + 1]);
            i += 1;
        }
        i += 1;
    }
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("GITIDEA_LOG").unwrap_or_else(|_| "info".into()))
        .try_init();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    std::process::exit(runtime.block_on(run(base)));
}

async fn run(base: PathBuf) -> i32 {
    let (config_dir, data_dir) = (base.join("config"), base.join("data"));
    for dir in [&config_dir, &data_dir] {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("cannot create {}: {e}", dir.display());
            return 1;
        }
    }
    let languages = match LanguageRegistry::load(Some(&config_dir.join("languages"))) {
        Ok(l) => Arc::new(l),
        Err(e) => {
            eprintln!("language definitions: {e}");
            return 1;
        }
    };
    let peer = Arc::new(OnceLock::new());
    let sink_peer = peer.clone();
    let host = Arc::new(Host::new(HostConfig {
        config_dir,
        data_dir: data_dir.clone(),
        local_data_dir: data_dir,
        languages,
        sink_for: Box::new(move |window| rpc::event_sink(sink_peer.clone(), Some(window.to_owned()))),
        owner: |w| w,
        runtime: tokio::runtime::Handle::current(),
        project_environment: true,
    }));
    tracing::info!("gitidea-server {} ready", env!("CARGO_PKG_VERSION"));
    rpc::serve(host.clone(), rpc::Dispatcher::standard(), peer, tokio::io::stdin(), tokio::io::stdout()).await;
    0
}

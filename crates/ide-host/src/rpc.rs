//! Registry types named by the code `#[command]` and `domains!` generate.
//!
//! This build serves commands through the desktop's Tauri adapters only; the
//! remote JSON-RPC protocol and its server are not part of it.

use crate::Host;
use crate::catalogue::TrustClass;
use crate::ops;
use crate::ops::Channel;
use ide_core::{IdeError, IdeResult};
use std::future::Future;
use std::sync::Arc;

/// Arguments of one generated command handler.
pub struct Call {
    pub host: Arc<Host>,
    pub window: String,
}

impl Call {
    /// Argument `name`; remote calls are not served in this build.
    pub fn arg<T: serde::de::DeserializeOwned>(&self, _name: &str) -> IdeResult<T> {
        Err(IdeError::unavailable("remote command calls are not available in this build"))
    }

    /// Streaming argument `name`; remote calls are not served in this build.
    pub fn sender<T: serde::Serialize + 'static>(&self, _name: &str) -> IdeResult<Channel<T>> {
        Err(IdeError::unavailable("remote command calls are not available in this build"))
    }
}

/// Commands the generated domain modules register, each with its trust class.
#[derive(Default, Clone)]
pub struct Dispatcher {
    commands: Vec<(&'static str, TrustClass)>,
}

impl Dispatcher {
    pub fn add<F, Fut, T>(&mut self, name: &'static str, trust: TrustClass, _f: F) -> &mut Self
    where
        F: Fn(Call) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = IdeResult<T>> + Send + 'static,
        T: serde::Serialize,
    {
        self.commands.push((name, trust));
        self
    }

    /// The registered command names, sorted.
    pub fn commands(&self) -> Vec<&'static str> {
        let mut out: Vec<_> = self.commands.iter().map(|(name, _)| *name).collect();
        out.sort_unstable();
        out
    }

    /// The trust class `name` was registered with.
    pub fn trust(&self, name: &str) -> Option<TrustClass> {
        self.commands.iter().find(|(n, _)| *n == name).map(|(_, trust)| *trust)
    }

    /// The commands every project host answers: those declared with `#[command]`.
    pub fn standard() -> Self {
        let mut d = Self::default();
        ops::register_domains(&mut d);
        d
    }
}

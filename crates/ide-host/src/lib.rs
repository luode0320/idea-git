//! The IDE backend without a UI toolkit: open projects per window, processes,
//! settings and version control. The desktop shell (`src-tauri`) wraps one
//! [`Host`] and adds windows and menus.

pub mod android_env;
mod build_problems;
pub mod catalogue;
pub(crate) mod clone;
pub mod data_dirs;
pub mod devcontainer;
pub mod diagnostics_store;
mod direnv;
pub mod environment;
mod java_runtime;
pub mod menu;
mod metals;
pub mod ops;
mod phpstan;
mod project;
mod proxy;
mod requests;
pub mod rpc;
pub mod settings_webdav;
pub mod shell_env;
pub(crate) mod singleflight;
pub mod svn;
mod swiftlint;
pub mod trust;
mod ts_code_style;
mod tsc_watch;
mod views;
mod xcode_env;

pub use project::{OpenedProject, Project, history_retention};
pub use views::ProjectViews;

use ide_core::{CancellationToken, IdeError, IdeResult, RequestId, SharedSink};
use ide_language::{LanguageRegistry, Syntax};
use ide_run::ProcessManager;
use ide_workspace::SettingsStore;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Event sink for one window (by label).
pub type SinkFactory = Box<dyn Fn(&str) -> SharedSink + Send + Sync>;

pub struct HostConfig {
    pub config_dir: PathBuf,
    /// Persistent user state, including credentials and recovery history.
    pub data_dir: PathBuf,
    /// Machine-local tools and rebuildable caches.
    pub local_data_dir: PathBuf,
    pub languages: Arc<LanguageRegistry>,
    /// Grammars, possibly still being built on another thread.
    pub syntax: Arc<OnceLock<Arc<Syntax>>>,
    pub sink_for: SinkFactory,
    /// The window that owns what `window` starts (e.g. a settings window's parent).
    pub owner: fn(&str) -> &str,
    pub runtime: tokio::runtime::Handle,
    /// Apply the open project's `devcontainer.json` (`remoteEnv`, `postStartCommand`) to
    /// this process's children: the remote server, which has one project.
    pub project_environment: bool,
}

#[cfg(test)]
impl HostConfig {
    /// A host under `base` for unit tests: `config`, `data` and `data` again for the machine-local
    /// directory, built-in languages, no grammars, a sink that drops events, the window as its own
    /// owner, the current tokio runtime and no project environment. Override fields with
    /// `HostConfig { sink_for: .., ..HostConfig::for_test(base) }`. Call it inside a runtime.
    pub(crate) fn for_test(base: &Path) -> Self {
        Self {
            config_dir: base.join("config"),
            data_dir: base.join("data"),
            local_data_dir: base.join("data"),
            languages: Arc::new(LanguageRegistry::load(None).unwrap()),
            syntax: Arc::default(),
            sink_for: Box::new(|_| Arc::new(ide_core::NullSink)),
            owner: |w| w,
            runtime: tokio::runtime::Handle::current(),
            project_environment: false,
        }
    }
}

pub struct Host {
    pub(crate) local_desktop: bool,
    /// Finders of non-Git working copies ([`Host::with_vcs_provider`]); Git is built in.
    pub(crate) vcs_providers: Vec<Arc<dyn ide_vcs::BackendProvider>>,
    /// Subversion is on ([`Host::with_subversion`]); `Some(true)` shows svn's prompts in dialogs.
    pub(crate) subversion: Option<bool>,
/// Every `Diagnostics` event the host ever emitted, per file and producer,
/// independent of windows and reports.
    pub diagnostics: Arc<diagnostics_store::DiagnosticsStore>,
/// Dev containers a window is attached to.
    pub dev_containers_attached: Arc<devcontainer::AttachedContainers>,
    /// Projects the MCP server serves without a window.
    pub trust: std::sync::Arc<trust::TrustStore>,
    pub config_dir: PathBuf,
    /// Persistent user state, including credentials and recovery history.
    pub data_dir: PathBuf,
    /// Machine-local tools and rebuildable caches.
    pub local_data_dir: PathBuf,
    home_dir: Option<PathBuf>,
    pub languages: Arc<LanguageRegistry>,
    syntax: Arc<OnceLock<Arc<Syntax>>>,
    pub global_settings: SettingsStore,
    pub dependency_versions: Arc<ide_workspace::dependencies::VersionCache>,
    pub pypi_names: Arc<ide_workspace::dependencies::pypi::NameCache>,
    pub processes: ProcessManager,
    pub(crate) rebase_editors: Arc<ops::vcs::RebaseEditors>,
    /// The IDE's Java build: resident javac processes shared by every window's launches.
    pub(crate) java_build: Arc<ide_build::jbuild::JavaBuildService>,
    pub(crate) metrics_sampler: Mutex<ops::host_metrics::HostMetricsSampler>,
    /// SSH connections of Settings › SSH Configurations.
    pub ssh: Arc<ide_ssh::SshManager>,
    /// What child processes get beyond this process's environment (Reload Environment, `remoteEnv`).
    pub environment: environment::Environment,
    /// The HTTP proxy's saved password (see `proxy.rs`).
    proxy_password: ide_ssh::secrets::SecretFile,
    /// Settings Sync's WebDAV password (see `ops::settings_sync`).
    settings_sync_password: ide_ssh::secrets::SecretFile,
    /// The WebDAV password when it could not be saved (no credential store).
    settings_sync_session_password: Mutex<Option<String>>,
    /// Tokens of the Jupyter servers notebooks run on, by server base URL.
    jupyter_tokens: ide_ssh::secrets::SecretFile,
    /// The proxy password when it could not be saved (no credential store).
    proxy_session_password: Mutex<Option<String>>,
    pub(crate) sink_for: SinkFactory,
    /// A window's own sink, without the diagnostics recording [`Self::sink_for`] adds: a project
    /// records once for all its windows ([`ProjectViews`]).
    window_sink_for: Arc<dyn Fn(&str) -> SharedSink + Send + Sync>,
    owner: fn(&str) -> &str,
    pub runtime: tokio::runtime::Handle,
    /// The project of each window, keyed by window label. Windows that opened the same folder
    /// share one project ([`Project::views`]).
    projects: RwLock<HashMap<String, Arc<Project>>>,
    pub(crate) external_logs: RwLock<HashMap<String, Vec<Arc<ide_vcs::Repo>>>>,
    pub(crate) requests: Arc<requests::Requests>,
    pub(crate) clone_tasks: Arc<clone::CloneTasks>,
    project_requests: RwLock<HashMap<String, Vec<RequestId>>>,
    /// Shutdowns of projects closed with [`Host::close_project_detached`].
    closing: parking_lot::Mutex<Vec<DetachedClose>>,
    /// One open at a time per window (see [`Host::opening`]).
    open_locks: parking_lot::Mutex<HashMap<String, Arc<parking_lot::Mutex<()>>>>,
}

struct DetachedClose {
    root: Option<std::path::PathBuf>,
    handle: std::thread::JoinHandle<()>,
}

struct ShutdownWork {
    processes: Option<ide_run::DetachedProcessKills>,
    retired: Option<Arc<Project>>,
}

/// `projects` without the repeats of a project shown in several windows.
pub(crate) fn unique(projects: impl Iterator<Item = Arc<Project>>) -> Vec<Arc<Project>> {
    let mut out: Vec<Arc<Project>> = Vec::new();
    for project in projects {
        if !out.iter().any(|p| Arc::ptr_eq(p, &project)) {
            out.push(project);
        }
    }
    out
}

fn roots_overlap(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b || a.starts_with(b) || b.starts_with(a)
}

/// How long exit waits for project shutdown before giving up.
const EXIT_SHUTDOWN_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

impl Host {
    const RETAINED_PREFIX: &str = "phone-held-";

    pub fn is_retained(key: &str) -> bool {
        key.starts_with(Self::RETAINED_PREFIX)
    }

    fn is_project_window(key: &str) -> bool {
        !Self::is_retained(key)
    }

    /// Windows whose current project has this root. A project served without a window
    /// has none.
    pub(crate) fn windows_for_root(&self, root: &std::path::Path) -> Vec<String> {
        let mut windows: Vec<_> = self
            .projects
            .read()
            .iter()
            .filter(|(w, p)| p.root == root && Self::is_project_window(w))
            .map(|(w, _)| w.clone())
            .collect();
        windows.sort();
        windows
    }

    /// Enables tools that control services on the local desktop.
    pub fn with_local_desktop(mut self) -> Self {
        self.local_desktop = true;
        self
    }

    /// Adds a version control system besides Git: projects opened afterwards look for its
    /// working copies (when trusted) and route the Changes view, status and log to them.
    pub fn with_vcs_provider(mut self, provider: Arc<dyn ide_vcs::BackendProvider>) -> Self {
        self.vcs_providers.push(provider);
        self
    }

    /// Adds Subversion: every project gets its own svn settings ([`svn`]) and finds its
    /// working copies. `prompts` routes svn's login and certificate prompts to the project's
    /// window (the desktop app, which answers them with `ssh_askpass_answer`).
    pub fn with_subversion(mut self, prompts: bool) -> Self {
        self.subversion = Some(prompts);
        self
    }

    /// Sets the global event sink used for app-wide background task updates.
    pub fn with_global_sink(self, sink: SharedSink) -> Self {
        self.clone_tasks.set_sink(sink);
        self
    }

    /// Snapshot of currently running host-level background tasks (clone / checkout).
    pub fn active_tasks(&self) -> Vec<clone::ActiveTask> {
        self.clone_tasks.active_tasks()
    }

    /// User home directory used by agent memory discovery.
    pub fn home_dir(&self) -> Option<PathBuf> {
        self.home_dir.clone()
    }

    pub fn new(config: HostConfig) -> Self {
        let HostConfig {
            config_dir,
            data_dir,
            local_data_dir,
            languages,
            syntax,
            sink_for,
            owner,
            runtime,
            project_environment,
        } = config;
        // Every sink the host hands out records diagnostics into the shared store first.
        let diagnostics: Arc<diagnostics_store::DiagnosticsStore> = Arc::default();
        let window_sink_for: Arc<dyn Fn(&str) -> SharedSink + Send + Sync> = Arc::from(sink_for);
        let sink_for: SinkFactory = diagnostics_store::recording_sink_factory(diagnostics.clone(), {
            let window_sink_for = window_sink_for.clone();
            Box::new(move |window| window_sink_for(window))
        });
        let global_settings = SettingsStore::load(&config_dir, None);
        let ssh = Arc::new(ide_ssh::SshManager::new(data_dir.join("ssh-passwords.json")));
        let migration = ssh.clone();
        runtime.spawn_blocking(move || migration.start_password_migration());
        ssh.set_configs(global_settings.effective().ssh.configs);
        let global_sink = (sink_for)("main");
        let host = Self {
            local_desktop: false,
            vcs_providers: Vec::new(),
            subversion: None,
            diagnostics,
            dev_containers_attached: Default::default(),
            trust: std::sync::Arc::new(trust::TrustStore::load(&config_dir, &data_dir)),
            proxy_password: ide_ssh::secrets::SecretFile::new(data_dir.join("proxy-password.json")),
            settings_sync_password: ide_ssh::secrets::SecretFile::new(data_dir.join("settings-sync-password.json")),
            settings_sync_session_password: Mutex::default(),
            jupyter_tokens: ide_ssh::secrets::SecretFile::new(data_dir.join("jupyter-tokens.json")),
            proxy_session_password: Mutex::default(),
            ssh,
            environment: environment::Environment::new(project_environment, local_data_dir.clone()),
            global_settings,
            dependency_versions: Arc::new(ide_workspace::dependencies::VersionCache::new(
                data_dir.join("cache/dependency-versions"),
            )),
            pypi_names: Arc::new(ide_workspace::dependencies::pypi::NameCache::new(data_dir.join("cache"))),
            processes: ProcessManager::new(),
            rebase_editors: Default::default(),
            java_build: Default::default(),
            metrics_sampler: Default::default(),
            languages,
            syntax,
            config_dir,
            data_dir,
            local_data_dir,
            home_dir: dirs::home_dir(),
            sink_for,
            window_sink_for,
            owner,
            runtime,
            projects: RwLock::default(),
            external_logs: RwLock::default(),
            requests: Arc::default(),
            clone_tasks: Arc::new(clone::CloneTasks::new(global_sink)),
            project_requests: RwLock::default(),
            closing: Default::default(),
            open_locks: Default::default(),
        };
        host.apply_proxy();
        host.apply_added_jdks();
        host.apply_git_executable();
        // Before any project starts jdtls; the deleting itself can take a while.
        let unused = ide_sdk::jdtls_workspaces::take_unused(
            &host.local_data_dir,
            ide_sdk::jdtls_workspaces::UNUSED_FOR,
            ide_sdk::jdtls_workspaces::MAX_KEPT,
        );
        if !unused.is_empty() {
            std::thread::spawn(move || ide_sdk::jdtls_workspaces::remove(unused));
        }
        host
    }

    /// The tree-sitter grammars (blocks only if start-up warm-up is still running).
    pub fn syntax(&self) -> Arc<Syntax> {
        self.syntax.get_or_init(|| Arc::new(Syntax::new())).clone()
    }

    /// Every open project (all windows), once each.
    pub fn projects(&self) -> Vec<Arc<Project>> {
        unique(self.projects.read().values().cloned())
    }

    /// The windows that have a project open.
    pub fn windows(&self) -> Vec<String> {
        self.projects.read().keys().cloned().collect()
    }

    /// Keep the existing project alive without forwarding events to an inactive view.
    /// Like a window, the holder is released with `close_project_detached`.
    pub fn retain_project(&self, project: &Arc<Project>) -> String {
        let holder = format!("{}{}", Self::RETAINED_PREFIX, project.views.key());
        let mut projects = self.projects.write();
        if !projects.contains_key(&holder) && project.views.attach(&holder, Arc::new(ide_core::NullSink)) {
            projects.insert(holder.clone(), project.clone());
        }
        holder
    }

    /// A disconnected phone can leave dirty documents behind without an editor to save them.
    /// Keep the view alive if autosave fails or would overwrite a change on disk.
    pub async fn close_retained_project(&self, holder: &str) -> IdeResult<()> {
        if !Self::is_retained(holder) {
            return Err(IdeError::invalid("expected a retained project"));
        }
        let Ok(project) = self.project(holder) else { return Ok(()) };
        self.blocking(move || {
            for doc in project.documents.open_documents() {
                if project.documents.is_dirty(doc)? {
                    project.documents.autosave(doc)?;
                }
            }
            if project.documents.has_unsaved_changes() {
                return Err(IdeError::unavailable(format!("{} has unsaved changes", project.root.display())));
            }
            Ok(())
        })
        .await?;
        self.close_project_detached(holder);
        Ok(())
    }

    /// The project of `window` (or of the window owning it).
    pub fn project(&self, window: &str) -> IdeResult<Arc<Project>> {
        self.projects
            .read()
            .get((self.owner)(window))
            .cloned()
            .ok_or_else(|| IdeError::not_found("no project is open in this window"))
    }

    pub fn require_trust(&self, window: &str) -> IdeResult<()> {
        self.project(window)?.require_trust()
    }

    /// [`Self::require_trust`] for IDE-wide toolchain work (SDK detection, tool installs) that
    /// also runs from a window without a project, such as Settings opened from the Welcome
    /// screen: there is no project there to trust.
    pub fn require_trust_if_project(&self, window: &str) -> IdeResult<()> {
        match self.project(window) {
            Ok(project) => project.require_trust(),
            Err(_) => Ok(()),
        }
    }

    /// The window that owns what `window` starts.
    pub fn owner_window<'a>(&self, window: &'a str) -> &'a str {
        (self.owner)(window)
    }

    /// Event sink for things `window` starts (debug sessions, runs): its
    /// project's window-scoped sink, or a sink for that window when no project is open.
    pub fn window_sink(&self, window: &str) -> SharedSink {
        match self.project(window) {
            Ok(p) => p.sink.clone(),
            Err(_) => (self.sink_for)((self.owner)(window)),
        }
    }

    /// Closes `window`'s project and waits until its language servers, kernels and
    /// debug sessions have shut down. Never call this on the UI event-loop thread:
    /// the shutdown runs on the async runtime, whose workers may themselves be
    /// waiting for the event loop (IPC responses, window queries). Use
    /// [`Self::close_project_detached`] there.
    pub fn close_project(&self, window: &str) {
        if let Some(shutdown) = self.begin_close(window, None) {
            self.wait_blocking(shutdown.handle);
        }
    }

    /// Like [`Self::close_project`], but returns once the project is detached from
    /// the window; its workers finish shutting down in the background, and
    /// [`Self::shutdown_notebooks_on_exit`] waits for them before the process exits.
    pub fn close_project_detached(&self, window: &str) {
        self.close_project_in_background(window, None);
    }

    fn close_project_for_switch(&self, window: &str, carried: &mut project::UntitledBuffers) {
        self.close_project_in_background(window, Some(carried));
    }

    fn close_project_in_background(&self, window: &str, carried: Option<&mut project::UntitledBuffers>) {
        if let Some(shutdown) = self.begin_close(window, carried) {
            let mut closing = self.closing.lock();
            closing.retain(|entry| !entry.handle.is_finished());
            closing.push(shutdown);
        }
    }

    /// Detaches the project from `window` synchronously so the caller (including the UI
    /// event-loop thread) never blocks on disk I/O or process shutdown, and returns the
    /// background handle that stops its workers and processes.
    fn begin_close(
        &self,
        window: &str,
        carried: Option<&mut project::UntitledBuffers>,
    ) -> Option<DetachedClose> {
        self.external_logs.write().remove(self.owner_window(window));
        let owner = self.owner_window(window);
        let (project, requests) = {
            // A request registering after the drain must not resolve the old project.
            let mut project_requests = self.project_requests.write();
            let mut projects = self.projects.write();
            (projects.remove(window), project_requests.remove(owner).unwrap_or_default())
        };
        for request in requests {
            self.cancel_request(request);
        }
        let project = project?;
        if project.views.detach(window) {
            self.leave_project(window, &project);
            return None;
        }
        // Only the last view carries drafts out of this registry. Determine that
        // at detach, so simultaneous departures cannot both skip the transfer.
        if let Some(carried) = carried {
            *carried = project.documents.untitled_buffers();
        }
        project.closed.cancel();
        // The producers will re-report when a project reopens; until then the snapshot
        // must not answer for files whose project is gone.
        if !project.light {
            self.environment.project_closed();
            if self.windows_for_root(&project.root).is_empty() {
                self.environment.direnv_closed(&project.root);
                crate::android_env::project_closed(&project);
                crate::project::clear_project_env(&project);
            }
        }
        if let Some(phpstan) = &project.phpstan {
            phpstan.stop();
        }
        if let Some(swiftlint) = &project.swiftlint {
            swiftlint.stop();
        }
        if let Some(watch) = &project.tsc_watch {
            watch.stop();
        }
        project.documents.clear_workspace_edit_history();
        // Detach runs synchronously so a new project opened in the same window
        // never collides with them, then terminate them on the background thread.
        let processes = self.processes.detach_project_kills(&project.root);
        let root = (!project.light).then(|| project.root.clone());
        let handle = self.spawn_project_shutdown(ShutdownWork {
            processes: Some(processes),
            retired: Some(project),
        });
        Some(DetachedClose { root, handle })
    }

    /// `window` stops showing `project`, which stays open in its other windows: what the window
    /// watched stops reaching it, what it started keeps running.
    fn leave_project(&self, window: &str, project: &Project) {
        tracing::info!(window, root = %project.root.display(), "window left a project open elsewhere");
    }

    /// Project/window destruction must finish owned process cleanup, not enqueue work
    /// which can be lost as the desktop runtime exits: the returned thread is joined by
    /// the closer or, for a detached close, before exit.
    fn spawn_project_shutdown(&self, work: ShutdownWork) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            if let Some(processes) = work.processes {
                processes.kill();
            }
            // Dropping the project stops its file watcher and index worker, which first finish the
            // batch they are applying (many file events while a build writes its output), so it
            // isn't done on the closing caller's thread (the UI thread for a window close).
            let retired = work.retired.map(|project| {
                std::thread::spawn(move || {
                    drop(project);
                })
            });
            if let Some(retired) = retired {
                let _ = retired.join();
            }
            // The project's buffers, index and caches are dropped: hand their pages back.
            ide_core::memory::release_free_pages_soon();
        })
    }

    /// Waits for every detached close to finish.
    #[cfg(test)]
    pub(crate) fn wait_detached_closes(&self) {
        let pending: Vec<_> = self.closing.lock().drain(..).collect();
        for shutdown in pending {
            self.wait_blocking(shutdown.handle);
        }
    }

    /// Waits only for detached closes whose root overlaps `root`, so opening an unrelated project
    /// never blocks on another project's background shutdown.
    pub(crate) fn wait_detached_closes_for(&self, root: &std::path::Path) {
        let matching = {
            let mut closing = self.closing.lock();
            closing.retain(|entry| !entry.handle.is_finished());
            let mut wait = Vec::new();
            let mut keep = Vec::new();
            for entry in closing.drain(..) {
                if entry.root.as_deref().is_some_and(|other| roots_overlap(other, root)) {
                    wait.push(entry.handle);
                } else {
                    keep.push(entry);
                }
            }
            *closing = keep;
            wait
        };
        for handle in matching {
            self.wait_blocking(handle);
        }
    }

    fn wait_blocking(&self, shutdown: std::thread::JoinHandle<()>) {
        Self::in_place(move || {
            if let Err(error) = shutdown.join() {
                tracing::error!("project shutdown thread failed: {error:?}");
            }
        });
    }

    /// Runs blocking work on this thread. On a worker of a multi-thread runtime the
    /// runtime is told first, so the worker's other tasks move to another thread.
    pub(crate) fn in_place<T>(work: impl FnOnce() -> T) -> T {
        if tokio::runtime::Handle::try_current()
            .is_ok_and(|handle| handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
        {
            tokio::task::block_in_place(work)
        } else {
            work()
        }
    }

    /// Called before the desktop runtime exits, including update/restart exits, on
    /// the event-loop thread: waits for detached closes, but no longer than
    /// [`EXIT_SHUTDOWN_WAIT`], so a runtime worker stuck on the event loop cannot keep
    /// the process from exiting.
    pub fn shutdown_notebooks_on_exit(&self) {
        let pending: Vec<_> = self.closing.lock().drain(..).map(|entry| entry.handle).collect();
        let deadline = std::time::Instant::now() + EXIT_SHUTDOWN_WAIT;
        while pending.iter().any(|handle| !handle.is_finished()) {
            if std::time::Instant::now() >= deadline {
                tracing::warn!("project shutdown did not finish within {EXIT_SHUTDOWN_WAIT:?}; exiting anyway");
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for handle in pending {
            if let Err(error) = handle.join() {
                tracing::error!("project shutdown thread failed: {error:?}");
            }
        }
    }

    /// Called on desktop exit: kills the runs still alive. Closing a
    /// window stops what it started, but a quit from the Dock, the app menu or a logout
    /// exits without closing the windows, and the process trees would outlive the app.
    pub fn stop_processes_on_exit(&self) {
        self.processes.kill_all();
        self.java_build.servers.shutdown();
    }

    /// Called before desktop exit, which may bypass document destructors.
    pub fn clear_workspace_edit_history_on_exit(&self) {
        for project in self.projects() {
            project.documents.clear_workspace_edit_history();
        }
    }

    /// Stops what this host started: language servers and runs.
    pub async fn shutdown(&self) {
        self.environment.shutdown();
        self.java_build.servers.shutdown();
        let projects = unique(self.projects.write().drain().map(|(_, p)| p));
        for project in &projects {
            project.closed.cancel();
            project.files_events_active.store(false, std::sync::atomic::Ordering::Release);
        }
        for project in &projects {
            if let Some(phpstan) = &project.phpstan {
                phpstan.stop();
            }
            if let Some(swiftlint) = &project.swiftlint {
                swiftlint.stop();
            }
            if let Some(watch) = &project.tsc_watch {
                watch.stop();
            }
            project.documents.clear_workspace_edit_history();
        }
        self.processes.shutdown().await;
    }

    // ---- cancellable requests: the UI allocates ids, `cancel_request` cancels ----

    pub fn begin_request(&self, id: RequestId) -> CancellationToken {
        self.requests.begin(id)
    }

    /// Settings › Tools › Download Mirrors › Use only the configured package registries: nothing
    /// is fetched from public package registries the user's tools weren't pointed at.
    pub fn configured_registries_only(&self) -> bool {
        self.global_settings.effective().tool_downloads.configured_registries_only
    }

    /// Tools › Download sources.
    pub fn tool_downloads(&self) -> ide_core::settings::ToolDownloadSettings {
        self.global_settings.effective().tool_downloads.clone()
    }

    pub fn begin_project_request(&self, window: &str, id: RequestId) -> CancellationToken {
        let token = self.begin_project_read_request(window, id);
        if self.project(window).is_ok_and(|p| !p.is_trusted()) {
            token.cancel();
        }
        token
    }

    /// Read-only work remains cancellable/disposed with its window in restricted projects.
    pub fn begin_project_read_request(&self, window: &str, id: RequestId) -> CancellationToken {
        let token = self.begin_request(id);
        self.project_requests.write().entry(self.owner_window(window).to_owned()).or_default().push(id);
        token
    }

    pub fn end_request(&self, id: RequestId) {
        for ids in self.project_requests.write().values_mut() {
            ids.retain(|entry| *entry != id);
        }
        self.requests.end(id);
    }

    /// Cancels request `id`, also when it has not begun yet (it then starts out cancelled).
    pub fn cancel_request(&self, id: RequestId) {
        self.requests.cancel(id);
    }

    /// The lock an open of `window` holds from its check for the current project to its
    /// insert: two opens racing (a double click, a launch path and a restore) would each start
    /// an index, language servers and watchers, and the second would replace the first unclosed.
    pub(crate) fn opening(&self, window: &str) -> Arc<parking_lot::Mutex<()>> {
        self.open_locks.lock().entry(window.to_owned()).or_default().clone()
    }

    pub(crate) fn insert_project(&self, window: &str, project: Arc<Project>) {
        self.projects.write().insert(window.to_owned(), project);
    }
}

impl Host {
    /// Lists the JDKs added by hand (global Settings › SDKs) with the detected ones.
    pub fn apply_added_jdks(&self) {
        let homes = self.global_settings.effective().languages.java.added_jdks;
        ide_sdk::java::set_added_jdks(homes.into_iter().map(PathBuf::from));
    }

    /// Global Settings › Version Control › Git › Path to Git executable, for git started outside
    /// a project's repositories (clone, init, agents, gh, plugins). A project's own value stays
    /// with its repositories ([`Project::repos`]).
    pub fn apply_git_executable(&self) {
        let exe = self.global_settings.read_effective(|s| s.vcs.git.executable.trim().to_owned());
        ide_vcs::set_default_git_executable((!exe.is_empty()).then(|| Path::new(&exe)));
    }

    /// Settings › Version Control › Git › Enable Git integration, as it applies to `window`
    /// (its project's effective value, the global one without a project).
    pub fn git_enabled(&self, window: &str) -> bool {
        match self.project(window) {
            Ok(project) => project.git_enabled(),
            Err(_) => self.global_settings.read_effective(|s| s.vcs.git.enabled),
        }
    }

    /// Fails while Git integration is switched off for `window`: commands that start git
    /// outside the project's repositories (clone, init, an external log) check it first.
    pub fn ensure_git_enabled(&self, window: &str) -> IdeResult<()> {
        if self.git_enabled(window) {
            Ok(())
        } else {
            Err(ide_core::IdeError::unavailable("Git integration is disabled in Settings › Version Control › Git"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn detached_close_releases_the_project_before_a_reopen() {
        let temp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(temp.path()).unwrap();
        let root = base.join("project");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("main.rs"), "fn main() {}\n").unwrap();
        let host = Host::new(HostConfig { local_data_dir: base.join("local"), ..HostConfig::for_test(&base) });
        let project = Arc::downgrade(&host.open_project("main", &root).unwrap());
        host.close_project_detached("main");
        assert!(host.project("main").is_err());
        // The project (its file watcher and index database) is dropped off the closing thread, but
        // before opening a project waits out the close.
        host.wait_detached_closes();
        assert!(project.upgrade().is_none(), "the closed project is dropped");
        host.open_project("main", &root).unwrap();
        host.close_project("main");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_project_is_shared_while_another_window_shows_it() {
        let temp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(temp.path()).unwrap();
        let root = base.join("project");
        std::fs::create_dir(&root).unwrap();
        let host = Host::new(HostConfig { local_data_dir: base.join("local"), ..HostConfig::for_test(&base) });
        host.open_project("main", &root).unwrap();
        assert!(!ops::project::project_shared(&host, "main"));
        host.open_project("mobile-a-main", &root).unwrap();
        assert!(ops::project::project_shared(&host, "main"));
        assert!(ops::project::project_shared(&host, "mobile-a-main"));
        host.close_project("mobile-a-main");
        assert!(!ops::project::project_shared(&host, "main"));
        host.close_project("main");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn retained_project_survives_switch_and_disconnect_until_explicit_close() {
        let temp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(temp.path()).unwrap();
        let (a, b) = (base.join("a"), base.join("b"));
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let host = Host::new(HostConfig { local_data_dir: base.join("local"), ..HostConfig::for_test(&base) });
        let phone = "mobile-a-main";
        let first = host.open_project(phone, &a).unwrap();
        let held_a = host.retain_project(&first);
        assert!(ops::project::project_shared(&host, phone));
        let second = host.open_project(phone, &b).unwrap();
        let held_b = host.retain_project(&second);
        assert!(Arc::ptr_eq(&host.open_project(phone, &a).unwrap(), &first));
        assert_eq!(host.retain_project(&first), held_a);
        host.close_project(phone);
        assert_eq!(first.views.windows(), [held_a.as_str()]);
        assert_eq!(host.projects().len(), 2);
        let file = a.join("notes.txt");
        std::fs::write(&file, "initial").unwrap();
        let doc = first.documents.open(&file).unwrap().id;
        first.documents.replace_all(doc, "from phone").unwrap();
        host.close_retained_project(&held_a).await.unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "from phone");
        assert!(first.closed.is_cancelled());
        assert!(!second.closed.is_cancelled());
        assert_eq!(host.retain_project(&first), held_a);
        assert!(host.project(&held_a).is_err());
        let file = b.join("notes.txt");
        std::fs::write(&file, "initial").unwrap();
        let doc = second.documents.open(&file).unwrap().id;
        second.documents.replace_all(doc, "from phone").unwrap();
        std::fs::write(&file, "external edit").unwrap();
        assert!(host.close_retained_project(&held_b).await.is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "external edit");
        assert!(host.project(&held_b).unwrap().documents.is_dirty(doc).unwrap());
        host.close_project(&held_b);
    }
}

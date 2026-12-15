//! The remote protocol end to end: a server on one side of an in-memory pipe,
//! a JSON-RPC client on the other.

use crate::common;

use ide_host::rpc::{self, ChannelMessage, Dispatcher, EventMessage, Invoke, ServerInfo};
use ide_host::{Host, HostConfig};
use ide_jsonrpc::{Handler, Peer};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

#[derive(Default)]
struct Client {
    channels: Mutex<Vec<ChannelMessage>>,
    events: Mutex<Vec<EventMessage>>,
}

impl Handler for Client {
    fn on_notification(&self, method: &str, params: Value) {
        match method {
            "channel" => self.channels.lock().push(serde_json::from_value(params).unwrap()),
            "event" => self.events.lock().push(serde_json::from_value(params).unwrap()),
            _ => {}
        }
    }
    fn on_request(&self, method: &str, _: Value) -> Result<Value, (i64, String)> {
        Err((ide_jsonrpc::codes::METHOD_NOT_FOUND, method.to_owned()))
    }
}

async fn invoke(peer: &Peer, cmd: &str, args: Value) -> Result<Value, ide_core::IdeError> {
    let call = Invoke { window: "main".into(), cmd: cmd.into(), args };
    peer.request::<_, Value>("invoke", call, None).await.map_err(rpc::error_from_reply)
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn serves_projects_files_documents_search_and_runs() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("demo");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("src/main.py"), "print('needle')\n").unwrap();
    let base = tmp.path().join("server");

    let peer_slot = Arc::new(OnceLock::new());
    let sink_peer = peer_slot.clone();
    let host = Arc::new(Host::new(HostConfig {
        sink_for: Box::new(move |w| rpc::event_sink(sink_peer.clone(), Some(w.to_owned()))),
        ..common::host_config(&base)
    }));
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    let (sr, sw) = tokio::io::split(server_io);
    tokio::spawn(rpc::serve(host, Dispatcher::standard(), peer_slot, sr, sw));
    let (cr, cw) = tokio::io::split(client_io);
    let client = Arc::new(Client::default());
    let peer = Peer::connect(cr, cw, client.clone());

    let info: ServerInfo = peer.request("initialize", json!({ "version": rpc::PROTOCOL_VERSION }), None).await.unwrap();
    assert_eq!(info.protocol, rpc::PROTOCOL_VERSION);

    let scratch_path = base.join("data/scratches");
    assert!(!scratch_path.exists());
    let expected = serde_json::to_value(ide_core::IpcPath::from(scratch_path.clone())).unwrap();
    assert_eq!(invoke(&peer, "fs_scratches_dir", json!({})).await.unwrap(), expected);
    assert!(scratch_path.is_dir());
    assert_eq!(invoke(&peer, "fs_scratches_dir", json!({})).await.unwrap(), expected);

    let opened = invoke(&peer, "open_project", json!({ "path": project })).await.unwrap();
    assert_eq!(opened["name"], "demo");
    assert_eq!(opened["trusted"], false);
    let metrics = invoke(&peer, "host_metrics", json!({ "includeProcesses": true })).await.unwrap();
    assert!(metrics["cpuCores"].as_u64().unwrap() >= 1);
    assert_eq!(metrics["processes"][0]["label"], "Backend");
    let call = Invoke { window: "unknown".into(), cmd: "host_metrics".into(), args: json!({}) };
    assert!(peer.request::<_, Value>("invoke", call, None).await.is_err());
    // Manual workspace edits remain available in Restricted Mode, like doc/fs
    // editing. They do not ask a language server to execute project commands.
    let manual = project.join("src/manual.txt");
    std::fs::write(&manual, "old").unwrap();
    let edit = json!({ "files": [{ "kind": "edit", "path": manual, "edits": [{
        "range": { "start": { "line": 0, "col": 0 }, "end": { "line": 0, "col": 3 } },
        "new_text": "new"
    }] }] });
    let edit = invoke(&peer, "prepare_workspace_edit", json!({ "edit": edit })).await.unwrap();
    assert_eq!(edit["preconditions"].as_array().unwrap().len(), 1);
    invoke(&peer, "apply_workspace_edit", json!({ "edit": edit })).await.unwrap();
    until("workspace edit history", || {
        client.events.lock().iter().any(|event| matches!(event.event, ide_core::IdeEvent::WorkspaceEditApplied { .. }))
    })
    .await;
    let undo_id = client
        .events
        .lock()
        .iter()
        .find_map(|event| match &event.event {
            ide_core::IdeEvent::WorkspaceEditApplied { id, .. } => Some(*id),
            _ => None,
        })
        .unwrap();
    assert_eq!(std::fs::read_to_string(&manual).unwrap(), "new");
    invoke(&peer, "undo_workspace_edit", json!({ "id": undo_id })).await.unwrap();
    assert_eq!(std::fs::read_to_string(&manual).unwrap(), "old");
    invoke(&peer, "redo_workspace_edit", json!({ "id": undo_id })).await.unwrap();
    assert_eq!(std::fs::read_to_string(&manual).unwrap(), "new");
    assert_eq!(invoke(&peer, "project_current", json!({})).await.unwrap()["trusted"], false);
    invoke(&peer, "project_trust_set", json!({"path": project, "trusted": true, "folder": false})).await.unwrap();
    let current = invoke(&peer, "project_current", json!({})).await.unwrap();
    assert_eq!(current["name"], "demo");

    let entries = invoke(&peer, "fs_read_dir", json!({ "path": project })).await.unwrap();
    assert!(entries.as_array().unwrap().iter().any(|e| e["name"] == "src"), "{entries}");

    // Directory comparisons, streamed progress and confirmed copies share the remote filesystem.
    let left = project.join("compare-left");
    let right = project.join("compare-right");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::create_dir_all(&right).unwrap();
    std::fs::write(left.join("中文.bin"), [0, 255, 1]).unwrap();
    std::fs::write(right.join("中文.bin"), [0, 254, 1]).unwrap();
    assert_eq!(invoke(&peer, "fs_entry_kind", json!({"path": left})).await.unwrap(), "dir");
    assert_eq!(invoke(&peer, "fs_entry_kind", json!({"path": left.join("中文.bin")})).await.unwrap(), "file");
    let compare_args = |request| json!({"left": left, "right": right, "mode": "content", "request": request, "onProgress": {"$channel": 520}});
    let rows = invoke(&peer, "fs_compare_directories", compare_args(520)).await.unwrap();
    assert_eq!(rows[0]["status"], "different");
    assert!(client.channels.lock().iter().any(|c| c.id == 520 && c.data["compared"] == 1));
    let copy_args = |path: &str, overwrite, request| {
        json!({
            "left": left, "right": right, "request": request, "onProgress": {"$channel": request},
            "operations": [{"path": path, "action": "copyToRight", "overwrite": overwrite}]
        })
    };
    let failures = invoke(&peer, "fs_synchronize_directories", copy_args("中文.bin", false, 523)).await.unwrap();
    assert_eq!(failures[0]["path"], "中文.bin");
    assert_eq!(std::fs::read(right.join("中文.bin")).unwrap(), [0, 254, 1]);
    let failures = invoke(&peer, "fs_synchronize_directories", copy_args("中文.bin", true, 524)).await.unwrap();
    assert_eq!(failures, json!([]));
    let rows = invoke(&peer, "fs_compare_directories", compare_args(521)).await.unwrap();
    assert_eq!(rows[0]["status"], "equal");
    invoke(&peer, "cancel_request", json!({"id": 522})).await.unwrap();
    let error = invoke(&peer, "fs_compare_directories", compare_args(522)).await.unwrap_err();
    assert_eq!(error.kind, ide_core::error::ErrorKind::Cancelled);
    let error = invoke(&peer, "fs_synchronize_directories", copy_args("../escape", true, 525)).await.unwrap_err();
    assert_eq!(error.kind, ide_core::error::ErrorKind::InvalidInput);

    // Edit and save a document.
    let file = project.join("src/main.py");
    let doc = invoke(&peer, "doc_open", json!({ "path": file })).await.unwrap();
    let id = doc["id"].clone();
    let version = doc["version"].as_u64().unwrap();
    let changes = json!({ "changes": [{ "from": 16, "to": 16, "insert": "print('more')\n" }] });
    invoke(&peer, "doc_edit", json!({ "doc": id, "baseVersion": version, "changes": changes })).await.unwrap();
    invoke(&peer, "doc_save", json!({ "doc": id })).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "print('needle')\nprint('more')\n");

    let outside = tmp.path().join("outside.txt");
    std::fs::write(&outside, "original\n").unwrap();
    let external = invoke(&peer, "doc_open", json!({ "path": outside })).await.unwrap();
    std::fs::write(&outside, "external change\n").unwrap();
    invoke(&peer, "doc_sync_from_disk", json!({})).await.unwrap();
    let snapshot = invoke(&peer, "doc_snapshot", json!({ "doc": external["id"] })).await.unwrap();
    assert_eq!(snapshot["text"], "external change\n");

    // Commands shared with the desktop shell (camelCase argument names, as Tauri takes them).
    invoke(&peer, "doc_set_line_ending", json!({ "doc": id, "lineEnding": "crLf" })).await.unwrap();
    invoke(&peer, "doc_save", json!({ "doc": id })).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "print('needle')\r\nprint('more')\r\n");
    let settings = invoke(
        &peer,
        "settings_set",
        json!({ "scope": "project", "key": "deployment.autoUpload",
        "value": "\"always\"" }),
    )
    .await
    .unwrap();
    assert_eq!(settings["deployment"]["autoUpload"], "always");
    assert!(std::fs::read_to_string(project.join(".openidea/settings.toml")).unwrap().contains("autoUpload"));
    invoke(&peer, "vcs_init", json!({ "dir": project })).await.unwrap();
    until("git repository", || project.join(".git").is_dir()).await;

    // Real project-host ignore writes travel through the remote command dispatcher.
    assert!(Dispatcher::standard().commands().contains(&"vcs_add_to_ignore"));
    let ignore_root = dunce::canonicalize(&project).unwrap();
    // Not `.tmp`: a machine's global excludes file (often `*.tmp`) already
    // ignores those, so the backend never writes the entry anywhere.
    for (name, destination) in [("shared.ignore-me", "gitignore"), ("private.ignore-me", "localExclude")] {
        let path = ignore_root.join(name);
        std::fs::write(&path, "temporary").unwrap();
        invoke(&peer, "vcs_add_to_ignore", json!({ "paths": [path], "destination": destination })).await.unwrap();
        let entries = invoke(&peer, "fs_read_dir", json!({ "path": ignore_root })).await.unwrap();
        let entry = entries.as_array().unwrap().iter().find(|e| e["name"] == name).unwrap();
        assert_eq!(entry["ignored"], true);
        assert_eq!(entry["excluded"], false);
    }
    assert!(std::fs::read_to_string(project.join(".gitignore")).unwrap().contains("/shared.ignore-me"));
    assert!(std::fs::read_to_string(project.join(".git/info/exclude")).unwrap().contains("/private.ignore-me"));
    let outside = tmp.path().join("outside.ignore-me");
    std::fs::write(&outside, "keep").unwrap();
    assert!(
        invoke(&peer, "vcs_add_to_ignore", json!({ "paths": [outside], "destination": "gitignore" })).await.is_err()
    );

    // Unknown commands and bad arguments come back as IdeErrors.
    let e = invoke(&peer, "window_minimize", json!({})).await.unwrap_err();
    assert!(e.message.contains("not available remotely"), "{e:?}");
    let e = invoke(&peer, "doc_save", json!({ "doc": "nope" })).await.unwrap_err();
    assert_eq!(e.kind, ide_core::error::ErrorKind::InvalidInput, "{e:?}");


}

trait EventType {
    fn event_type(&self) -> String;
}

impl EventType for EventMessage {
    fn event_type(&self) -> String {
        serde_json::to_value(&self.event).unwrap()["type"].as_str().unwrap_or_default().to_owned()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn properties_conversion_through_remote_dispatch_without_a_remote_host() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("properties-project");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("messages.properties");
    std::fs::write(&path, r"value=\u4F60\u597D\uD83D\uDE00!").unwrap();
    let peer_slot = Arc::new(OnceLock::new());
    let host = Arc::new(Host::new(common::host_config(tmp.path())));
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    let (sr, sw) = tokio::io::split(server_io);
    tokio::spawn(rpc::serve(host, Dispatcher::standard(), peer_slot, sr, sw));
    let (cr, cw) = tokio::io::split(client_io);
    let peer = Peer::connect(cr, cw, Arc::new(Client::default()));
    invoke(&peer, "open_project", json!({"path":root})).await.unwrap();
    let settings = invoke(&peer, "settings_get", json!({})).await.unwrap();
    assert_eq!(settings["editor"]["encodings"]["nativeToAscii"], false);
    let opened = invoke(&peer, "doc_open", json!({"path":path})).await.unwrap();
    let doc = opened["id"].clone();
    invoke(&peer, "settings_set", json!({"scope":"project", "key":"editor.encodings.nativeToAscii", "value":"true"}))
        .await
        .unwrap();
    let mut snap = Value::Null;
    for _ in 0..500 {
        snap = invoke(&peer, "doc_snapshot", json!({"doc":doc})).await.unwrap();
        if snap["text"] == "value=你好😀!" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(snap["text"], "value=你好😀!");
    assert_eq!(snap["dirty"], false);
    invoke(
        &peer,
        "doc_edit",
        json!({"doc":doc, "baseVersion":snap["version"],
        "changes":{"changes":[{"from":10,"to":11,"insert":"界"}]}}),
    )
    .await
    .unwrap();
    invoke(&peer, "doc_save", json!({"doc":doc})).await.unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), r"value=\u4F60\u597D\uD83D\uDE00\u754C");
    invoke(&peer, "doc_set_encoding", json!({"doc":doc,"encoding":"utf-8","reload":true})).await.unwrap();
    let reloaded = invoke(&peer, "doc_snapshot", json!({"doc":doc})).await.unwrap();
    assert_eq!(reloaded["text"], "value=你好😀界");
    assert_eq!(reloaded["dirty"], false);
    invoke(&peer, "close_project", json!({})).await.unwrap();
    peer.kill();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renames_a_branch_with_the_clients_argument_names() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("repo");
    std::fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").args(args).current_dir(&root).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(root.join("a.txt"), "a\n").unwrap();
    git(&["add", "."]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "init"]);
    git(&["branch", "feature"]);
    let peer_slot = Arc::new(OnceLock::new());
    let host = Arc::new(Host::new(common::host_config(tmp.path())));
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    let (sr, sw) = tokio::io::split(server_io);
    tokio::spawn(rpc::serve(host, Dispatcher::standard(), peer_slot, sr, sw));
    let (cr, cw) = tokio::io::split(client_io);
    let peer = Peer::connect(cr, cw, Arc::new(Client::default()));
    invoke(&peer, "open_project", json!({"path": root})).await.unwrap();
    invoke(&peer, "project_trust_set", json!({"path": root, "trusted": true, "folder": false})).await.unwrap();
    // The argument names the desktop client sends (`vcsRenameBranch` in src/bindings.ts).
    invoke(
        &peer,
        "vcs_rename_branch",
        json!({"repo": null, "from": "feature", "to": "renamed", "unsetUpstream": false}),
    )
    .await
    .unwrap();
    assert_eq!(
        git(&["branch", "--format=%(refname:short)", "--list"]).lines().collect::<Vec<_>>(),
        ["main", "renamed"]
    );
    invoke(&peer, "close_project", json!({})).await.unwrap();
    peer.kill();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_scoped_client_only_reaches_its_own_windows() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("demo");
    std::fs::create_dir_all(&project).unwrap();
    let peer_slot = Arc::new(OnceLock::new());
    let sink_peer = peer_slot.clone();
    let host = Arc::new(Host::new(HostConfig {
        sink_for: Box::new(move |w| rpc::event_sink(sink_peer.clone(), Some(w.to_owned()))),
        ..common::host_config(tmp.path())
    }));
    // A window of the desktop itself.
    host.open_project("main", &project).unwrap();
    let (client_io, server_io) = tokio::io::duplex(1 << 16);
    let (sr, sw) = tokio::io::split(server_io);
    let scope = Some("mobile-abc-".to_owned());
    tokio::spawn(rpc::serve_scoped(host.clone(), Dispatcher::standard(), peer_slot, sr, sw, scope));
    let (cr, cw) = tokio::io::split(client_io);
    let peer = Peer::connect(cr, cw, Arc::new(Client::default()));

    let call = |window: &str, cmd: &str, args: Value| Invoke { window: window.into(), cmd: cmd.into(), args };
    let denied = peer.request::<_, Value>("invoke", call("main", "project_current", json!({})), None).await;
    let denied = rpc::error_from_reply(denied.unwrap_err());
    assert_eq!(denied.kind, ide_core::error::ErrorKind::PermissionDenied, "{denied:?}");

    let own = call("mobile-abc-1", "open_project", json!({ "path": project }));
    let opened: Value = peer.request("invoke", own, None).await.unwrap();
    assert_eq!(opened["name"], "demo");
    assert!(host.project("main").is_ok(), "the desktop's window is untouched");
}

/// A paired phone's window on a remote project the desktop is connected to: the desktop forwards
/// the phone's calls in the phone's own window, which joins the server's project, and the server
/// tells each window what the other did.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_second_client_window_joins_the_servers_project() {
    const PHONE: &str = "mobile-0123456789ab-main";
    let tmp = tempfile::tempdir().unwrap();
    let project = dunce::canonicalize(tmp.path()).unwrap().join("demo");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("a.txt"), "hello\n").unwrap();
    let peer_slot = Arc::new(OnceLock::new());
    let sink_peer = peer_slot.clone();
    let host = Arc::new(Host::new(HostConfig {
        sink_for: Box::new(move |w| rpc::event_sink(sink_peer.clone(), Some(w.to_owned()))),
        ..common::host_config(&tmp.path().join("server"))
    }));
    host.trust.decide(&project, true, false).unwrap();
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    let (sr, sw) = tokio::io::split(server_io);
    tokio::spawn(rpc::serve(host.clone(), Dispatcher::standard(), peer_slot, sr, sw));
    let (cr, cw) = tokio::io::split(client_io);
    let client = Arc::new(Client::default());
    let peer = Peer::connect(cr, cw, client.clone());
    let invoke_in = |window: &str, cmd: &str, args: Value| {
        let call = Invoke { window: window.into(), cmd: cmd.into(), args };
        let peer = peer.clone();
        async move { peer.request::<_, Value>("invoke", call, None).await.map_err(rpc::error_from_reply) }
    };

    invoke_in("main", "open_project", json!({ "path": project })).await.unwrap();
    invoke_in(PHONE, "open_project", json!({ "path": project })).await.unwrap();
    assert!(Arc::ptr_eq(&host.project("main").unwrap(), &host.project(PHONE).unwrap()));

    // The phone's edit reaches the desktop's window as a patch, and not the phone's.
    let doc = invoke_in(PHONE, "doc_open", json!({ "path": project.join("a.txt") })).await.unwrap();
    let edit = json!({ "doc": doc["id"], "baseVersion": doc["version"], "changes": { "changes": [{ "from": 0, "to": 0, "insert": "phone: " }] } });
    invoke_in(PHONE, "doc_edit", edit).await.unwrap();
    until("the patch in the desktop's window", || {
        client
            .events
            .lock()
            .iter()
            .any(|m| m.window.as_deref() == Some("main") && matches!(m.event, ide_core::IdeEvent::DocPatched { .. }))
    })
    .await;
    assert!(
        !client
            .events
            .lock()
            .iter()
            .any(|m| m.window.as_deref() == Some(PHONE) && matches!(m.event, ide_core::IdeEvent::DocPatched { .. })),
        "the phone already shows its own edit"
    );

    // The phone leaving keeps the desktop's project open.
    invoke_in(PHONE, "close_project", json!({})).await.unwrap();
    assert!(host.project(PHONE).is_err());
    let text = invoke_in("main", "doc_open", json!({ "path": project.join("a.txt") })).await.unwrap();
    assert_eq!(text["text"], "phone: hello\n");
}

/// A remote window adds, imports and removes custom agents on the host that runs them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn custom_agents_are_saved_on_the_project_host() {
    use ide_ssh::secrets::testing::{files_containing, use_memory_store};

    use_memory_store();
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("demo");
    std::fs::create_dir_all(&project).unwrap();
    let slot = Arc::new(OnceLock::new());
    let sink_slot = slot.clone();
    let config = HostConfig {
        sink_for: Box::new(move |w| rpc::event_sink(sink_slot.clone(), Some(w.to_owned()))),
        ..common::host_config(tmp.path())
    };
    let agents_dir = config.config_dir.join("agents");
    let host = Arc::new(Host::new(config));
    let (client_io, server_io) = tokio::io::duplex(1 << 20);
    let (sr, sw) = tokio::io::split(server_io);
    tokio::spawn(rpc::serve(host.clone(), Dispatcher::standard(), slot, sr, sw));
    let (cr, cw) = tokio::io::split(client_io);
    let peer = Peer::connect(cr, cw, Arc::new(Client::default()));
    invoke(&peer, "open_project", json!({ "path": project })).await.unwrap();

    let secret = "test-custom-agent-value";
    let save = json!({ "input": { "id": "mine", "name": "Mine", "command": "/opt/mine", "env": { "TOKEN": secret } } });
    let import = json!({
        "text": json!({ "agent_servers": { "Other": { "command": "/opt/other", "env": { "TOKEN": secret } } } }).to_string()
    });
    for (cmd, args) in [
        ("agent_custom_save", save.clone()),
        ("agent_custom_import", import.clone()),
        ("agent_custom_remove", json!({ "id": "mine" })),
    ] {
        let error = invoke(&peer, cmd, args).await.unwrap_err();
        assert!(error.message.contains("Restricted Mode"), "{cmd}: {error:?}");
    }

    invoke(&peer, "project_trust_set", json!({ "path": project, "trusted": true, "folder": false })).await.unwrap();
    let (first, second) =
        tokio::join!(invoke(&peer, "agent_custom_save", save.clone()), invoke(&peer, "agent_custom_save", save));
    let duplicate = match (first, second) {
        (Ok(_), Err(error)) | (Err(error), Ok(_)) => error,
        (first, second) => panic!("expected one save and one duplicate error: {first:?}, {second:?}"),
    };
    assert!(duplicate.message.contains("already a custom agent"));
    let outcomes = invoke(&peer, "agent_custom_import", import).await.unwrap();
    assert_eq!(outcomes[0]["saved"], true);
    let providers = invoke(&peer, "agent_providers", json!({})).await.unwrap();
    for command in ["/opt/mine", "/opt/other"] {
        assert!(providers.as_array().unwrap().iter().any(|p| p["program"] == command && p["env"]["TOKEN"] == secret));
    }
    assert!(files_containing(tmp.path(), secret).is_empty());

    assert!(agents_dir.join("mine.toml").is_file());
    invoke(&peer, "agent_custom_remove", json!({ "id": "mine" })).await.unwrap();
    assert!(!agents_dir.join("mine.toml").exists());
    invoke(&peer, "agent_custom_remove", json!({ "id": "other" })).await.unwrap();
    assert!(host.agent_secrets.keys("agent/").is_empty());
    invoke(&peer, "close_project", json!({})).await.unwrap();
    peer.kill();
}

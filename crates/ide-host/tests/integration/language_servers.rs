//! 语言服务器配置解析：语言定义文件里的服务器段能进到配置里，也能按工作区根标记挑出候选。

use ide_core::LanguageId;

#[test]
fn language_definitions_keep_their_declared_servers() {
    let registry = ide_host::language::LanguageRegistry::load(None).unwrap();
    let go = registry.get(&LanguageId::new("go")).unwrap();
    assert_eq!(go.language_servers.len(), 1, "go.toml 只声明 gopls 一个服务器");
    assert_eq!(go.language_servers[0].name, "gopls");
    assert_eq!(go.language_servers[0].command, "gopls");
    assert_eq!(go.language_servers[0].root_markers, vec!["go.work".to_string(), "go.mod".to_string()]);

    // 界面语言信息里的名单来自同一份定义，不是空列表。
    let info = ide_host::language::LanguageInfo::from(&go);
    assert_eq!(info.language_servers, vec!["gopls".to_string()]);
}

#[test]
fn the_picked_server_matches_the_workspace_root_markers() {
    let registry = ide_host::language::LanguageRegistry::load(None).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    std::fs::write(root.join("go.mod"), "module example\n").unwrap();

    // 工作区里有 go.mod：Go 选出唯一候选 gopls。
    let picked = registry.language_servers(&LanguageId::new("go"), root);
    assert_eq!(picked.len(), 1, "Go 的候选服务器唯一: {picked:?}");
    assert_eq!(picked[0].name, "gopls");

    // TypeScript 的首选服务器在 tsconfig.json 的工作区里排在备选之前，
    // 而要求 ESLint 配置的服务器被排除。
    std::fs::write(root.join("tsconfig.json"), "{}\n").unwrap();
    let picked = registry.language_servers(&LanguageId::new("typescript"), root);
    let names: Vec<&str> = picked.iter().map(|server| server.name.as_str()).collect();
    assert_eq!(names.first(), Some(&"vtsls"), "首选服务器在前: {names:?}");
    assert!(names.contains(&"typescript-language-server"), "备选服务器仍在候选里: {names:?}");
    assert!(!names.contains(&"eslint"), "缺少 ESLint 配置时不启用该服务器: {names:?}");

    // 没有 tsconfig.json 时，要求根标记的服务器被排除。
    let bare = tempfile::tempdir().unwrap();
    let picked = registry.language_servers(&LanguageId::new("typescript"), bare.path());
    let names: Vec<&str> = picked.iter().map(|server| server.name.as_str()).collect();
    assert!(!names.contains(&"eslint"), "缺少 ESLint 配置时不启用该服务器: {names:?}");
}

#[test]
fn a_language_without_servers_has_no_candidates() {
    let registry = ide_host::language::LanguageRegistry::load(None).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let picked = registry.language_servers(&LanguageId::new("plaintext"), tmp.path());
    assert!(picked.is_empty(), "没有声明服务器的语言没有候选: {picked:?}");

    let picked = registry.language_servers(&LanguageId::new("no-such-language"), tmp.path());
    assert!(picked.is_empty(), "没有这种语言时没有候选: {picked:?}");
}

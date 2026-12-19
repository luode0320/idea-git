use crate::language::{LanguageConfig, LanguageServerConfig};
use ide_core::settings::{FileSettings, FileTypeAssociation};
use ide_core::{IdeError, IdeResult, LanguageId};
use ide_lsp::servers::select_servers;
use parking_lot::RwLock;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Built-in definitions, embedded at compile time. Add new languages here.
const BUILTIN: &[(&str, &str)] = &[
    ("arduino", include_str!("../../../../languages/arduino.toml")),
    ("arkts", include_str!("../../../../languages/arkts.toml")),
    ("asciidoc", include_str!("../../../../languages/asciidoc.toml")),
    ("astro", include_str!("../../../../languages/astro.toml")),
    ("asm", include_str!("../../../../languages/asm.toml")),
    ("axaml", include_str!("../../../../languages/axaml.toml")),
    ("bat", include_str!("../../../../languages/bat.toml")),
    ("blade", include_str!("../../../../languages/blade.toml")),
    ("c", include_str!("../../../../languages/c.toml")),
    ("clojure", include_str!("../../../../languages/clojure.toml")),
    ("cmake", include_str!("../../../../languages/cmake.toml")),
    ("cpp", include_str!("../../../../languages/cpp.toml")),
    ("csharp", include_str!("../../../../languages/csharp.toml")),
    ("css", include_str!("../../../../languages/css.toml")),
    ("d", include_str!("../../../../languages/d.toml")),
    ("dart", include_str!("../../../../languages/dart.toml")),
    ("diff", include_str!("../../../../languages/diff.toml")),
    ("django-html", include_str!("../../../../languages/django-html.toml")),
    ("dockerfile", include_str!("../../../../languages/dockerfile.toml")),
    ("dotenv", include_str!("../../../../languages/dotenv.toml")),
    ("elixir", include_str!("../../../../languages/elixir.toml")),
    ("erb", include_str!("../../../../languages/erb.toml")),
    ("erlang", include_str!("../../../../languages/erlang.toml")),
    ("freemarker", include_str!("../../../../languages/freemarker.toml")),
    ("fsharp", include_str!("../../../../languages/fsharp.toml")),
    ("fsharp-signature", include_str!("../../../../languages/fsharp-signature.toml")),
    ("gitattributes", include_str!("../../../../languages/gitattributes.toml")),
    ("gdscript", include_str!("../../../../languages/gdscript.toml")),
    ("gdshader", include_str!("../../../../languages/gdshader.toml")),
    ("go", include_str!("../../../../languages/go.toml")),
    ("gotmpl", include_str!("../../../../languages/gotmpl.toml")),
    ("gherkin", include_str!("../../../../languages/gherkin.toml")),
    ("gomod", include_str!("../../../../languages/gomod.toml")),
    ("gowork", include_str!("../../../../languages/gowork.toml")),
    ("godot-resource", include_str!("../../../../languages/godot-resource.toml")),
    ("graphql", include_str!("../../../../languages/graphql.toml")),
    ("groovy", include_str!("../../../../languages/groovy.toml")),
    ("haskell", include_str!("../../../../languages/haskell.toml")),
    ("hcl", include_str!("../../../../languages/hcl.toml")),
    ("helm-template", include_str!("../../../../languages/helm-template.toml")),
    ("hlsl", include_str!("../../../../languages/hlsl.toml")),
    ("html", include_str!("../../../../languages/html.toml")),
    ("http", include_str!("../../../../languages/http.toml")),
    ("ignore", include_str!("../../../../languages/ignore.toml")),
    ("ini", include_str!("../../../../languages/ini.toml")),
    ("java", include_str!("../../../../languages/java.toml")),
    ("jinja", include_str!("../../../../languages/jinja.toml")),
    ("jinja-html", include_str!("../../../../languages/jinja-html.toml")),
    ("javascript", include_str!("../../../../languages/javascript.toml")),
    ("javascriptreact", include_str!("../../../../languages/javascriptreact.toml")),
    ("json", include_str!("../../../../languages/json.toml")),
    ("jsonc", include_str!("../../../../languages/jsonc.toml")),
    ("jsp", include_str!("../../../../languages/jsp.toml")),
    ("julia", include_str!("../../../../languages/julia.toml")),
    ("kotlin", include_str!("../../../../languages/kotlin.toml")),
    ("latex", include_str!("../../../../languages/latex.toml")),
    ("less", include_str!("../../../../languages/less.toml")),
    ("log", include_str!("../../../../languages/log.toml")),
    ("lua", include_str!("../../../../languages/lua.toml")),
    ("makefile", include_str!("../../../../languages/makefile.toml")),
    ("markdown", include_str!("../../../../languages/markdown.toml")),
    ("mdx", include_str!("../../../../languages/mdx.toml")),
    ("nix", include_str!("../../../../languages/nix.toml")),
    ("objective-c", include_str!("../../../../languages/objective-c.toml")),
    ("objective-cpp", include_str!("../../../../languages/objective-cpp.toml")),
    ("ocaml", include_str!("../../../../languages/ocaml.toml")),
    ("ocaml-interface", include_str!("../../../../languages/ocaml-interface.toml")),
    ("odin", include_str!("../../../../languages/odin.toml")),
    ("perl", include_str!("../../../../languages/perl.toml")),
    ("php", include_str!("../../../../languages/php.toml")),
    ("plaintext", include_str!("../../../../languages/plaintext.toml")),
    ("powershell", include_str!("../../../../languages/powershell.toml")),
    ("prisma", include_str!("../../../../languages/prisma.toml")),
    ("properties", include_str!("../../../../languages/properties.toml")),
    ("proto", include_str!("../../../../languages/proto.toml")),
    ("python", include_str!("../../../../languages/python.toml")),
    ("r", include_str!("../../../../languages/r.toml")),
    ("razor", include_str!("../../../../languages/razor.toml")),
    ("restructuredtext", include_str!("../../../../languages/restructuredtext.toml")),
    ("ruby", include_str!("../../../../languages/ruby.toml")),
    ("rust", include_str!("../../../../languages/rust.toml")),
    ("sass", include_str!("../../../../languages/sass.toml")),
    ("scala", include_str!("../../../../languages/scala.toml")),
    ("scss", include_str!("../../../../languages/scss.toml")),
    ("shaderlab", include_str!("../../../../languages/shaderlab.toml")),
    ("shellscript", include_str!("../../../../languages/shellscript.toml")),
    ("slint", include_str!("../../../../languages/slint.toml")),
    ("sql", include_str!("../../../../languages/sql.toml")),
    ("svelte", include_str!("../../../../languages/svelte.toml")),
    ("strings", include_str!("../../../../languages/strings.toml")),
    ("swift", include_str!("../../../../languages/swift.toml")),
    ("t4", include_str!("../../../../languages/t4.toml")),
    ("terraform", include_str!("../../../../languages/terraform.toml")),
    ("terraform-vars", include_str!("../../../../languages/terraform-vars.toml")),
    ("textproto", include_str!("../../../../languages/textproto.toml")),
    ("toml", include_str!("../../../../languages/toml.toml")),
    ("twig", include_str!("../../../../languages/twig.toml")),
    ("typescript", include_str!("../../../../languages/typescript.toml")),
    ("typescriptreact", include_str!("../../../../languages/typescriptreact.toml")),
    ("typst", include_str!("../../../../languages/typst.toml")),
    ("vue", include_str!("../../../../languages/vue.toml")),
    ("wgsl", include_str!("../../../../languages/wgsl.toml")),
    ("xcconfig", include_str!("../../../../languages/xcconfig.toml")),
    ("xml", include_str!("../../../../languages/xml.toml")),
    ("unity-yaml", include_str!("../../../../languages/unity-yaml.toml")),
    ("yaml", include_str!("../../../../languages/yaml.toml")),
    ("zig", include_str!("../../../../languages/zig.toml")),
];

pub struct LanguageRegistry {
    /// Built-in definitions and the user's `languages/*.toml`.
    base: Vec<LanguageConfig>,
    state: RwLock<Arc<State>>,
    file_types: RwLock<FileTypes>,
}

/// The effective definitions and their lookup tables (the user's file types applied).
struct State {
    languages: Vec<LanguageConfig>,
    tables: Tables,
}

/// The user's file type associations (Settings › Editor › File Types) and
/// per-file overrides (Override File Type), resolved for one project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileTypes {
    /// Language id → patterns added to / removed from its definition.
    pub associations: BTreeMap<String, FileTypeAssociation>,
    /// Absolute path → language id.
    pub overrides: HashMap<PathBuf, LanguageId>,
}

impl FileTypes {
    /// From `files.fileTypes` / `files.fileTypeOverrides`; relative override paths resolve against `root`.
    pub fn from_settings(files: &FileSettings, root: Option<&Path>) -> Self {
        let overrides = files
            .file_type_overrides
            .iter()
            .filter(|(_, lang)| !lang.trim().is_empty())
            .filter_map(|(path, lang)| {
                let p = Path::new(path.as_str());
                let abs = if p.is_absolute() { p.to_path_buf() } else { root?.join(p) };
                Some((abs, LanguageId::new(lang.trim())))
            })
            .collect();
        Self { associations: files.file_types.clone(), overrides }
    }
}

#[derive(Default)]
struct Tables {
    by_ext: HashMap<String, usize>,
    by_name: HashMap<String, usize>,
    /// File-name patterns with wildcards, e.g. `Dockerfile.*`, `tsconfig.*.json`; the user's first.
    name_globs: Vec<(String, usize)>,
    /// Interpreter names of user hashbang patterns.
    hashbangs: Vec<(String, usize)>,
    first_line: Vec<(regex_lite::Regex, usize)>,
    overrides: HashMap<PathBuf, usize>,
    /// Extensions the user's File Types associate.
    user_exts: HashSet<String>,
}

/// How a file name pattern is looked up.
enum Pattern<'a> {
    /// `*.ext` (lower-cased).
    Ext(String),
    Name(&'a str),
    Glob(&'a str),
}

fn classify(pattern: &str) -> Pattern<'_> {
    let wild = |s: &str| s.contains(['*', '?']);
    match pattern.strip_prefix("*.") {
        Some(ext) if !ext.is_empty() && !wild(ext) => Pattern::Ext(ext.to_ascii_lowercase()),
        _ if wild(pattern) => Pattern::Glob(pattern),
        _ => Pattern::Name(pattern),
    }
}

impl Tables {
    fn build(languages: &[LanguageConfig], file_types: &FileTypes) -> Self {
        let mut t = Tables::default();
        let index_of = |id: &str| languages.iter().position(|l| l.id.as_str() == id);
        let removed = |l: &LanguageConfig, pattern: &str| {
            file_types.associations.get(l.id.as_str()).is_some_and(|a| {
                a.removed_patterns.iter().any(|r| r.trim() == pattern || r.trim().eq_ignore_ascii_case(pattern))
            })
        };
        let mut builtin_globs = Vec::new();
        for (i, l) in languages.iter().enumerate() {
            for ext in &l.extensions {
                if !removed(l, &format!("*.{ext}")) {
                    t.by_ext.insert(ext.to_ascii_lowercase(), i);
                }
            }
            for name in l.filenames.iter().filter(|n| !removed(l, n)) {
                if name.contains(['*', '?']) {
                    builtin_globs.push((name.clone(), i));
                } else {
                    t.by_name.insert(name.clone(), i);
                }
            }
            if let Some(pattern) = l.first_line.as_deref() {
                match regex_lite::Regex::new(pattern) {
                    Ok(re) => t.first_line.push((re, i)),
                    Err(e) => tracing::warn!("language {}: invalid first-line pattern: {e}", l.id),
                }
            }
        }
        // The user's patterns win over the definitions'.
        let mut user_globs = Vec::new();
        for (id, assoc) in &file_types.associations {
            let Some(i) = index_of(id) else { continue };
            for pattern in assoc.patterns.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
                match classify(pattern) {
                    Pattern::Ext(ext) => {
                        t.user_exts.insert(ext.clone());
                        t.by_ext.insert(ext, i);
                    }
                    Pattern::Name(name) => {
                        t.by_name.insert(name.to_owned(), i);
                    }
                    Pattern::Glob(glob) => user_globs.push((glob.to_owned(), i)),
                }
            }
            for h in assoc.hashbangs.iter().map(|h| h.trim()).filter(|h| !h.is_empty()) {
                t.hashbangs.push((h.to_owned(), i));
            }
        }
        // More specific (longer) patterns first: `tsconfig.*.json` before `*.json`-like ones.
        user_globs.sort_by_key(|(p, _): &(String, usize)| std::cmp::Reverse(p.len()));
        builtin_globs.sort_by_key(|(p, _): &(String, usize)| std::cmp::Reverse(p.len()));
        t.name_globs = user_globs.into_iter().chain(builtin_globs).collect();
        t.overrides =
            file_types.overrides.iter().filter_map(|(p, id)| Some((p.clone(), index_of(id.as_str())?))).collect();
        t
    }
}

/// Whether the `#!` line runs `interpreter` (`#!/usr/bin/env node`, `#!/bin/node -x` for `node`).
fn hashbang_runs(line: &str, interpreter: &str) -> bool {
    let Some(rest) = line.strip_prefix("#!") else { return false };
    rest.split(|c: char| c.is_whitespace() || c == '/').any(|token| token == interpreter)
}

impl LanguageRegistry {
    /// Loads the built-in definitions plus `*.toml` overrides from `user_dir`
    /// (a user file with the same `id` replaces the built-in one).
    pub fn load(user_dir: Option<&Path>) -> IdeResult<Self> {
        let mut configs = Vec::new();
        for (name, src) in BUILTIN {
            configs.push(parse(src).map_err(|e| IdeError::internal(format!("languages/{name}.toml: {e}")))?);
        }
        if let Some(dir) = user_dir.filter(|d| d.is_dir()) {
            for entry in std::fs::read_dir(dir)?.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "toml") {
                    match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| parse(&s)) {
                        Ok(cfg) => configs.push(cfg),
                        Err(e) => tracing::warn!("ignoring {}: {e}", path.display()),
                    }
                }
            }
        }
        Ok(Self::from_configs(configs))
    }

    /// Builds a registry from explicit configs; later entries override earlier ones by id.
    pub fn from_configs(configs: Vec<LanguageConfig>) -> Self {
        let mut languages: Vec<LanguageConfig> = Vec::new();
        for cfg in configs {
            match languages.iter_mut().find(|l| l.id == cfg.id) {
                Some(existing) => *existing = cfg,
                None => languages.push(cfg),
            }
        }
        let tables = Tables::build(&languages, &FileTypes::default());
        let state = State { languages: languages.clone(), tables };
        Self { base: languages, state: RwLock::new(Arc::new(state)), file_types: RwLock::default() }
    }

    /// A registry with the same definitions and no user file types (one per project).
    pub fn fork(&self) -> Self {
        Self::from_configs(self.base.clone())
    }

    /// The current effective state.
    fn state(&self) -> Arc<State> {
        self.state.read().clone()
    }

    fn build(&self, file_types: &FileTypes) -> State {
        let languages = self.base.clone();
        let tables = Tables::build(&languages, file_types);
        State { languages, tables }
    }

    /// A copy with the same definitions and file types (to compare detection before / after a change).
    pub fn snapshot(&self) -> Self {
        let copy = self.fork();
        copy.set_file_types(self.file_types.read().clone());
        copy
    }

    /// Applies the user's file types; returns whether they changed.
    pub fn set_file_types(&self, file_types: FileTypes) -> bool {
        let mut current = self.file_types.write();
        if *current == file_types {
            return false;
        }
        let state = self.build(&file_types);
        *self.state.write() = Arc::new(state);
        *current = file_types;
        true
    }

    /// Built-in and user definitions.
    pub fn all(&self) -> Vec<LanguageConfig> {
        self.state().languages.clone()
    }

    pub fn get(&self, id: &LanguageId) -> Option<LanguageConfig> {
        self.state().languages.iter().find(|l| &l.id == id).cloned()
    }

    /// The language servers that serve `language` in the project at `root`:
    /// the declared ones whose root markers match there, preferred first.
    ///
    /// [参数] language：语言标识；root：工作区根目录。
    /// [返回] Vec<LanguageServerConfig>：候选服务器，按优先次序排列。
    /// 最近修改时间：2026-12-18 03:18:40 新增按语言与根标记挑选语言服务器。
    pub fn language_servers(&self, language: &LanguageId, root: &Path) -> Vec<LanguageServerConfig> {
        let state = self.state();
        let Some(config) = state.languages.iter().find(|l| &l.id == language) else {
            return Vec::new();
        };
        // 1. 根标记命中的数量决定次序：命中更多的服务器更贴合这个工作区。
        let hits = |server: &LanguageServerConfig| {
            server.root_markers.iter().filter(|marker| crate::language::markers::has_marker(root, marker)).count()
        };
        select_servers(&config.language_servers, hits).into_iter().cloned().collect()
    }

    /// The `framework-ui-modes` mode of a `language` file at `path`: the first
    /// whose root marker is in a directory above it, up to `project_root` (any
    /// directory without one: loose files). `None` keeps the language's own
    /// `ui-mode`.
    pub fn framework_ui_mode(&self, language: &LanguageId, path: &Path, project_root: Option<&Path>) -> Option<String> {
        let state = self.state();
        let cfg = state.languages.iter().find(|l| &l.id == language)?;
        let path = &*crate::language::project_spelling(path, |p| project_root.is_none_or(|root| p.starts_with(root)));
        cfg.framework_ui_modes
            .iter()
            .find(|f| crate::language::marked_root(project_root, path, &f.root_markers).is_some())
            .map(|f| f.ui_mode.clone())
    }

    /// Creating or removing `path` can change a file's `framework_ui_mode` or its
    /// language (`framework-files`): it is a framework's root marker.
    pub fn is_framework_marker(&self, path: &Path) -> bool {
        let state = self.state();
        let modes = state.languages.iter().flat_map(|l| &l.framework_ui_modes).map(|f| &f.root_markers);
        let files = state.languages.iter().flat_map(|l| &l.framework_files);
        let files = files.flat_map(|f| [&f.root_markers, &f.exclude_markers]);
        modes.chain(files).flatten().any(|m| crate::language::markers::is_marker_path(path, m))
    }

    /// Editing `path` in place can change a file's language: a `framework-files` marker
    /// that reads its content (`requirements*.txt::flask`).
    pub fn is_content_marker(&self, path: &Path) -> bool {
        let state = self.state();
        let files = state.languages.iter().flat_map(|l| &l.framework_files);
        files
            .flat_map(|f| f.root_markers.iter().chain(&f.exclude_markers))
            .any(|m| m.contains("::") && crate::language::markers::is_marker_path(path, m))
    }

    /// Detects by Override File Type, exact file name, then file-name pattern
    /// (`Dockerfile.*`), then extension (longest compound first, e.g. `d.ts`),
    /// then hashbang / first line and toolchain headers; falls back to plaintext. The user's patterns
    /// win over the definitions'.
    pub fn detect(&self, path: &Path, first_line: Option<&str>) -> LanguageId {
        let state = self.state();
        let (t, languages) = (&state.tables, &state.languages);
        if !t.overrides.is_empty()
            && let Some(&i) = t.overrides.get(path)
        {
            return languages[i].id.clone();
        }
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if let Some(&i) = t.by_name.get(file_name) {
            return languages[i].id.clone();
        }
        if let Some((_, i)) = t.name_globs.iter().find(|(p, _)| wildcard_match(p, file_name)) {
            return languages[*i].id.clone();
        }
        let user_ext = file_name
            .to_ascii_lowercase()
            .match_indices('.')
            .any(|(dot, _)| t.user_exts.contains(&file_name[dot + 1..].to_ascii_lowercase()));
        let framework_language = |root_marker_in_parent| {
            languages.iter().find(|l| {
                l.framework_files
                    .iter()
                    .filter(|f| !(user_ext && is_nearest(f)))
                    .any(|f| f.root_marker_in_parent == root_marker_in_parent && is_framework_file(f, path))
            })
        };
        if let Some(l) = framework_language(true).or_else(|| framework_language(false)) {
            return l.id.clone();
        }
        let lower = file_name.to_ascii_lowercase();
        let mut rest = lower.as_str();
        while let Some(dot) = rest.find('.') {
            rest = &rest[dot + 1..];
            if let Some(&i) = t.by_ext.get(rest) {
                return languages[i].id.clone();
            }
        }
        if let Some(line) = first_line {
            if let Some((_, i)) = t.hashbangs.iter().find(|(h, _)| hashbang_runs(line, h)) {
                return languages[*i].id.clone();
            }
            if let Some((_, i)) = t.first_line.iter().find(|(re, _)| re.is_match(line)) {
                return languages[*i].id.clone();
            }
        }
        if is_cpp_toolchain_header(path, file_name)
            && let Some(cpp) = languages.iter().find(|l| l.id.as_str() == "cpp")
        {
            return cpp.id.clone();
        }
        LanguageId::plain_text()
    }
}

fn is_cpp_toolchain_header(path: &Path, name: &str) -> bool {
    if name.is_empty() || !name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_') {
        return false;
    }
    let named = |dir: &Path, expected: &str| {
        dir.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.eq_ignore_ascii_case(expected))
    };
    path.ancestors().skip(1).any(|dir| {
        // libstdc++ and libc++ use include/c++; MSVC uses MSVC/<version>/include.
        (named(dir, "c++") && dir.parent().is_some_and(|parent| named(parent, "include")))
            || (named(dir, "include") && dir.parent().and_then(Path::parent).is_some_and(|p| named(p, "MSVC")))
    })
}

/// `path` has a listed extension and lies under a matching folder with a root marker.
fn is_framework_file(files: &crate::language::FrameworkFiles, path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else { return false };
    if !files.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)) {
        return false;
    }
    let mut folders =
        path.ancestors().skip(1).filter(|dir| dir.file_name().is_some_and(|name| name == files.folder.as_str()));
    if files.root_marker_in_parent {
        folders
            .filter_map(Path::parent)
            .any(|parent| crate::language::marked_root(Some(parent), parent, &files.root_markers).is_some())
    } else if is_nearest(files) {
        folders.next().is_some_and(|folder| nearest_declares(files, folder))
    } else {
        folders.next().is_some_and(|folder| crate::language::marked_root(None, folder, &files.root_markers).is_some())
    }
}

fn is_nearest(files: &crate::language::FrameworkFiles) -> bool {
    !files.exclude_markers.is_empty() || !files.stop_markers.is_empty()
}

/// The nearest directory from `folder` up with an exclude, root or stop marker has a root marker.
fn nearest_declares(files: &crate::language::FrameworkFiles, folder: &Path) -> bool {
    let home = std::env::home_dir();
    let has = |dir: &Path, markers: &[String]| markers.iter().any(|m| crate::language::markers::has_marker(dir, m));
    for dir in folder.ancestors().take_while(|dir| Some(*dir) != home.as_deref()) {
        if has(dir, &files.exclude_markers) {
            return false;
        }
        if has(dir, &files.root_markers) {
            return true;
        }
        if has(dir, &files.stop_markers) {
            return false;
        }
    }
    false
}

/// `*` matches any (possibly empty) run of characters, `?` exactly one; everything else is literal.
fn wildcard_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0, 0);
    // Position after the last `*` and the name position it is matched up to.
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi + 1, ni));
            pi += 1;
        } else if let Some((sp, sn)) = star {
            pi = sp;
            ni = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

fn parse(src: &str) -> Result<LanguageConfig, String> {
    toml::from_str(src).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// `name`s exported by `@codemirror/language-data` or built into `src/editor/core/cm/languages.ts`
    /// (the UI resolves `ui-mode` against these).
    const UI_MODES: &[&str] = &[
        "AsciiDoc",
        "Batch",
        "C",
        "C++",
        "CQL",
        "CSS",
        "Go",
        "Go Template",
        "HTML",
        "Java",
        "JavaScript",
        "Jinja",
        "Jinja HTML",
        "JSON",
        "JSX",
        "LESS",
        "Liquid",
        "MariaDB SQL",
        "Markdown",
        "MS SQL",
        "MySQL",
        "PHP",
        "PLSQL",
        "PostgreSQL",
        "Python",
        "Rust",
        "Sass",
        "SCSS",
        "SQL",
        "SQLite",
        "TSX",
        "TypeScript",
        "WebAssembly",
        "XML",
        "YAML",
        "APL",
        "PGP",
        "ASN.1",
        "Asterisk",
        "Brainfuck",
        "Cobol",
        "C#",
        "Django Template",
        "Clojure",
        "ClojureScript",
        "Closure Stylesheets (GSS)",
        "CMake",
        "CoffeeScript",
        "Common Lisp",
        "Cypher",
        "Cython",
        "Crystal",
        "D",
        "Dart",
        "diff",
        "Dockerfile",
        "DTD",
        "Dylan",
        "EBNF",
        "ECL",
        "edn",
        "Eiffel",
        "Elm",
        "Erlang",
        "Esper",
        "Factor",
        "FCL",
        "Forth",
        "Fortran",
        "F#",
        "Gas",
        "Gherkin",
        "Groovy",
        "Haskell",
        "Haxe",
        "Helm Template",
        "HLSL",
        "HXML",
        "HTTP",
        "IDL",
        "JSON-LD",
        "Julia",
        "Kotlin",
        "LiveScript",
        "Log",
        "Lua",
        "mIRC",
        "Mathematica",
        "Modelica",
        "MUMPS",
        "Mbox",
        "Nginx",
        "NSIS",
        "NTriples",
        "Objective-C",
        "Objective-C++",
        "OCaml",
        "Octave",
        "Oz",
        "Pascal",
        "Perl",
        "Pig",
        "PowerShell",
        "Properties files",
        "ProtoBuf",
        "Protobuf Text Format",
        "Pug",
        "Puppet",
        "Q",
        "R",
        "RPM Changes",
        "RPM Spec",
        "reStructuredText",
        "Ruby",
        "SAS",
        "Scala",
        "Scheme",
        "ShaderLab",
        "Shell",
        "Sieve",
        "Smalltalk",
        "Solr",
        "SML",
        "SPARQL",
        "Spreadsheet",
        "Squirrel",
        "Stylus",
        "Swift",
        "sTeX",
        "LaTeX",
        "SystemVerilog",
        "Tcl",
        "Textile",
        "TiddlyWiki",
        "Tiki wiki",
        "TOML",
        "Troff",
        "TTCN",
        "TTCN_CFG",
        "Turtle",
        "Typst",
        "Web IDL",
        "VB.NET",
        "VBScript",
        "Velocity",
        "Verilog",
        "VHDL",
        "XQuery",
        "Yacas",
        "Z80",
        "MscGen",
        "Xù",
        "MsGenny",
        "Vue",
        "Angular Template",
        "Angular TypeScript",
        "Thymeleaf",
        "ERB",
        "T4",
        "Blade",
        "Twig",
        "JSP",
        "Razor",
        "FreeMarker",
        "Astro",
        "GoMod",
    ];

    fn reg() -> LanguageRegistry {
        LanguageRegistry::load(None).unwrap()
    }

    fn detect(reg: &LanguageRegistry, path: &str) -> String {
        reg.detect(Path::new(path), None).0
    }

    #[test]
    fn builtins_parse_and_detect() {
        let reg = reg();
        assert_eq!(detect(&reg, "src/main.rs"), "rust");
        assert_eq!(detect(&reg, "a/b.TS"), "typescript");
        for path in ["guide.adoc", "guide.asciidoc", "GUIDE.ADOC"] {
            assert_eq!(detect(&reg, path), "asciidoc");
        }
        let asciidoc = reg.get(&LanguageId::new("asciidoc")).unwrap();
        assert_eq!(asciidoc.ui_mode.as_deref(), Some("AsciiDoc"));
        assert_eq!(asciidoc.line_comment.as_deref(), Some("//"));
        for path in ["guide.rst", "README.RST"] {
            assert_eq!(detect(&reg, path), "restructuredtext");
        }
        let rst = reg.get(&LanguageId::new("restructuredtext")).unwrap();
        assert_eq!(rst.ui_mode.as_deref(), Some("reStructuredText"));
        assert_eq!(rst.line_comment.as_deref(), Some(".."));
        assert_eq!(reg.detect(Path::new("script"), Some("#!/usr/bin/env python3")).as_str(), "python");
        assert_eq!(detect(&reg, "README"), "plaintext");
        assert_eq!(detect(&reg, "unknown.zzz"), "plaintext");
        assert_eq!(reg.get(&LanguageId::new("bat")).unwrap().line_comment.as_deref(), Some("@REM"));
        let json = reg.get(&LanguageId::new("json")).unwrap();
        assert_eq!(json.line_comment.as_deref(), Some("//"));
        assert_eq!(json.block_comment, Some(("/*".to_owned(), "*/".to_owned())));
        let rust = reg.get(&LanguageId::new("rust")).unwrap();
        assert_eq!(rust.ui_mode.as_deref(), Some("Rust"));
    }

    #[test]
    fn detects_extensionless_cpp_toolchain_headers() {
        let reg = reg();
        for path in [
            "/usr/include/c++/13/vector",
            "/sdk/usr/include/c++/v1/__algorithm/copy",
            "C:/Program Files/LLVM/include/c++/v1/iostream",
            "C:/Program Files/Microsoft Visual Studio/VC/Tools/MSVC/14.40.33807/include/vector",
        ] {
            assert_eq!(detect(&reg, path), "cpp", "{path}");
        }
        assert_eq!(detect(&reg, "/project/vector"), "plaintext");
        assert_eq!(detect(&reg, "/project/include/vector"), "plaintext");
        assert_eq!(detect(&reg, "/usr/include/c++/13/README"), "plaintext");
    }

    #[test]
    fn detects_cpp_header_signatures_outside_toolchain_trees() {
        let reg = reg();
        for line in [
            "// <vector> -*- C++ -*-",
            "// The -*- C++ -*- standard stream header.",
            "/* -*- mode: c++; tab-width: 4 -*- */",
            "// vector standard header",
            "// cstdint standard header (core)",
        ] {
            assert_eq!(reg.detect(Path::new("/copied/headers/vector"), Some(line)).as_str(), "cpp", "{line}");
        }

        for line in [
            "// -*- C -*-",
            "// -*- Objective-C++ -*-",
            "Emacs uses -*- C++ -*- mode markers.",
            "// vector internal header",
            "1.2.3",
        ] {
            assert_eq!(reg.detect(Path::new("/project/include/vector"), Some(line)).as_str(), "plaintext", "{line}");
        }

        assert_eq!(reg.detect(Path::new("/usr/include/c++/13/vector"), Some("/* Copyright */")).as_str(), "cpp");
        assert_eq!(
            reg.detect(Path::new("/usr/include/c++/13/vector"), Some("#!/usr/bin/env python3")).as_str(),
            "python"
        );
        assert_eq!(reg.detect(Path::new("compat.h"), Some("// -*- C++ -*-")).as_str(), "c");
    }

    #[test]
    fn rainbow_bracket_nodes_reach_the_ui() {
        let reg = reg();
        let tsx = reg.get(&LanguageId::new("typescriptreact")).unwrap();
        assert_eq!(tsx.rainbow_brackets.angle, ["TypeArgList", "TypeParamList"]);
        assert!(tsx.rainbow_brackets.tags.iter().any(|t| t == "JSXOpenTag"));
        let info = crate::language::LanguageInfo::from(&reg.get(&LanguageId::new("html")).unwrap());
        assert_eq!(info.rainbow_brackets.tags, ["OpenTag", "CloseTag", "SelfClosingTag"]);
        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(json["rainbowBrackets"]["tags"][0], "OpenTag");
        // Definitions without the table, as most are, get none.
        assert_eq!(reg.get(&LanguageId::new("python")).unwrap().rainbow_brackets, Default::default());
    }

    #[test]
    fn angular_projects_use_framework_modes() {
        let reg = reg();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mode = |lang: &str, file: &str| reg.framework_ui_mode(&LanguageId::new(lang), &root.join(file), Some(root));
        std::fs::create_dir_all(root.join("apps/web/node_modules/@angular/core")).unwrap();
        std::fs::create_dir_all(root.join("apps/admin")).unwrap();
        std::fs::write(root.join("apps/admin/angular.json"), "{}").unwrap();
        assert_eq!(mode("html", "apps/web/src/app/app.html").as_deref(), Some("Angular Template"));
        assert_eq!(mode("html", "apps/admin/src/index.html").as_deref(), Some("Angular Template"));
        assert_eq!(mode("html", "docs/index.html"), None);
        for file in ["apps/web/src/app/app.ts", "apps/admin/src/app.mts", "apps/admin/src/app.cts"] {
            assert_eq!(mode("typescript", file).as_deref(), Some("Angular TypeScript"), "{file}");
        }
        assert_eq!(mode("typescript", "docs/example.ts"), None);
        assert_eq!(mode("javascript", "apps/web/src/app/app.js"), None);
        assert_eq!(mode("typescriptreact", "apps/web/src/app/app.tsx"), None);
        assert!(reg.is_framework_marker(&root.join("apps/admin/angular.json")));
        assert!(!reg.is_framework_marker(&root.join("apps/admin/package.json")));
    }

    #[test]
    fn spring_template_folders_make_html_thymeleaf() {
        let reg = reg();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mode = |file: &str| reg.framework_ui_mode(&LanguageId::new("html"), &root.join(file), Some(root));
        std::fs::create_dir_all(root.join("web/src/main/resources/templates/fragments")).unwrap();
        std::fs::create_dir_all(root.join("docs")).unwrap();
        for file in
            ["web/src/main/resources/templates/index.html", "web/src/main/resources/templates/fragments/nav.html"]
        {
            assert_eq!(mode(file).as_deref(), Some("Thymeleaf"), "{file}");
        }
        assert_eq!(mode("docs/index.html"), None);
        assert!(reg.is_framework_marker(&root.join("web/src/main/resources/templates")));
    }

    #[test]
    fn django_projects_make_html_in_templates_folders_templates() {
        let reg = reg();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let detect = |file: &str| reg.detect(&root.join(file), None).as_str().to_owned();
        std::fs::create_dir_all(root.join("src/orders/templates/orders/email")).unwrap();
        std::fs::create_dir_all(root.join("site/templates")).unwrap();
        std::fs::write(root.join("src/manage.py"), "").unwrap();
        assert_eq!(detect("src/orders/templates/orders/detail.html"), "django-html");
        assert_eq!(detect("src/orders/templates/orders/email/body.TXT"), "django-html");
        assert_eq!(detect("src/templates/base.html"), "django-html");
        assert_eq!(detect("src/orders/templates/orders/data.json"), "json");
        assert_eq!(detect("src/orders/static/orders/page.html"), "html");
        // No `manage.py` above this `templates` folder.
        assert_eq!(detect("site/templates/index.html"), "html");
        assert_eq!(detect("page.djhtml"), "django-html");
        assert!(reg.is_framework_marker(&root.join("src/manage.py")));
    }

    #[test]
    fn html_in_templates_of_a_jinja_project_is_jinja_html() {
        let registry = reg();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let detect = |rel: &str| registry.detect(&root.join(rel), None).as_str().to_owned();
        for dir in ["web/app/templates/auth", "web/static", "other/templates", "site/templates"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        assert_eq!(detect("web/app/templates/index.html"), "html");
        std::fs::write(root.join("web/pyproject.toml"), "[project]\ndependencies = [\"flask>=3\"]\n").unwrap();
        assert!(registry.is_framework_marker(&root.join("web/pyproject.toml")));
        assert_eq!(detect("web/app/templates/index.html"), "jinja-html");
        assert_eq!(detect("web/app/templates/auth/login.HTML"), "jinja-html");
        // Only HTML under `templates`, only below the project that declares the package.
        assert_eq!(detect("web/static/index.html"), "html");
        assert_eq!(detect("web/app/templates/mail.txt"), "plaintext");
        assert_eq!(detect("other/templates/index.html"), "html");
        assert!(registry.is_content_marker(&root.join("web/pyproject.toml")));
        assert!(!registry.is_content_marker(&root.join("web/manage.py")));
        // `.htm` is left alone, as by Django's rule.
        assert_eq!(detect("web/app/templates/old.htm"), "html");
        // A Django project, with or without manage.py above, keeps its templates.
        std::fs::write(root.join("site/requirements.txt"), "django\njinja2\n").unwrap();
        assert_eq!(detect("site/templates/index.html"), "html");
        std::fs::write(root.join("site/manage.py"), "").unwrap();
        assert_eq!(detect("site/templates/index.html"), "django-html");
        assert_eq!(detect("site/templates/old.htm"), "html");
    }

    #[test]
    fn jinja_rule_stops_at_the_nearest_project() {
        let registry = reg();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let detect = |rel: &str| registry.detect(&root.join(rel), None).as_str().to_owned();
        for dir in ["web/src/templates", "lib/templates", "repo/.git", "repo/templates", "api/templates"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::write(root.join("requirements.txt"), "fastapi\n").unwrap();
        assert_eq!(detect("api/templates/a.html"), "jinja-html");
        // An Angular or other JavaScript package, and another repository, are not the Python project.
        std::fs::write(root.join("web/package.json"), "{}").unwrap();
        assert_eq!(detect("web/src/templates/x.component.html"), "html");
        assert_eq!(detect("repo/templates/a.html"), "html");
        // A nearer Django declaration (a reusable app) wins over the root's.
        std::fs::write(root.join("lib/pyproject.toml"), "[project]\ndependencies = [\"django\", \"jinja2\"]\n")
            .unwrap();
        assert_eq!(detect("lib/templates/a.html"), "html");
        // The user's association of the extension wins.
        let mut types = FileTypes::default();
        types.associations.insert("django-html".into(), assoc(&["*.html"], &[], &[]));
        registry.set_file_types(types);
        assert_eq!(detect("api/templates/a.html"), "django-html");
    }

    #[test]
    fn helm_charts_make_yaml_and_notes_in_templates_folders_helm_templates() {
        let reg = reg();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let detect = |file: &str| reg.detect(&root.join(file), None).as_str().to_owned();
        std::fs::create_dir_all(root.join("charts/podinfo/templates/tests")).unwrap();
        std::fs::create_dir_all(root.join("k8s/templates")).unwrap();
        std::fs::write(root.join("charts/podinfo/Chart.yaml"), "apiVersion: v2\nname: podinfo\n").unwrap();
        std::fs::write(root.join("manage.py"), "").unwrap();
        for file in [
            "deployment.yaml",
            "tests/connection.yml",
            "_helpers.tpl",
            "NOTES.txt",
            "dashboard.json",
            "config.yaml.gotmpl",
            "config.yaml.go.tmpl",
            "tests/templates/check.YAML",
        ] {
            let path = format!("charts/podinfo/templates/{file}");
            assert_eq!(detect(&path), "helm-template", "{path}");
        }
        for (path, language) in [
            ("charts/podinfo/Chart.yaml", "yaml"),
            ("charts/podinfo/values.yaml", "yaml"),
            ("charts/podinfo/docs/templates/deployment.yaml", "yaml"),
            ("charts/podinfo/docs/templates/_helpers.tpl", "plaintext"),
            ("charts/podinfo/docs/templates/sample.tmpl", "gotmpl"),
            ("charts/podinfo/docs/templates/notes.txt", "django-html"),
            ("k8s/templates/deployment.yaml", "yaml"),
            ("site/index.tpl", "plaintext"),
        ] {
            assert_eq!(detect(path), language, "{path}");
        }
        assert!(reg.is_framework_marker(&root.join("charts/podinfo/Chart.yaml")));
        assert!(reg.is_framework_marker(&root.join("charts/podinfo/Chart.yml")));
    }

    #[test]
    fn standalone_go_templates_are_detected_by_extension() {
        let reg = reg();
        for (path, language) in [
            ("common.gotmpl", "gotmpl"),
            ("email.tmpl", "gotmpl"),
            ("config.go.tmpl", "gotmpl"),
            ("config.GO.TMPL", "gotmpl"),
            ("docker-stack.yaml.tmpl", "gotmpl"),
            ("docker-stack.yaml", "yaml"),
            ("main.go", "go"),
        ] {
            assert_eq!(reg.detect(Path::new(path), None).as_str(), language, "{path}");
        }
    }

    #[test]
    fn the_django_fixture_has_templates_and_a_page() {
        let reg = reg();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/django-app");
        let detect = |file: &str| reg.detect(&fixture.join(file), None).as_str().to_owned();
        assert_eq!(detect("shop/templates/shop/product_list.html"), "django-html");
        assert_eq!(detect("shop/templates/shop/email/order.txt"), "django-html");
        assert_eq!(detect("pages/promo.html"), "html");
    }

    /// #4061: the project root is canonical; a template reached under another
    /// spelling of it is still the project's.
    #[test]
    fn templates_spelt_differently_from_the_project_use_framework_modes() {
        let reg = reg();
        let tmp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(tmp.path()).unwrap().join("Develop/shop");
        std::fs::create_dir_all(root.join("node_modules/@angular/core")).unwrap();
        let template = root.join("apps/myapp/src/app/example.component.html");
        std::fs::create_dir_all(template.parent().unwrap()).unwrap();
        std::fs::write(&template, "<button (click)=\"onConfirm()\">Confirm</button>\n").unwrap();
        let mode = |path: &Path| reg.framework_ui_mode(&LanguageId::new("html"), path, Some(&root));
        let links = tempfile::tempdir().unwrap();
        let mut spellings = Vec::new();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, links.path().join("shop")).unwrap();
            spellings.push(links.path().join("shop").join(template.strip_prefix(&root).unwrap()));
        }
        // Only on a case-insensitive disk (macOS, Windows): `develop` for `Develop`.
        let lower = PathBuf::from(template.to_string_lossy().replace("Develop", "develop"));
        if lower.exists() {
            spellings.push(lower);
        }
        for path in &spellings {
            assert_eq!(mode(path).as_deref(), Some("Angular Template"), "{}", path.display());
        }
        // Still nothing for files that are elsewhere under every spelling.
        std::fs::create_dir_all(links.path().join("other")).unwrap();
        assert_eq!(mode(&links.path().join("other/index.html")), None);
    }

    #[test]
    fn markers_outside_the_project_do_not_make_angular_templates() {
        let reg = reg();
        let tmp = tempfile::tempdir().unwrap();
        // A stray `~/node_modules/@angular/core` above an unrelated project.
        std::fs::create_dir_all(tmp.path().join("node_modules/@angular/core")).unwrap();
        let project = tmp.path().join("work/site");
        let page = project.join("index.html");
        assert_eq!(reg.framework_ui_mode(&LanguageId::new("html"), &page, Some(&project)), None);
        // Loose files (LightEdit) have no project to stop at.
        let loose = reg.framework_ui_mode(&LanguageId::new("html"), &page, None);
        assert_eq!(loose.as_deref(), Some("Angular Template"));
    }

    #[test]
    fn language_definitions_declare_their_language_servers() {
        let reg = reg();
        let go = reg.get(&LanguageId::new("go")).unwrap();
        assert_eq!(go.language_servers.len(), 1, "go.toml 声明一个语言服务器");
        assert_eq!(go.language_servers[0].name, "gopls");
        assert_eq!(go.language_servers[0].command, "gopls");
        assert_eq!(go.language_servers[0].root_markers, vec!["go.work".to_string(), "go.mod".to_string()]);

        // 界面语言信息里的名单来自同一份定义。
        let info = crate::language::LanguageInfo::from(&go);
        assert_eq!(info.language_servers, vec!["gopls".to_string()]);

        // 声明多个服务器的语言按文件里的次序列出。
        let typescript = reg.get(&LanguageId::new("typescript")).unwrap();
        assert_eq!(typescript.language_servers.len(), 7, "typescript.toml 声明七个语言服务器");
        let names: Vec<&str> = typescript.language_servers.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names[0], "vtsls");
        assert_eq!(names[1], "typescript-language-server");
        assert!(typescript.language_servers[1].fallback, "备选服务器标记为 fallback");
        assert!(typescript.language_servers[2].require_root_marker);

        // 没有声明服务器的语言名单为空。
        let plain = reg.get(&LanguageId::new("plaintext")).unwrap();
        assert!(plain.language_servers.is_empty());
    }

    #[test]
    fn language_servers_are_picked_by_root_markers() {
        let reg = reg();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // 工作区里有 go.mod：Go 的服务器被选中，且只有一个。
        std::fs::write(root.join("go.mod"), "module example\n").unwrap();
        let picked = reg.language_servers(&LanguageId::new("go"), root);
        assert_eq!(picked.len(), 1);
        assert_eq!(picked[0].name, "gopls");

        // 工作区里没有 go.mod：要求根标记的服务器被排除，其余留下。
        let empty = tempfile::tempdir().unwrap();
        let picked = reg.language_servers(&LanguageId::new("go"), empty.path());
        assert_eq!(picked.len(), 1);
        assert_eq!(picked[0].name, "gopls");

        // TypeScript 的首选服务器命中 tsconfig.json，备选服务器同样命中但排在后面。
        std::fs::write(root.join("tsconfig.json"), "{}").unwrap();
        let picked = reg.language_servers(&LanguageId::new("typescript"), root);
        let names: Vec<&str> = picked.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names.first(), Some(&"vtsls"), "首选服务器在前: {names:?}");
        assert!(names.contains(&"typescript-language-server"), "备选服务器仍在候选里: {names:?}");
        assert!(!names.contains(&"eslint"), "缺少 ESLint 配置时不启用该服务器: {names:?}");

        // 没有 tsconfig.json 时，要求根标记的服务器全部被排除。
        let bare = tempfile::tempdir().unwrap();
        let picked = reg.language_servers(&LanguageId::new("typescript"), bare.path());
        let names: Vec<&str> = picked.iter().map(|s| s.name.as_str()).collect();
        assert!(!names.contains(&"eslint"), "缺少 ESLint 配置时不启用该服务器: {names:?}");
    }

    #[test]
    fn every_builtin_file_is_registered_and_parses() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../languages");
        let on_disk: HashSet<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".toml").map(str::to_owned))
            .collect();
        let registered: HashSet<String> = BUILTIN.iter().map(|(n, _)| (*n).to_owned()).collect();
        assert_eq!(on_disk, registered, "languages/*.toml and BUILTIN differ");
        for (name, src) in BUILTIN {
            let cfg = parse(src).unwrap_or_else(|e| panic!("languages/{name}.toml: {e}"));
            assert!(!cfg.name.is_empty(), "{name}: empty name");
            if let Some(re) = &cfg.first_line {
                regex_lite::Regex::new(re).unwrap_or_else(|e| panic!("{name}: bad first-line: {e}"));
            }
            if let Some(t) = &cfg.scratch_template {
                assert_eq!(t.matches("$END$").count(), 1, "{name}: scratch-template needs one $END$");
                assert!(!cfg.extensions.is_empty(), "{name}: scratch-template without an extension");
            }
            for ext in &cfg.extensions {
                assert_eq!(ext, &ext.to_ascii_lowercase(), "{name}: extensions must be lower case");
                assert!(!ext.starts_with('.'), "{name}: extension {ext} must not start with a dot");
            }
        }
    }

    #[test]
    fn ids_are_unique() {
        let mut seen = HashSet::new();
        for (name, src) in BUILTIN {
            let cfg = parse(src).unwrap();
            assert!(seen.insert(cfg.id.0.clone()), "duplicate id {} ({name})", cfg.id);
        }
    }

    #[test]
    fn extensions_and_filenames_do_not_collide() {
        let mut exts: HashMap<String, String> = HashMap::new();
        let mut names: HashMap<String, String> = HashMap::new();
        for (_, src) in BUILTIN {
            let cfg = parse(src).unwrap();
            for ext in &cfg.extensions {
                if let Some(other) = exts.insert(ext.clone(), cfg.id.0.clone()) {
                    panic!("extension .{ext} claimed by {other} and {}", cfg.id);
                }
            }
            for n in &cfg.filenames {
                if let Some(other) = names.insert(n.clone(), cfg.id.0.clone()) {
                    panic!("file name {n} claimed by {other} and {}", cfg.id);
                }
            }
        }
    }

    #[test]
    fn ui_modes_exist_in_codemirror_language_data() {
        for (name, src) in BUILTIN {
            let cfg = parse(src).unwrap();
            let framework_modes = cfg.framework_ui_modes.iter().map(|f| &f.ui_mode);
            for mode in cfg.ui_mode.iter().chain(framework_modes) {
                assert!(UI_MODES.contains(&mode.as_str()), "{name}: ui-mode {mode:?} is not a language-data name");
            }
        }
    }

    #[test]
    fn detects_the_catalogue() {
        let reg = reg();
        let cases = [
            ("lib.rs", "rust"),
            ("index.d.ts", "typescript"),
            ("App.tsx", "typescriptreact"),
            ("Index.ets", "arkts"),
            ("a.mjs", "javascript"),
            ("Button.jsx", "javascriptreact"),
            ("stub.pyi", "python"),
            ("main.go", "go"),
            ("go.mod", "go.mod"),
            ("Main.java", "java"),
            ("Main.kt", "kotlin"),
            ("build.gradle.kts", "kotlin"),
            ("build.gradle", "groovy"),
            ("Jenkinsfile", "groovy"),
            ("App.scala", "scala"),
            ("build.sbt", "scala"),
            ("x.c", "c"),
            ("x.h", "c"),
            ("x.hpp", "cpp"),
            ("x.cc", "cpp"),
            ("blink.ino", "arduino"),
            ("P.cs", "csharp"),
            ("Views/Home/Index.cshtml", "razor"),
            ("Components/Pages/Counter.razor", "razor"),
            ("V.swift", "swift"),
            ("AppDelegate.m", "objective-c"),
            ("App.entitlements", "xml"),
            ("PrivacyInfo.xcprivacy", "xml"),
            ("Localizable.xcstrings", "json"),
            ("Debug.xcconfig", "xcconfig"),
            ("en.lproj/Localizable.strings", "strings"),
            ("a.rb", "ruby"),
            ("Gemfile", "ruby"),
            ("show.html.erb", "erb"),
            ("Model.tt", "t4"),
            ("Shared.ttinclude", "t4"),
            ("index.ftl", "freemarker"),
            ("page.ftlh", "freemarker"),
            ("index.php", "php"),
            ("resources/views/welcome.blade.php", "blade"),
            ("templates/base.html.twig", "twig"),
            ("init.lua", "lua"),
            ("main.dart", "dart"),
            ("build.zig", "zig"),
            ("main.odin", "odin"),
            ("mix.exs", "elixir"),
            ("Main.hs", "haskell"),
            ("a.ml", "ocaml"),
            ("a.mli", "ocaml.interface"),
            ("Program.fs", "fsharp"),
            ("build.fsx", "fsharp"),
            ("Library.fsi", "fsharp.signature"),
            ("analysis.R", "r"),
            ("a.jl", "julia"),
            ("deploy.sh", "shellscript"),
            (".zshrc", "shellscript"),
            ("Build.ps1", "powershell"),
            ("build.bat", "bat"),
            ("run.cmd", "bat"),
            ("schema.sql", "sql"),
            ("api.http", "http"),
            ("api.rest", "http"),
            ("index.html", "html"),
            ("a.css", "css"),
            ("a.scss", "scss"),
            ("a.less", "less"),
            ("App.vue", "vue"),
            ("App.svelte", "svelte"),
            ("index.jsp", "jsp"),
            ("WEB-INF/tags/card.tag", "jsp"),
            ("index.astro", "astro"),
            ("package.json", "json"),
            ("tsconfig.json", "jsonc"),
            ("tsconfig.app.json", "jsonc"),
            ("Assets/Core/Game.asmdef", "jsonc"),
            ("Assets/Ref.asmref", "jsonc"),
            ("ci.yml", "yaml"),
            ("Cargo.toml", "toml"),
            ("Cargo.lock", "toml"),
            ("pom.xml", "xml"),
            ("Views/MainWindow.axaml", "axaml"),
            ("MainWindow.xaml", "xml"),
            ("README.md", "markdown"),
            ("Intro.mdx", "mdx"),
            ("Dockerfile", "dockerfile"),
            ("Dockerfile.dev", "dockerfile"),
            ("Makefile", "makefile"),
            ("rules.mk", "makefile"),
            ("CMakeLists.txt", "cmake"),
            ("api.proto", "proto"),
            ("schema.graphql", "graphql"),
            ("checkout.feature", "gherkin"),
            ("schema.prisma", "prisma"),
            ("main.tf", "terraform"),
            ("prod.tfvars", "terraform-vars"),
            ("job.nomad", "hcl"),
            ("flake.nix", "nix"),
            ("setup.cfg", "ini"),
            ("app.properties", "properties"),
            (".env", "dotenv"),
            (".env.local", "dotenv"),
            (".gitignore", "ignore"),
            (".worktreeinclude", "ignore"),
            (".gitattributes", "gitattributes"),
            ("server.log", "log"),
            ("player.gd", "gdscript"),
            ("main.tscn", "godot-resource"),
            ("theme.tres", "godot-resource"),
            ("project.godot", "godot-resource"),
            ("icon.svg.import", "godot-resource"),
            ("export_presets.cfg", "godot-resource"),
            ("water.gdshader", "gdshader"),
            ("Unlit.shader", "shaderlab"),
            ("Lighting.hlsl", "hlsl"),
            ("UnityCG.cginc", "hlsl"),
            ("Blur.compute", "hlsl"),
            ("Assets/Scenes/Main.unity", "unity-yaml"),
            ("Assets/Data/Hero.asset", "unity-yaml"),
            ("Assets/Prefabs/Player.prefab", "unity-yaml"),
            ("Assets/UI/Theme.mat", "unity-yaml"),
            ("Assets/Anim/Idle.anim", "unity-yaml"),
            ("Assets/Anim/Idle.controller", "unity-yaml"),
            ("Assets/Anim/Idle.overrideController", "unity-yaml"),
            ("app-window.slint", "slint"),
            ("notes.txt", "plaintext"),
        ];
        for (path, id) in cases {
            assert_eq!(detect(&reg, path), id, "{path}");
        }
    }

    #[test]
    fn detects_shebangs() {
        let reg = reg();
        let cases = [
            ("#!/bin/bash", "shellscript"),
            ("#!/usr/bin/env zsh", "shellscript"),
            ("#!/bin/sh -e", "shellscript"),
            ("#!/usr/bin/env node", "javascript"),
            ("#!/usr/bin/env ruby", "ruby"),
            ("#!/usr/bin/perl -w", "perl"),
            ("<?php", "php"),
            ("<?xml version=\"1.0\"?>", "xml"),
            ("<!DOCTYPE html>", "html"),
        ];
        for (line, id) in cases {
            assert_eq!(reg.detect(Path::new("noext"), Some(line)).as_str(), id, "{line}");
        }
    }

    #[test]
    fn wildcard_matching() {
        assert!(wildcard_match("Dockerfile.*", "Dockerfile.dev"));
        assert!(!wildcard_match("Dockerfile.*", "Dockerfile"));
        assert!(wildcard_match("tsconfig.*.json", "tsconfig.base.json"));
        assert!(!wildcard_match("tsconfig.*.json", "tsconfig.json"));
        assert!(wildcard_match("*.Dockerfile", "web.Dockerfile"));
        assert!(wildcard_match("a*b*c", "aXbYc"));
        assert!(!wildcard_match("a*b*c", "aXcYb"));
        assert!(wildcard_match("file?.txt", "file1.txt"));
        assert!(!wildcard_match("file?.txt", "file.txt"));
        assert!(wildcard_match("*", ""));
        assert!(wildcard_match("a**", "abc"));
    }

    fn assoc(patterns: &[&str], removed: &[&str], hashbangs: &[&str]) -> FileTypeAssociation {
        let v = |xs: &[&str]| xs.iter().map(|s| (*s).to_owned()).collect();
        FileTypeAssociation { patterns: v(patterns), removed_patterns: v(removed), hashbangs: v(hashbangs) }
    }

    #[test]
    fn user_file_types_add_remove_and_win() {
        let reg = reg();
        let mut ft = FileTypes::default();
        ft.associations
            .insert("python".into(), assoc(&["*.foo", "Pipfile.lock", "build_*.cfg", "*.LOG"], &[], &["mypy"]));
        ft.associations.insert("groovy".into(), assoc(&[], &["Jenkinsfile"], &[]));
        ft.associations.insert("shellscript".into(), assoc(&["Jenkinsfile"], &[], &[]));
        ft.associations.insert("rust".into(), assoc(&[], &["*.rs"], &[]));
        assert!(reg.set_file_types(ft.clone()));
        assert!(!reg.set_file_types(ft), "unchanged file types report no change");
        assert_eq!(detect(&reg, "a/x.foo"), "python");
        assert_eq!(detect(&reg, "x.FOO"), "python");
        assert_eq!(detect(&reg, "Pipfile.lock"), "python");
        assert_eq!(detect(&reg, "build_dev.cfg"), "python");
        assert_eq!(detect(&reg, "setup.cfg"), "ini");
        assert_eq!(detect(&reg, "server.log"), "python", "a user extension overrides a built-in one");
        assert_eq!(detect(&reg, "Jenkinsfile"), "shellscript");
        assert_eq!(detect(&reg, "main.rs"), "plaintext");
        assert_eq!(reg.detect(Path::new("tool"), Some("#!/usr/bin/env mypy --strict")).as_str(), "python");
        assert_eq!(reg.detect(Path::new("tool"), Some("#!/usr/bin/env mypyc")).as_str(), "plaintext");
        reg.set_file_types(FileTypes::default());
        assert_eq!(detect(&reg, "main.rs"), "rust");
        assert_eq!(detect(&reg, "x.foo"), "plaintext");
    }

    #[test]
    fn override_file_type_per_file() {
        let reg = reg().fork();
        let files = FileSettings {
            file_type_overrides: [
                ("notes.txt".to_owned(), "markdown".to_owned()),
                ("/abs/run".to_owned(), "python".to_owned()),
                ("bad.txt".to_owned(), "no-such-language".to_owned()),
            ]
            .into(),
            ..Default::default()
        };
        reg.set_file_types(FileTypes::from_settings(&files, Some(Path::new("/proj"))));
        assert_eq!(detect(&reg, "/proj/notes.txt"), "markdown");
        assert_eq!(detect(&reg, "/other/notes.txt"), "plaintext");
        assert_eq!(detect(&reg, "/abs/run"), "python");
        assert_eq!(detect(&reg, "/proj/bad.txt"), "plaintext");
    }

    #[test]
    fn user_overrides_replace_builtins() {
        let dir = std::env::temp_dir().join(format!("openidea-lang-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("rust.toml"), "id = \"rust\"\nname = \"My Rust\"\nextensions = [\"rs\", \"rsx\"]\n")
            .unwrap();
        std::fs::write(dir.join("broken.toml"), "id = ").unwrap();
        let reg = LanguageRegistry::load(Some(&dir)).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(reg.get(&LanguageId::new("rust")).unwrap().name, "My Rust");
        assert_eq!(detect(&reg, "x.rsx"), "rust");
        assert_eq!(reg.all().iter().filter(|l| l.id.as_str() == "rust").count(), 1);
    }
}

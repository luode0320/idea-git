//! Language detection and the definitions in `languages/<id>.toml`.
//!
//! Every language is described by `languages/<id>.toml` at the repo root
//! (embedded at build time). The host keeps the definitions, file types and
//! the UI-facing language metadata; syntax trees and language servers were
//! trimmed away.

use ide_core::LanguageId;
use serde::{Deserialize, Serialize};
use specta::Type;

mod markers;
mod registry;
pub use ide_lsp::servers::LanguageServerConfig;
pub use markers::{arduino_sketch_root, is_arduino_sketch_dir, marked_root, project_spelling};
pub use registry::{FileTypes, LanguageRegistry};

/// Parsed form of `languages/<id>.toml`. Backend-only; the UI gets [`LanguageInfo`].
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct LanguageConfig {
    pub id: LanguageId,
    pub name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Exact file names, e.g. `Cargo.lock`, `Dockerfile`.
    #[serde(default)]
    pub filenames: Vec<String>,
    /// First-line regex, e.g. shebang `^#!.*\bpython`.
    #[serde(default)]
    pub first_line: Option<String>,
    #[serde(default)]
    pub line_comment: Option<String>,
    #[serde(default)]
    pub block_comment: Option<(String, String)>,
    #[serde(default)]
    pub indent: Option<IndentConfig>,
    /// Name of the CodeMirror/Lezer language the UI should load for instant highlighting.
    #[serde(default)]
    pub ui_mode: Option<String>,
    /// Modes replacing `ui_mode` in a framework's projects (Angular templates);
    /// the first one whose root marker is found applies.
    #[serde(default)]
    pub framework_ui_modes: Vec<FrameworkUiMode>,
    /// Files of this language in a framework's projects that their extension alone would
    /// give to another language (Django templates are `.html` files in `templates`).
    #[serde(default)]
    pub framework_files: Vec<FrameworkFiles>,
    /// Content of a new scratch file; `$END$` marks where the caret goes.
    #[serde(default)]
    pub scratch_template: Option<String>,
    /// Syntax nodes of the editor's grammar whose `<` `>` rainbow brackets colour.
    #[serde(default)]
    pub rainbow_brackets: RainbowBracketNodes,
    /// Typing rules for the editor's generic indentation and pairing.
    #[serde(default)]
    pub editing: EditingRules,
    /// Language servers declared for this language; empty for languages without one.
    #[serde(default)]
    pub language_servers: Vec<LanguageServerConfig>,
}

/// `[editing]` of a language definition: plain data for the editor's typing rules where the
/// language has no editor mode of its own (indentation) and everywhere (pairing), like the
/// rules built in for Python.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
pub struct EditingRules {
    /// A line whose code ends with one of these indents the next line (`{ ( [` always do).
    #[serde(alias = "indent-after")]
    pub indent_after: Vec<String>,
    /// A statement starting with one of these words dedents the next line.
    #[serde(alias = "dedent-after")]
    pub dedent_after: Vec<String>,
    /// Quotes auto-closed besides `'` and `"`, such as triple quotes.
    pub pairs: Vec<String>,
    /// String prefixes that may come right before a paired quote (`r`, `b`).
    #[serde(alias = "string-prefixes")]
    pub string_prefixes: Vec<String>,
    /// Backspace in leading whitespace goes to the nearest indent position.
    #[serde(alias = "indentation-based")]
    pub indentation_based: bool,
}

/// `[rainbow-brackets]` of a language definition: node names of its editor (Lezer)
/// grammar, so angle brackets are coloured only where the syntax tree says they
/// delimit something, never in comparisons or shifts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct RainbowBracketNodes {
    /// Nodes spanning `<` … `>` whose delimiters pair up: type argument and parameter lists.
    pub angle: Vec<String>,
    /// Markup tags (`<a>`, `</a>`, `<a/>`); an element's start and end tags pair up.
    pub tags: Vec<String>,
}

/// A CodeMirror mode for the files of a framework's projects.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct FrameworkUiMode {
    pub ui_mode: String,
    /// Files whose presence in a directory above a file, up to the project
    /// folder, marks the framework's project, e.g. `angular.json`; matched like
    /// language servers' `root-markers`.
    pub root_markers: Vec<String>,
}

/// Files in a framework's folder: a file with one of `extensions` below a folder named
/// `folder`, which has a root marker in a directory above it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct FrameworkFiles {
    pub folder: String,
    /// Without the dot, compared ignoring case.
    pub extensions: Vec<String>,
    /// Matched like language servers' `root-markers`, e.g. `manage.py`.
    pub root_markers: Vec<String>,
    /// Require the marker directly beside `folder`.
    #[serde(default)]
    pub root_marker_in_parent: bool,
    /// Markers of a project the rule is not for. With these or `stop-markers`, the nearest
    /// directory above decides (`exclude-markers` first), and the user's File Types
    /// associations of the extension win over the rule.
    #[serde(default)]
    pub exclude_markers: Vec<String>,
    /// The search does not go above a directory with one of these, nor into the home folder.
    #[serde(default)]
    pub stop_markers: Vec<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all(serialize = "camelCase", deserialize = "kebab-case"))]
pub struct IndentConfig {
    pub tab_size: u32,
    pub insert_spaces: bool,
}

/// The UI-facing view of a language.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LanguageInfo {
    pub id: LanguageId,
    pub name: String,
    pub extensions: Vec<String>,
    pub ui_mode: Option<String>,
    pub line_comment: Option<String>,
    pub block_comment: Option<(String, String)>,
    pub indent: Option<IndentConfig>,
    /// A debug adapter is configured (breakpoints make sense in these files).
    #[serde(default)]
    #[specta(optional)]
    pub debuggable: bool,
    /// The configured debug adapter (`[debugger] adapter`), offered for run configurations.
    #[serde(default)]
    #[specta(optional)]
    pub debug_adapter: Option<String>,
    /// Names of the configured language servers (Settings › Inspections).
    #[serde(default)]
    #[specta(optional)]
    pub language_servers: Vec<String>,
    /// Exact file names and file-name patterns of the definition (Settings › File Types).
    #[serde(default)]
    #[specta(optional)]
    pub filenames: Vec<String>,
    /// First-line regex of the definition (shebangs, `<?php`).
    #[serde(default)]
    #[specta(optional)]
    pub first_line: Option<String>,
    /// Content of a new scratch file; `$END$` marks where the caret goes.
    #[serde(default)]
    #[specta(optional)]
    pub scratch_template: Option<String>,
    /// Syntax nodes whose `<` `>` rainbow brackets colour (Color Scheme › Rainbow brackets).
    #[serde(default)]
    #[specta(optional)]
    pub rainbow_brackets: RainbowBracketNodes,
    /// Typing rules (`[editing]`): indentation where the language has no editor mode, pairing.
    #[serde(default)]
    #[specta(optional)]
    pub editing: EditingRules,
}

impl From<&LanguageConfig> for LanguageInfo {
    fn from(c: &LanguageConfig) -> Self {
        Self {
            id: c.id.clone(),
            name: c.name.clone(),
            extensions: c.extensions.clone(),
            ui_mode: c.ui_mode.clone(),
            line_comment: c.line_comment.clone(),
            block_comment: c.block_comment.clone(),
            indent: c.indent,
            debuggable: false,
            debug_adapter: None,
            language_servers: c.language_servers.iter().map(|server| server.name.clone()).collect(),
            filenames: c.filenames.clone(),
            first_line: c.first_line.clone(),
            scratch_template: c.scratch_template.clone(),
            rainbow_brackets: c.rainbow_brackets.clone(),
            editing: c.editing.clone(),
        }
    }
}

/// Counters for diagnostics (`app_metrics`). Syntax trees were trimmed away, so the
/// counters stay at zero; the type keeps its JSON shape for the UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyntaxCacheStats {
    /// Documents tracked (open and observed).
    pub documents: u32,
    /// Documents with a cached tree.
    pub trees: u32,
    /// Total text size of the documents with a cached tree.
    pub tree_text_bytes: u64,
    /// Queries answered from an up-to-date tree.
    pub hits: u64,
    /// Queries that re-parsed incrementally from an edited tree.
    pub incremental_parses: u64,
    /// Queries that parsed from scratch.
    pub full_parses: u64,
}

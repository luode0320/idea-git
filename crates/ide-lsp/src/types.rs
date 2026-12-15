//! IDE-side, IPC-stable document type shared with the remaining operations.

use serde::{Deserialize, Serialize};
use specta::Type;

/// Read-only contents a language server provides for a non-`file:` URI
/// (library class source or decompiled code from `jdt://`, …).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VirtualDocument {
    pub uri: String,
    pub text: String,
    pub language_id: ide_core::LanguageId,
    /// Tab title, e.g. `SpringApplication.class` (decompiled) or `SpringApplication.java`.
    pub title: String,
    /// Origin shown in the tooltip / banner, e.g. the jar path.
    pub description: Option<String>,
    /// Generated Java from a decompiler, rather than real source or a disassembler stub.
    pub decompiled: bool,
    /// Charset the content was decoded with (a WHATWG label, e.g. `gbk`);
    /// `utf-8` for text the server decoded itself.
    pub encoding: String,
    pub has_bom: bool,
    /// "Reload with Encoding" can re-decode the origin's bytes (archive
    /// entries, JDT sources with an editable attachment encoding); false for
    /// server-generated content such as decompiled code.
    pub can_reload_encoding: bool,
}

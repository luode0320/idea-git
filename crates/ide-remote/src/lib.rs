//! Remote development over SSH: the IDE backend (`gitidea-server`) installed on
//! the remote host, and browsing remote folders.

pub mod download;
pub mod server;

pub use download::{TransferError, TransferReport};
pub use server::{RemoteServer, SERVER_BIN, SERVER_DIR, platform, server_path};

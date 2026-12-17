// Derived in part from duckdb/extension-template-rs (commit abb7b2f3f954a47f90fc37a99cda3ce0618e6094)

pub mod core;
pub mod eastmoney;
pub mod eastmoney_block;
pub mod tencent;
pub(crate) mod source_http;

#[cfg(not(feature = "v2"))]
pub mod bindings;

#[cfg(feature = "v2")]
pub mod bindings_v2;

#[cfg(not(feature = "v2"))]
pub use bindings::*;

#[cfg(feature = "v2")]
pub use bindings_v2::*;

#[cfg(not(feature = "v2"))]
mod v1_entrypoint {
    use duckdb::{duckdb_entrypoint_c_api, Connection, Result};
    use std::error::Error;

    #[duckdb_entrypoint_c_api]
    pub unsafe fn extension_entrypoint(con: Connection) -> Result<(), Box<dyn Error>> {
        crate::bindings::register(&con)?;
        Ok(())
    }
}
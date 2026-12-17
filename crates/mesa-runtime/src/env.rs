//! Opening the LMDB environment: the only `unsafe` in Mesa (ADR 0013).

use std::path::Path;

use heed::{Env, EnvOpenOptions};

use crate::RtError;

/// Opens (and creates, if needed) the LMDB environment in `dir`.
///
/// `map_size` is the largest size the data file may reach. On Windows LMDB
/// may allocate the file in this size, so tests use small values.
#[allow(unsafe_code)]
pub fn open_env(dir: &Path, map_size: usize, max_dbs: u32) -> Result<Env, RtError> {
    std::fs::create_dir_all(dir).map_err(RtError::Io)?;
    let mut options = EnvOpenOptions::new();
    options.map_size(map_size).max_dbs(max_dbs);
    // SAFETY: `heed` marks opening as unsafe because LMDB maps `data.mdb`
    // into memory: if anything outside LMDB modifies the file or the lock
    // file while it is mapped, reads are undefined behaviour. Mesa requires
    // that the data directory belongs to the Mesa server alone, is not on a
    // network file system and is only changed through LMDB
    // (`spec/storage.md`, section 1). Opening the same environment twice in
    // one process is handled by `heed` (its registry of open environments). No flags
    // that weaken these guarantees are set.
    let env = unsafe { options.open(dir)? };
    Ok(env)
}

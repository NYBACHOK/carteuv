//! Shared single-keyspace fjall store helpers.

use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

use anyhow::Context;
use fjall::{Database, Keyspace, KeyspaceCreateOptions};

pub(crate) struct SingleKeyspace {
    entries: Keyspace,
    /// Keeps the database (and its background workers) alive.
    _database: Database,
    write_lock: Mutex<()>,
}

impl SingleKeyspace {
    pub(crate) fn open(
        path: &std::path::Path,
        keyspace: &str,
        cache_bytes: u64,
        label: &str,
    ) -> anyhow::Result<Self> {
        let database = Database::builder(path)
            .cache_size(cache_bytes)
            .open()
            .with_context(|| format!("failed to open {label} at {}", path.display()))?;
        let entries = database
            .keyspace(keyspace, KeyspaceCreateOptions::default)
            .with_context(|| format!("failed to open {label} keyspace at {}", path.display()))?;

        tracing::debug!(path = %path.display(), "{label} opened");

        Ok(Self {
            entries,
            _database: database,
            write_lock: Mutex::new(()),
        })
    }

    pub(crate) fn get(&self, key: &str) -> fjall::Result<Option<Vec<u8>>> {
        self.entries
            .get(key)
            .map(|value| value.map(|value| value.to_vec()))
    }

    pub(crate) fn insert(&self, key: &str, value: &[u8]) -> fjall::Result<()> {
        self.entries.insert(key, value)
    }

    pub(crate) fn lock_writes(&self) -> MutexGuard<'_, ()> {
        self.write_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

pub(crate) fn resolve_path(
    env: &str,
    base: fn() -> Option<PathBuf>,
    subdir: &str,
) -> Option<PathBuf> {
    std::env::var_os(env)
        .map(PathBuf::from)
        .or_else(|| base().map(|path| path.join(subdir)))
}

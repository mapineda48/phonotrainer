//! The file of the corpus: opening it, setting it aside, and the connections to it.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError, TryLockError},
};

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};

use super::error::CorpusError;

/// Says that a file is a corpus of this application ("PTco").
const APPLICATION_ID: i32 = 0x5054_636F;
/// Raise it when the schema changes, or what is written in it: `word_key`, the material, what
/// counts as too short. A file with another version is set aside and made again from the documents.
const SCHEMA_VERSION: i32 = 1;
const SCHEMA: &str = include_str!("schema.sql");

/// Ends the name of an empty file that says the corpus was found damaged while in use. Looking for
/// damage every time it is opened would read the whole file: more than a second for a thousand
/// clips of a few minutes, against the 2 ms that opening takes.
const DAMAGED: &str = ".damaged";

/// Connections kept open between queries. More are opened when more are needed at once.
const IDLE_READERS: usize = 4;

/// One connection that writes and as many as it takes to read. With SQLite's write-ahead log a
/// reader sees the last finished write and never waits for the one in progress.
#[derive(Debug)]
pub(super) struct Database {
    path: PathBuf,
    writer: Mutex<Connection>,
    readers: Mutex<Vec<Connection>>,
}

enum Opened {
    Ready(Connection),
    /// Not a corpus, or one of another version.
    OtherSchema,
}

impl Database {
    pub(super) fn open(path: &Path) -> Result<Self, CorpusError> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mark = with_suffix(path, DAMAGED);
        if mark.exists() {
            if path.exists() {
                set_aside(path)?;
            }
            fs::remove_file(mark)?;
        }
        let writer = match open_writer(path) {
            Ok(Opened::Ready(writer)) => writer,
            Ok(Opened::OtherSchema) | Err(CorpusError::Damaged(_)) => {
                set_aside(path)?;
                match open_writer(path)? {
                    Opened::Ready(writer) => writer,
                    // Someone else made it in the meantime, and not as a corpus.
                    Opened::OtherSchema => {
                        return Err(io::Error::from(io::ErrorKind::ResourceBusy).into());
                    }
                }
            }
            Err(error) => return Err(error),
        };
        Ok(Self {
            path: path.to_owned(),
            writer: Mutex::new(writer),
            readers: Mutex::default(),
        })
    }

    /// Runs queries that see one same state of the corpus.
    pub(super) fn read<T>(
        &self,
        queries: impl FnOnce(&Transaction<'_>) -> rusqlite::Result<T>,
    ) -> Result<T, CorpusError> {
        self.noting_damage(|| {
            let idle = lock(&self.readers).pop();
            let mut reader = match idle {
                Some(reader) => reader,
                None => Connection::open_with_flags(
                    &self.path,
                    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                )?,
            };
            let snapshot = reader.transaction()?;
            let answer = queries(&snapshot)?;
            snapshot.finish()?;
            let mut readers = lock(&self.readers);
            if readers.len() < IDLE_READERS {
                readers.push(reader);
            }
            Ok(answer)
        })
    }

    /// Makes every change or none.
    pub(super) fn write(
        &self,
        changes: impl FnOnce(&Transaction<'_>) -> rusqlite::Result<()>,
    ) -> Result<(), CorpusError> {
        self.noting_damage(|| write(&mut lock(&self.writer), changes))
    }

    /// [`Database::write`], unless another write is in progress: then it does nothing.
    pub(super) fn write_if_idle(
        &self,
        changes: impl FnOnce(&Transaction<'_>) -> rusqlite::Result<()>,
    ) -> Result<(), CorpusError> {
        let mut writer = match self.writer.try_lock() {
            Ok(writer) => writer,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return Ok(()),
        };
        self.noting_damage(|| write(&mut writer, changes))
    }

    /// Leaves a mark when the file turns out to be damaged, for it to be set aside the next time.
    /// It cannot be done now: other threads are using it.
    fn noting_damage<T>(
        &self,
        work: impl FnOnce() -> rusqlite::Result<T>,
    ) -> Result<T, CorpusError> {
        work().map_err(|error| {
            let error = CorpusError::from(error);
            if matches!(error, CorpusError::Damaged(_))
                && let Err(error) = fs::write(with_suffix(&self.path, DAMAGED), "")
            {
                tracing::warn!(%error, "the damaged corpus could not be marked");
            }
            error
        })
    }
}

/// A thread that panicked left no half-made change: its transaction was rolled back.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn write(
    writer: &mut Connection,
    changes: impl FnOnce(&Transaction<'_>) -> rusqlite::Result<()>,
) -> rusqlite::Result<()> {
    let transaction = writer.transaction_with_behavior(TransactionBehavior::Immediate)?;
    changes(&transaction)?;
    transaction.commit()
}

fn open_writer(path: &Path) -> Result<Opened, CorpusError> {
    let mut writer = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    // Before anything is written: the file may belong to something else.
    if !matches!(contents(&writer)?, Contents::Nothing | Contents::Corpus) {
        return Ok(Opened::OtherSchema);
    }
    writer.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(()))?;
    // A power cut may lose the last analyses indexed, never damage the file.
    writer.pragma_update(None, "synchronous", "normal")?;
    writer.pragma_update(None, "foreign_keys", true)?;
    write(&mut writer, |transaction| {
        if matches!(contents(transaction)?, Contents::Nothing) {
            transaction.execute_batch(SCHEMA)?;
            transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
            transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(())
    })?;
    Ok(Opened::Ready(writer))
}

enum Contents {
    Nothing,
    Corpus,
    Other,
}

fn contents(connection: &Connection) -> rusqlite::Result<Contents> {
    let read = |pragma| connection.pragma_query_value(None, pragma, |row| row.get::<_, i32>(0));
    let is_empty = "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema)";
    Ok(if connection.query_row(is_empty, [], |row| row.get(0))? {
        Contents::Nothing
    } else if (read("application_id")?, read("user_version")?) == (APPLICATION_ID, SCHEMA_VERSION) {
        Contents::Corpus
    } else {
        Contents::Other
    })
}

/// Renames a file that is of no use to `.old`, in the place of an earlier one, for whoever wants
/// to look into it. The corpus is made again from the documents.
pub(super) fn set_aside(path: &Path) -> io::Result<()> {
    let old = with_suffix(path, ".old");
    tracing::warn!(from = %path.display(), to = %old.display(), "the corpus is made again");
    // First the file itself: if it is in use this fails, and nothing has changed.
    fs::rename(path, &old)?;
    for log in ["-wal", "-shm"] {
        let (from, to) = (with_suffix(path, log), with_suffix(&old, log));
        let moved = match fs::rename(&from, &to) {
            // The one there, if any, went with an earlier file.
            Err(error) if error.kind() == io::ErrorKind::NotFound => fs::remove_file(&to),
            moved => moved,
        };
        match moved {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    PathBuf::from(name)
}

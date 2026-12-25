//! The file of the corpus: opening it, setting it aside, and the connections to it.

use std::{
    ffi::OsString,
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError, RwLock, TryLockError},
};

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};

use super::error::CorpusError;

/// Says that a file is a corpus of this application ("PTco").
const APPLICATION_ID: i32 = 0x5054_636F;
/// Raise it when the schema changes, or what is written in it: `word_key`, the material, what
/// counts as too short. A file with another version is set aside and made again from the documents.
const SCHEMA_VERSION: i32 = 1;
const SCHEMA: &str = include_str!("schema.sql");

/// How many times a file found damaged is made again until the application ends. On a disk that
/// fails it would never stop.
const RENEWALS: u32 = 3;

/// Connections kept open between queries. More are opened when more are needed at once.
const IDLE_READERS: usize = 4;

/// The file, which is opened when it is first needed. If that fails, whoever needs it next tries
/// again.
///
/// It is not looked over for damage when it opens: that would read it whole, more than a second for
/// a thousand clips of a few minutes, against the 2 ms that opening takes. A query that finds some
/// has the file made again.
pub(super) struct Database {
    path: PathBuf,
    file: RwLock<File>,
    /// Told each time the file is opened, when it may lack what it had before.
    opened: Box<dyn Fn() + Send + Sync>,
}

#[derive(Debug, Default)]
struct File {
    open: Option<Connections>,
    /// How many times it has been opened, and how many of them because it was damaged.
    openings: u32,
    renewals: u32,
}

/// One connection that writes and as many as it takes to read. With SQLite's write-ahead log a
/// reader sees the last finished write and never waits for the one in progress.
#[derive(Debug)]
struct Connections {
    path: PathBuf,
    // Closed first: whoever closes last puts the log into the file, and a reader cannot.
    readers: Mutex<Vec<Connection>>,
    writer: Mutex<Connection>,
}

impl fmt::Debug for Database {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Database")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Database {
    pub(super) fn new(path: PathBuf, opened: Box<dyn Fn() + Send + Sync>) -> Self {
        Self {
            path,
            file: RwLock::default(),
            opened,
        }
    }

    /// Runs queries that see one same state of the corpus.
    pub(super) fn read<T>(
        &self,
        queries: impl Fn(&Transaction<'_>) -> rusqlite::Result<T>,
    ) -> Result<T, CorpusError> {
        self.with(|file| file.read(&queries))
    }

    /// Makes every change or none.
    pub(super) fn write(
        &self,
        changes: impl Fn(&Transaction<'_>) -> rusqlite::Result<()>,
    ) -> Result<(), CorpusError> {
        self.with(|file| write(&mut lock(&file.writer), &changes))
    }

    /// [`Database::write`], unless another write is in progress: then it does nothing.
    pub(super) fn write_if_idle(
        &self,
        changes: impl Fn(&Transaction<'_>) -> rusqlite::Result<()>,
    ) -> Result<(), CorpusError> {
        self.with(|file| {
            let mut writer = match file.writer.try_lock() {
                Ok(writer) => writer,
                Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                Err(TryLockError::WouldBlock) => return Ok(()),
            };
            write(&mut writer, &changes)
        })
    }

    /// Does some work on the file, once more on a new one if it turns out to be damaged.
    fn with<T>(
        &self,
        work: impl Fn(&Connections) -> rusqlite::Result<T>,
    ) -> Result<T, CorpusError> {
        loop {
            let file = self.file.read().unwrap_or_else(PoisonError::into_inner);
            let openings = file.openings;
            let damage = match &file.open {
                None => None,
                Some(connections) => match work(connections).map_err(CorpusError::from) {
                    Err(CorpusError::Damaged(error)) if file.renewals < RENEWALS => Some(error),
                    answer => return answer,
                },
            };
            drop(file);
            self.open(openings, damage)?;
        }
    }

    /// Opens the file, or makes it again if it is damaged, unless another thread has done it since
    /// it had been opened `openings` times.
    fn open(&self, openings: u32, damage: Option<rusqlite::Error>) -> Result<(), CorpusError> {
        // Nobody is using it from here on.
        let mut file = self.file.write().unwrap_or_else(PoisonError::into_inner);
        if file.openings != openings {
            return Ok(());
        }
        // Windows does not rename a file that is open.
        file.open = None;
        if let Some(error) = damage {
            tracing::error!(%error, "the corpus is damaged");
            set_aside(&self.path)?;
            file.renewals += 1;
        }
        file.open = Some(Connections::open(&self.path)?);
        file.openings += 1;
        drop(file);
        (self.opened)();
        Ok(())
    }
}

impl Connections {
    fn open(path: &Path) -> Result<Self, CorpusError> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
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

    fn read<T>(
        &self,
        queries: impl Fn(&Transaction<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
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
    }
}

enum Opened {
    Ready(Connection),
    /// Not a corpus, or one of another version.
    OtherSchema,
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

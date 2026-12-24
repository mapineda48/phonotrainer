//! Taking the files the application needs out of an archive.

use std::{
    collections::HashSet,
    error::Error,
    fs::File,
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
};

use lzma_rust2::XzReader;
use pt_domain::ports::Monitor;
use zip::{ZipArchive, result::ZipError};

use crate::{
    catalog::ArchiveFormat,
    error::{AssetError, checkpoint},
};

const CHUNK_BYTES: usize = 128 * 1024;

/// Writes each member directly in `folder`, under the last part of its name. Nothing else in the
/// archive is looked at, so no name in it decides where a file goes.
pub(crate) fn unpack(
    archive: &Path,
    format: ArchiveFormat,
    root: &str,
    members: &[&str],
    folder: &Path,
    monitor: &dyn Monitor,
) -> Result<(), AssetError> {
    let file = File::open(archive).map_err(|error| AssetError::file(archive, error))?;
    match format {
        ArchiveFormat::Zip => {
            let mut archive = ZipArchive::new(BufReader::new(file)).map_err(bad)?;
            for member in members {
                let mut source = archive
                    .by_name(&format!("{root}{member}"))
                    .map_err(|error| match error {
                        ZipError::FileNotFound => AssetError::MissingMember {
                            member: (*member).to_owned(),
                        },
                        error => bad(error),
                    })?;
                write_member(&mut source, &destination(folder, member), monitor)?;
            }
            Ok(())
        }
        ArchiveFormat::TarXz => {
            let mut archive = tar::Archive::new(XzReader::new(BufReader::new(file), true));
            let mut missing: HashSet<&str> = members.iter().copied().collect();
            for entry in archive.entries().map_err(bad)? {
                checkpoint(monitor)?;
                let mut entry = entry.map_err(bad)?;
                let name = entry.path().map_err(bad)?.to_string_lossy().into_owned();
                let Some(member) = name.strip_prefix(root).and_then(|name| missing.take(name))
                else {
                    continue;
                };
                write_member(&mut entry, &destination(folder, member), monitor)?;
                if missing.is_empty() {
                    break;
                }
            }
            match missing.into_iter().next() {
                Some(member) => Err(AssetError::MissingMember {
                    member: member.to_owned(),
                }),
                None => Ok(()),
            }
        }
    }
}

pub(crate) fn base_name(member: &str) -> &str {
    member.rsplit('/').next().unwrap_or(member)
}

fn destination(folder: &Path, member: &str) -> PathBuf {
    folder.join(base_name(member))
}

fn write_member(
    source: &mut impl Read,
    path: &Path,
    monitor: &dyn Monitor,
) -> Result<(), AssetError> {
    let failed = |error| AssetError::file(path, error);
    let mut target = File::create_new(path).map_err(failed)?;
    let mut buffer = vec![0; CHUNK_BYTES];
    loop {
        checkpoint(monitor)?;
        let read = source.read(&mut buffer).map_err(bad)?;
        if read == 0 {
            return target.sync_all().map_err(failed);
        }
        target.write_all(&buffer[..read]).map_err(failed)?;
    }
}

fn bad(error: impl Into<Box<dyn Error + Send + Sync>>) -> AssetError {
    AssetError::BadArchive(error.into())
}

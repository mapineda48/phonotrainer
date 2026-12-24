//! Downloads the whole catalog, 3.9 GB, from its real sources. Run it after changing an entry:
//!
//! ```text
//! PT_ASSETS_DIR=<folder> cargo test -p pt-assets --test real_downloads -- --ignored --nocapture
//! ```
#![cfg(test)]

use std::{
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
    time::Instant,
};

use pt_assets::{
    Asset, Platform, Store, Tool, Update,
    catalog::{MODELS, TOOLS},
};
use pt_domain::ports::{Monitor, Unmonitored};

fn directory() -> PathBuf {
    env::var_os("PT_ASSETS_DIR")
        .expect("PT_ASSETS_DIR says where to download to")
        .into()
}

struct Tenths(AtomicU32);

impl Monitor for Tenths {
    fn progress(&self, fraction: f32) {
        let tenth = (fraction * 10.0) as u32;
        if self.0.fetch_max(tenth, Ordering::Relaxed) < tenth {
            print!("{}% ", tenth * 10);
        }
    }

    fn is_cancelled(&self) -> bool {
        false
    }
}

#[test]
#[ignore = "downloads 3.9 GB"]
fn every_entry_of_the_catalog_is_what_it_says() {
    let directory = directory();
    for asset in TOOLS.iter().chain(MODELS) {
        // The programs of the other platform are checked too, away from the ones to use.
        let store = match asset.platform {
            Some(platform) if Platform::current() != Some(platform) => {
                Store::new(directory.join(format!("{platform:?}")))
            }
            _ => Store::new(&directory),
        };
        let asset = Asset {
            platform: None,
            ..*asset
        };
        print!("{} {}: ", asset.id, asset.version);
        let started = Instant::now();
        let path = store
            .install(&asset, &Tenths(AtomicU32::new(0)))
            .unwrap_or_else(|error| panic!("{error:?}"));
        println!("{:.0?} {}", started.elapsed(), path.display());
        assert_eq!(store.installed(&asset), Some(path));
    }
}

#[test]
#[ignore = "downloads yt-dlp"]
fn yt_dlp_is_updated_to_its_last_release() {
    let store = Store::new(directory().join("update"));
    let old = directory().join("update/tools/yt-dlp/2020.1.1");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join(format!("yt-dlp{}", env::consts::EXE_SUFFIX)), "").unwrap();

    let Update::Installed { version, path } = store.update_yt_dlp(&Unmonitored).unwrap() else {
        panic!("it was already current: delete {}", old.display());
    };
    println!("{version} in {}", path.display());
    assert_eq!(store.tool(Tool::YtDlp), Some(path));
    assert!(!old.exists());
    assert_eq!(
        store.update_yt_dlp(&Unmonitored).unwrap(),
        Update::AlreadyCurrent { version }
    );
}

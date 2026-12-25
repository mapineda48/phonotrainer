//! The names of files: how one that a phone sends is kept, and how one is shown.

use std::path::Path;

use pt_domain::ports::phone_library::PhoneError;

use crate::library::media_extensions;

const MAX_CHARS: usize = 200;
/// ext4 takes 255 bytes, and what is made next to a file adds some to its name.
const MAX_BYTES: usize = 200;

/// The name with which the library keeps a file. The same one always gives the same.
pub(super) fn kept(name: &str) -> Result<String, PhoneError> {
    kept_in(name, cfg!(windows))
}

fn kept_in(name: &str, windows: bool) -> Result<String, PhoneError> {
    if name.contains(['/', '\\']) || name.chars().count() > MAX_CHARS {
        return Err(PhoneError::InvalidRequest);
    }
    let mut name: String = name.chars().filter(|c| !c.is_control()).collect();
    let extension = media_extension(&name).ok_or(PhoneError::UnsupportedType)?;
    let extension = format!(".{extension}");
    if windows {
        name = name.replace(['<', '>', ':', '"', '|', '?', '*'], "_");
        if is_device(&name) {
            name.insert(0, '_');
        }
    }
    if name.len() <= MAX_BYTES {
        return Ok(name);
    }
    let end = name.floor_char_boundary(MAX_BYTES - extension.len());
    Ok(format!(
        "{}{extension}",
        name[..end].trim_end_matches([' ', '.'])
    ))
}

/// `aux.mp4` is a device for Windows, whatever comes after the first dot.
fn is_device(name: &str) -> bool {
    let name = name.split('.').next().unwrap_or_default().trim_end();
    let name = name.to_ascii_uppercase();
    let is_port = |number: &str| {
        let mut digits = number.chars();
        matches!(digits.next(), Some('1'..='9' | '¹' | '²' | '³')) && digits.next().is_none()
    };
    matches!(&*name, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"]
            .iter()
            .any(|port| name.strip_prefix(port).is_some_and(is_port))
}

fn media_extension(name: &str) -> Option<&str> {
    let extension = Path::new(name).extension()?.to_str()?;
    media_extensions()
        .any(|known| known.eq_ignore_ascii_case(extension))
        .then_some(extension)
}

/// The last part of a path of any system: a library may have been in another one.
pub(super) fn base(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}

/// The name without the extension of a media file.
pub(super) fn title(name: &str) -> &str {
    let name = base(name);
    match media_extension(name) {
        Some(extension) => &name[..name.len() - extension.len() - 1],
        None => name,
    }
}

/// [`title`], without the ` [id]` that yt-dlp puts after the title of a video.
pub(super) fn title_of_download(name: &str) -> &str {
    let title = title(name);
    let video = title
        .strip_suffix(']')
        .and_then(|rest| rest.rsplit_once(" ["))
        .filter(|(title, id)| !title.is_empty() && !id.is_empty() && !id.contains([' ', '[', ']']));
    video.map_or(title, |(title, _)| title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_its_name_as_far_as_the_system_lets_it() {
        for (name, windows, unix) in [
            ("VID_0001.mp4", "VID_0001.mp4", "VID_0001.mp4"),
            ("Una señal.M4A", "Una señal.M4A", "Una señal.M4A"),
            ("at 10:30?.mp4", "at 10_30_.mp4", "at 10:30?.mp4"),
            ("aux.mp4", "_aux.mp4", "aux.mp4"),
            ("Com1 .tar.mp4", "_Com1 .tar.mp4", "Com1 .tar.mp4"),
            ("LPT².mp4", "_LPT².mp4", "LPT².mp4"),
            ("com10.mp4", "com10.mp4", "com10.mp4"),
            ("a\u{7}\nb.mp4", "ab.mp4", "ab.mp4"),
            ("--exec=x.mp4", "--exec=x.mp4", "--exec=x.mp4"),
        ] {
            assert_eq!(kept_in(name, true).as_deref(), Ok(windows));
            assert_eq!(kept_in(name, false).as_deref(), Ok(unix));
        }
    }

    #[test]
    fn a_long_name_is_cut_between_letters_and_keeps_its_extension() {
        let kept = kept_in(&format!("{}.webm", "語".repeat(150)), true).unwrap();
        assert_eq!(kept, format!("{}.webm", "語".repeat(65)));
        assert_eq!(kept_in(&kept, true).unwrap(), kept);
    }

    #[test]
    fn a_path_and_what_is_not_media_are_refused() {
        for path in ["../a.mp4", "C:\\a.mp4", "/a.mp4", &"a".repeat(201)] {
            assert_eq!(kept(path), Err(PhoneError::InvalidRequest), "{path}");
        }
        for name in ["", "mp4", ".mp4", "a", "a.exe", "a.mp4.", "a.mp4 "] {
            assert_eq!(kept(name), Err(PhoneError::UnsupportedType), "{name}");
        }
    }

    #[test]
    fn a_title_is_the_name_without_what_the_learner_does_not_read() {
        assert_eq!(title("/home/me/Mr. Smith.mp4"), "Mr. Smith");
        assert_eq!(title("C:\\clips\\Mr. Smith"), "Mr. Smith");
        assert_eq!(title("take [2].mp4"), "take [2]");
        for (name, expected) in [
            ("Ordering coffee [abc-123_x].mp4", "Ordering coffee"),
            ("A [b] c [abc].webm", "A [b] c"),
            ("Live [part two].mp4", "Live [part two]"),
            ("[abc].mp4", "[abc]"),
            ("No id", "No id"),
        ] {
            assert_eq!(title_of_download(name), expected);
        }
    }
}

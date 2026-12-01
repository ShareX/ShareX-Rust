//! The messages of the .NET exceptions the C# editor puts in its error boxes (`Could not open "{0}": {1}`), so a file
//! that can't be read or written reads the same in the port (measured on the C# Pixel editor, #968):
//!
//! - An image that can't be opened, for whatever reason (not an image, empty, cut short, too large, or a file that
//!   can't be read: SkiaSharp's `SKCodec.Create` gives `null` then), throws `new InvalidDataException()`, whose message
//!   is [`INVALID_DATA`]. So does a palette file with no colours.
//! - Reading a text palette (`File.ReadAllLines`) or writing a palette (`File.WriteAllText`, `File.WriteAllBytes`)
//!   throws the file system's exception, whose message names the full path: [`io_message`].

use std::io;
use std::path::Path;

/// `InvalidDataException()`'s message.
pub(crate) const INVALID_DATA: &str = "Found invalid data while decoding.";

/// The error C# shows for an image or palette it can't make sense of.
pub(crate) fn invalid_data() -> anyhow::Error {
    anyhow::anyhow!(INVALID_DATA)
}

/// The message of the exception .NET's file methods throw for `error` on `path`: `FileNotFoundException`,
/// `DirectoryNotFoundException`, `UnauthorizedAccessException` or the `IOException` of a file another program holds
/// (Windows' sharing violation). Any other system error is the system's text and the quoted path, as .NET words an
/// `IOException` it has no special sentence for.
fn io_message(error: &io::Error, path: &Path) -> String {
    let p = path.display();
    match error.kind() {
        io::ErrorKind::NotFound if path.parent().is_some_and(|d| !d.as_os_str().is_empty() && !d.exists()) => {
            format!("Could not find a part of the path '{p}'.")
        }
        io::ErrorKind::NotFound => format!("Could not find file '{p}'."),
        // .NET reports a folder opened as a file as denied too.
        io::ErrorKind::PermissionDenied | io::ErrorKind::IsADirectory => format!("Access to the path '{p}' is denied."),
        _ if crate::sys::is_sharing_violation(error) => {
            format!("The process cannot access the file '{p}' because it is being used by another process.")
        }
        _ => match error.raw_os_error() {
            Some(code) => {
                let text = io::Error::from_raw_os_error(code).to_string();
                let text = text.strip_suffix(&format!(" (os error {code})")).unwrap_or(&text).trim_end();
                format!("{text} : '{p}'{}", crate::sys::IO_ERROR_END)
            }
            None => error.to_string(),
        },
    }
}

/// [`io_message`] as an error.
pub(crate) fn io_error(error: &io::Error, path: &Path) -> anyhow::Error {
    anyhow::anyhow!(io_message(error, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_errors_read_as_dotnet_writes_them() {
        let dir = std::env::temp_dir().join(format!("px-net-errors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("missing.gpl");
        let e = std::fs::read(&missing).unwrap_err();
        assert_eq!(io_message(&e, &missing), format!("Could not find file '{}'.", missing.display()));
        let deeper = dir.join("no-such-folder").join("x.gpl");
        let e = std::fs::read(&deeper).unwrap_err();
        assert_eq!(io_message(&e, &deeper), format!("Could not find a part of the path '{}'.", deeper.display()));
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        assert_eq!(io_message(&denied, &missing), format!("Access to the path '{}' is denied.", missing.display()));
        if let Some(sharing) = crate::sys::sharing_violation() {
            assert_eq!(
                io_message(&sharing, &missing),
                format!("The process cannot access the file '{}' because it is being used by another process.", missing.display())
            );
        }
        let other = io::Error::other("disk on fire");
        assert_eq!(io_message(&other, &missing), "disk on fire");
        // Any other system error: its text, then the quoted path.
        let system = io::Error::from_raw_os_error(28);
        let text = system.to_string();
        let text = text.strip_suffix(" (os error 28)").unwrap().trim_end().to_owned();
        assert_eq!(io_message(&system, &missing), format!("{text} : '{}'{}", missing.display(), crate::sys::IO_ERROR_END));
        assert_eq!(format!("{:#}", invalid_data()), INVALID_DATA);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

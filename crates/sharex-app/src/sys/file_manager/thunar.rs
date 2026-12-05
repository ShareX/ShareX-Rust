//! Thunar Send To entry (`~/.local/share/Thunar/sendto/*.desktop`): Thunar reads one application entry per item of its
//! Send To submenu from that folder, so ShareX never edits Thunar's own `uca.xml`. An entry without `MimeType` is
//! offered for every file and folder; one with `%f` is hidden when more than one file is selected.

use super::{exec_line, header, Action};
use std::path::Path;

pub fn file_name(action: Action) -> String {
    format!("sharex-{}.desktop", action.id())
}

pub fn build(exe: &Path, action: Action, label: &str) -> String {
    // `all/allfiles` is a KDE type that GIO does not know: Thunar would match nothing with it, so the upload entry has
    // no `MimeType` at all.
    let mime = match action {
        Action::Upload => String::new(),
        Action::EditImage => format!("MimeType={}\n", action.mime_types()),
    };
    format!(
        "{header}[Desktop Entry]\nType=Application\nVersion=1.0\nName={name}\nExec={exec}\n{mime}Terminal=false\nStartupNotify=false\n",
        header = header(&[action]),
        name = super::desktop_value(label),
        exec = exec_line(exe, action, action.field_code()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_upload_entry_is_written_exactly_and_applies_to_everything() {
        let text = build(Path::new("/opt/Share X/sharex"), Action::Upload, "Upload with ShareX");
        assert_eq!(
            text,
            "# Created by ShareX\n# ShareX-Action: upload\n[Desktop Entry]\nType=Application\nVersion=1.0\nName=Upload with ShareX\nExec=\"/opt/Share X/sharex\" %F\nTerminal=false\nStartupNotify=false\n"
        );
        assert_eq!(file_name(Action::Upload), "sharex-upload.desktop");
    }

    #[test]
    fn the_image_editor_entry_applies_to_images_and_takes_one_file() {
        let text = build(Path::new("/usr/bin/sharex"), Action::EditImage, "Edit");
        assert!(text.contains("MimeType=image/*;\n"), "{text}");
        assert!(text.contains("Exec=\"/usr/bin/sharex\" -ImageEditor %f\n"), "{text}");
        assert_eq!(file_name(Action::EditImage), "sharex-edit-image.desktop");
    }
}

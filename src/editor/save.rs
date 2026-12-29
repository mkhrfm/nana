//! Saving and save conflict state.
use super::*;

impl Editor {
    pub(super) fn begin_conflict_save_as(&mut self) {
        self.command_mode = true;
        self.save_conflict_prompt = None;
        self.save_as_prompt = true;
        self.save_as_completion = None;
        self.save_as_directory = Some(
            self.path
                .parent()
                .unwrap_or(&self.save_directory)
                .to_owned(),
        );
        self.save_as_input.clear();
        self.save_as_input.set_cursor(0, false);
    }

    pub(super) fn report_save_error(&mut self, error: io::Error) {
        self.quit_after_save = false;
        if crate::document::offers_save_as(&error) {
            self.begin_conflict_save_as();
        }
        self.command_error = Some((error.to_string(), Instant::now() + COMMAND_ERROR_DURATION));
    }

    pub(super) fn save_document(&mut self) -> io::Result<()> {
        if self.read_only {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Cannot save in read-only mode",
            ));
        }
        self.document.save()?;
        self.finish_save();
        Ok(())
    }
    pub(super) fn finish_save(&mut self) {
        for snapshot in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            snapshot.document.inherit_save_target(&self.document);
        }
        self.untitled = false;
        self.dirty = false;
        self.saved_version = self.history_version;
        self.last_edit_group = None;
        if self.quit_after_save {
            self.quit_after_save = false;
            self.quit_requested = true;
        }
    }
    pub(super) fn save_as(&mut self, name: &str) -> io::Result<()> {
        if self.read_only {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Cannot save in read-only mode",
            ));
        }
        let candidate = PathBuf::from(name);
        if candidate.file_name() != Some(candidate.as_os_str()) {
            return Err(io::Error::other(
                "Enter a filename in the current directory",
            ));
        }
        let directory = self
            .save_as_directory
            .as_deref()
            .unwrap_or(&self.save_directory);
        let path = directory.join(candidate);
        let same_path = path == self.path
            || (path.file_name() == self.path.file_name()
                && path
                    .parent()
                    .and_then(|parent| fs::canonicalize(parent).ok())
                    == self
                        .path
                        .parent()
                        .filter(|parent| !parent.as_os_str().is_empty())
                        .unwrap_or(std::path::Path::new("."))
                        .canonicalize()
                        .ok())
            || (path.exists() && fs::canonicalize(&path).ok().as_ref() == Some(&self.path));
        if !self.untitled && same_path {
            return Err(io::Error::other(
                "Cannot use the name of the currently open file",
            ));
        }
        self.path = self.document.save_as_new(&path)?.to_owned();
        self.finish_save();
        Ok(())
    }
}

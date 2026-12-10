//! Local save discovery without loading or mutating a campaign.
use std::path::{Path, PathBuf};
use winit::keyboard::KeyCode;

struct Entry {
    path: PathBuf,
    name: String,
    bytes: u64,
}

pub(crate) struct SaveBrowser {
    entries: Vec<Entry>,
    matches: Vec<usize>,
    query: String,
    editing: bool,
    selected: usize,
    confirming: bool,
}

pub(crate) struct BrowserView {
    pub rows: Vec<String>,
    pub selected: usize,
    pub start: usize,
    pub total: usize,
    pub query: String,
    pub confirming: bool,
}

impl SaveBrowser {
    pub(crate) fn open(directory: &Path) -> Result<Self, String> {
        let mut entries = Vec::new();
        let files = match std::fs::read_dir(directory) {
            Ok(files) => Some(files),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("Cannot browse saves: {error}")),
        };
        for file in files.into_iter().flatten() {
            let file = file.map_err(|error| format!("Cannot list saves: {error}"))?;
            if !file
                .file_type()
                .map_err(|error| error.to_string())?
                .is_file()
            {
                continue;
            }
            let path = file.path();
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("sav"))
            {
                continue;
            }
            let metadata = file.metadata().map_err(|error| error.to_string())?;
            let name = file
                .file_name()
                .to_string_lossy()
                .chars()
                .map(|c| {
                    if c.is_ascii_graphic() || c == ' ' {
                        c
                    } else {
                        '?'
                    }
                })
                .collect();
            entries.push(Entry {
                path,
                name,
                bytes: metadata.len(),
            });
        }
        entries.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        Ok(Self {
            matches: (0..entries.len()).collect(),
            entries,
            query: String::new(),
            editing: false,
            selected: 0,
            confirming: false,
        })
    }

    pub(crate) fn cancel_confirmation(&mut self) -> bool {
        std::mem::take(&mut self.confirming)
    }

    fn refilter(&mut self) {
        let query = self.query.to_ascii_lowercase();
        self.matches = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                entry
                    .name
                    .to_ascii_lowercase()
                    .contains(&query)
                    .then_some(index)
            })
            .collect();
        self.selected = 0;
        self.confirming = false;
    }

    pub(crate) fn text(&mut self, text: &str) {
        if self.editing {
            self.query.extend(
                text.chars()
                    .filter(|c| c.is_ascii_graphic() || *c == ' ')
                    .take(crate::live::REFERENCE_QUERY_MAX_LEN.saturating_sub(self.query.len())),
            );
            self.refilter();
        }
    }

    pub(crate) fn notice(&self) -> String {
        if self.editing {
            format!("Find: {}_ | Enter confirms, Backspace edits", self.query)
        } else if self.confirming {
            "Enter again: restore selected save; unsaved progress lost.".to_owned()
        } else {
            "Select a save; Enter twice restores it.".to_owned()
        }
    }

    fn filter_key(&mut self, code: KeyCode) -> bool {
        if self.editing {
            match code {
                KeyCode::Enter | KeyCode::NumpadEnter => self.editing = false,
                KeyCode::Backspace => {
                    self.query.pop();
                    self.refilter();
                }
                _ => {}
            }
            return true;
        }
        match code {
            KeyCode::Slash => {
                self.editing = true;
                self.confirming = false;
                true
            }
            KeyCode::Backspace => {
                self.query.clear();
                self.refilter();
                true
            }
            _ => false,
        }
    }

    pub(crate) fn key(&mut self, code: KeyCode) -> Option<PathBuf> {
        if self.filter_key(code) {
            return None;
        }
        if matches!(code, KeyCode::Enter | KeyCode::NumpadEnter) {
            let entry = self.entries.get(*self.matches.get(self.selected)?)?;
            if self.confirming {
                self.confirming = false;
                return Some(entry.path.clone());
            }
            self.confirming = true;
            return None;
        }
        self.confirming = false;
        let last = self.matches.len().saturating_sub(1);
        self.selected = match code {
            KeyCode::ArrowUp => self.selected.saturating_sub(1),
            KeyCode::ArrowDown => self.selected.saturating_add(1).min(last),
            KeyCode::PageUp => self.selected.saturating_sub(10),
            KeyCode::PageDown => self.selected.saturating_add(10).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => self.selected,
        };
        None
    }

    pub(crate) fn view(&self) -> BrowserView {
        let start = self.selected.saturating_sub(9);
        let rows = self
            .matches
            .iter()
            .skip(start)
            .take(10)
            .map(|index| &self.entries[*index])
            .map(|entry| format!("{} | {} KiB", entry.name, entry.bytes.div_ceil(1024)))
            .collect();
        BrowserView {
            rows,
            selected: self.selected,
            start,
            total: self.matches.len(),
            query: self.query.clone(),
            confirming: self.confirming,
        }
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later

//! What the app keeps of each document between two runs, apart from the job itself
//! (`workspace-state/<job-id>.json` in the data folder; `session-rpc.md` 4.9 and 7.1, spec
//! `canvas.md` 12). The canvas windows keep their part under `canvas`, by window: `main` and
//! `window-<n>` for the further windows of the document. The file is read when a window of the
//! document is first drawn and written when the document closes and when the program ends.
//!
//! The file holds the values of the windows and the id of the layout the place of the sheet
//! belongs to, nothing of the content of the job. Other parts of the app add their own keys to
//! the same file; what is not ours is kept as it was.
//!
//! A further window of a document also keeps under its name, in `window`, where it lies, its
//! focus mode and its dock layout (spec `files.md` 15.1); it comes back with the document. A file that is missing or cannot be read
//! gives the defaults, and the next write replaces it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use spork_model::JobId;
use spork_model::library::TemplateParameter;
use spork_session::{DocId, DocumentInfo};

use super::windows::{Geometry, Key, Second};
use crate::canvas::Canvas;
use crate::canvas::flags::{Edit, Flags};
use crate::canvas::saved::Saved;
use crate::workspaces::model::Workspace;
use crate::workspaces::store::write_atomic;

/// The folder in the data folder of the user.
pub const FOLDER: &str = "workspace-state";

/// The version of the file; a file of a later version is read as far as it is understood.
const VERSION: u64 = 1;
/// The key of the canvas windows in the file.
const CANVAS: &str = "canvas";
/// The key, in the entry of a further window, of what it needs to come back.
const WINDOW: &str = "window";
/// The key of what the structure panel hid and locked (spec `ui/panels-core` 6.4).
const STRUCTURE: &str = "structure";
/// The key of the fields shared as template parameters (spec `ui/panels-core` 7.5).
const PARAMETERS: &str = "template_parameters";
/// The key of the target folder of the output (spec `ui/panels-domain` 11.2).
const OUTPUT_DIR: &str = "output_dir";

/// The canvas of each window and document: the main window has the key `None`.
pub type Canvases = HashMap<(Option<Key>, DocId), Canvas>;

/// A further window as the file holds it, under `window` of its entry.
#[derive(Debug, Serialize, Deserialize)]
struct WindowFile {
    rect: [f32; 4],
    #[serde(default)]
    inner: Option<[f32; 2]>,
    #[serde(default)]
    ppp: Option<f32>,
    #[serde(default)]
    maximized: bool,
    #[serde(default)]
    focus_mode: bool,
    /// The layout of the window, in the form of a workspace file.
    dock: Value,
}

impl WindowFile {
    fn of(window: &Second) -> Option<Self> {
        let Geometry {
            rect,
            inner,
            ppp,
            maximized,
        } = window.geometry;
        Some(Self {
            rect,
            inner: Some(inner),
            ppp: Some(ppp),
            maximized,
            focus_mode: window.focus_mode,
            dock: serde_json::from_str(&window.layout.to_json()).ok()?,
        })
    }

    /// The window `number` of `doc`; `None` when the layout is none.
    fn window(self, doc: DocId, number: u32) -> Option<Second> {
        let mut window = Second::new(doc, number);
        let (mut layout, _) = Workspace::from_json(&self.dock.to_string()).ok()?;
        // The id names the document of this run.
        layout.id = window.layout.id.clone();
        window.layout = layout;
        window.focus_mode = self.focus_mode;
        window.geometry = Geometry {
            rect: self.rect,
            inner: self.inner.unwrap_or([self.rect[2], self.rect[3]]),
            ppp: self
                .ppp
                .filter(|ppp| ppp.is_finite() && *ppp > 0.0)
                .unwrap_or(1.0),
            maximized: self.maximized,
        };
        Some(window)
    }
}

/// The name of a window in the file; popouts are not kept (their layout is not either).
fn name_of(scope: Option<&Key>) -> Option<String> {
    match scope {
        None => Some("main".to_owned()),
        Some(Key::Second { number, .. }) => Some(format!("window-{number}")),
        Some(Key::Popout { .. }) => None,
    }
}

/// The files of the open documents.
#[derive(Debug, Default)]
pub struct ViewStates {
    /// The folder of the files; `None` keeps nothing (no data folder, or a measuring run).
    dir: Option<PathBuf>,
    /// The job of each open document: the file is named after it.
    jobs: BTreeMap<DocId, JobId>,
    /// The files that were read, by document.
    files: BTreeMap<DocId, Map<String, Value>>,
    /// The documents whose file holds what a closed window showed, or whose hidden and locked
    /// items changed, and that is not written yet.
    kept: BTreeSet<DocId>,
    /// What the user hid and locked, by document.
    flags: BTreeMap<DocId, Flags>,
    /// The fields shared as template parameters, by document.
    parameters: BTreeMap<DocId, Vec<TemplateParameter>>,
    /// The target folder of the output, by document.
    output_dirs: BTreeMap<DocId, String>,
}

impl ViewStates {
    /// The files in `dir`.
    #[must_use]
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            ..Self::default()
        }
    }

    /// Follows the list of documents: a document that is not in it any more is written, with
    /// the further `windows` it has, and its canvases are dropped; new ones are noted. Returns
    /// the further windows of the new ones, in the order of their numbers.
    pub fn follow(
        &mut self,
        documents: &[DocumentInfo],
        canvases: &mut Canvases,
        windows: &[Second],
    ) -> Vec<Second> {
        let closed: Vec<DocId> = self
            .jobs
            .keys()
            .copied()
            .filter(|doc| !documents.iter().any(|d| d.doc == *doc))
            .collect();
        for doc in closed {
            self.save(doc, canvases, windows);
            canvases.retain(|(_, d), _| *d != doc);
            self.jobs.remove(&doc);
            self.files.remove(&doc);
            self.kept.remove(&doc);
            self.flags.remove(&doc);
            self.parameters.remove(&doc);
            self.output_dirs.remove(&doc);
        }
        let mut restored = Vec::new();
        for info in documents {
            if self.jobs.insert(info.doc, info.job_id).is_none() {
                self.load_flags(info.doc);
                self.load_parameters(info.doc);
                self.load_output_dir(info.doc);
                restored.extend(self.further_windows(info.doc));
            }
        }
        restored
    }

    /// The further windows the file of `doc` kept, by number. An entry that cannot be read
    /// gives no window.
    fn further_windows(&mut self, doc: DocId) -> Vec<Second> {
        let Some(Value::Object(entries)) = self.file(doc).and_then(|file| file.get(CANVAS)) else {
            return Vec::new();
        };
        let mut windows: Vec<Second> = entries
            .iter()
            .filter_map(|(name, entry)| {
                let number: u32 = name.strip_prefix("window-")?.parse().ok()?;
                let value = entry.get(WINDOW).filter(|_| number >= 2)?;
                let window = WindowFile::deserialize(value)
                    .ok()
                    .and_then(|file| file.window(doc, number));
                if window.is_none() {
                    tracing::warn!("workspace-state: the window {name} is not restored");
                }
                window
            })
            .collect();
        windows.sort_by_key(|window| window.number);
        windows
    }

    /// What the user hid and locked in `doc`; nothing for a document that is not known.
    #[must_use]
    pub fn flags(&self, doc: Option<DocId>) -> &Flags {
        doc.and_then(|doc| self.flags.get(&doc))
            .unwrap_or_else(|| Flags::none())
    }

    /// Hides, shows, locks or unlocks an item (the structure panel asked for it). The file is
    /// written when the document closes and when the program ends, as the windows are.
    pub fn edit(&mut self, edit: &Edit) {
        let flags = self.flags.entry(edit.doc).or_default();
        if flags.set(edit.flag, edit.item.clone(), edit.on) {
            self.kept.insert(edit.doc);
        }
    }

    /// The fields of `doc` shared as template parameters; none for a document that is not known.
    #[must_use]
    pub fn parameters(&self, doc: Option<DocId>) -> &[TemplateParameter] {
        doc.and_then(|doc| self.parameters.get(&doc))
            .map_or(&[], Vec::as_slice)
    }

    /// Replaces the shared parameters of `doc` (the inspector shared a field, the page "Vorlage
    /// speichern" changed the table). The file is written when the document closes and when the
    /// program ends.
    pub fn set_parameters(&mut self, doc: DocId, parameters: Vec<TemplateParameter>) {
        if self.parameters(Some(doc)) == parameters.as_slice() {
            return;
        }
        self.parameters.insert(doc, parameters);
        self.kept.insert(doc);
    }

    /// The target folder of the output of `doc`, when the user chose one.
    #[must_use]
    pub fn output_dir(&self, doc: Option<DocId>) -> Option<&str> {
        doc.and_then(|doc| self.output_dirs.get(&doc))
            .map(String::as_str)
    }

    /// Sets or clears the target folder of `doc`. The file is written when the document closes
    /// and when the program ends.
    pub fn set_output_dir(&mut self, doc: DocId, dir: Option<String>) {
        if self.output_dir(Some(doc)) == dir.as_deref() {
            return;
        }
        match dir {
            Some(dir) => self.output_dirs.insert(doc, dir),
            None => self.output_dirs.remove(&doc),
        };
        self.kept.insert(doc);
    }

    /// Reads the target folder a file kept.
    fn load_output_dir(&mut self, doc: DocId) {
        if let Some(dir) = self
            .file(doc)
            .and_then(|file| file.get(OUTPUT_DIR))
            .and_then(Value::as_str)
            .filter(|dir| !dir.is_empty())
            .map(str::to_owned)
        {
            self.output_dirs.insert(doc, dir);
        }
    }

    /// Reads the shared parameters a file kept; what cannot be read counts as none.
    fn load_parameters(&mut self, doc: DocId) {
        let Some(value) = self
            .file(doc)
            .and_then(|file| file.get(PARAMETERS))
            .cloned()
        else {
            return;
        };
        match serde_json::from_value::<Vec<TemplateParameter>>(value) {
            Ok(parameters) if !parameters.is_empty() => {
                self.parameters.insert(doc, parameters);
            }
            Ok(_) => {}
            Err(error) => tracing::warn!("workspace-state: {PARAMETERS} is not valid: {error}"),
        }
    }

    /// Reads the hidden and locked items a file kept; what cannot be read counts as nothing.
    fn load_flags(&mut self, doc: DocId) {
        let Some(value) = self.file(doc).and_then(|file| file.get(STRUCTURE)).cloned() else {
            return;
        };
        match serde_json::from_value::<Flags>(value) {
            Ok(flags) if !flags.is_empty() => {
                self.flags.insert(doc, flags);
            }
            Ok(_) => {}
            Err(error) => tracing::warn!("workspace-state: {STRUCTURE} is not valid: {error}"),
        }
    }

    /// The canvas of the window `scope` for `doc`; a window that is new for the document gets
    /// what its file kept.
    pub fn canvas<'a>(
        &mut self,
        canvases: &'a mut Canvases,
        scope: &Option<Key>,
        doc: DocId,
    ) -> &'a mut Canvas {
        canvases
            .entry((scope.clone(), doc))
            .or_insert_with(|| self.fresh(scope.as_ref(), doc))
    }

    fn fresh(&mut self, scope: Option<&Key>, doc: DocId) -> Canvas {
        let mut canvas = Canvas::new();
        if let Some(saved) = name_of(scope).and_then(|name| self.window(doc, &name)) {
            saved.apply(&mut canvas);
        }
        canvas
    }

    /// What the file of `doc` kept of the window `name`.
    fn window(&mut self, doc: DocId, name: &str) -> Option<Saved> {
        let value = self.file(doc)?.get(CANVAS)?.get(name)?.clone();
        match serde_json::from_value(value) {
            Ok(saved) => Some(saved),
            Err(error) => {
                tracing::warn!("workspace-state: the window {name} is not valid: {error}");
                None
            }
        }
    }

    /// The file of `doc`, read on first use; `None` while the document or the folder is not
    /// known. A file that is not a JSON object is an empty one.
    fn file(&mut self, doc: DocId) -> Option<&mut Map<String, Value>> {
        let (dir, job) = (self.dir.as_ref()?, self.jobs.get(&doc)?);
        let path = dir.join(format!("{job}.json"));
        Some(self.files.entry(doc).or_insert_with(|| {
            match std::fs::read_to_string(&path) {
                Ok(text) => match serde_json::from_str(&text) {
                    Ok(Value::Object(map)) => map,
                    Ok(_) | Err(_) => {
                        tracing::warn!(
                            "{}: not a valid state file, defaults are used",
                            path.display()
                        );
                        Map::new()
                    }
                },
                // No file is the usual case: the document was never open here.
                Err(_) => Map::new(),
            }
        }))
    }

    /// Takes the further window `number` of `doc` out of its file: it was closed while the
    /// document stays open.
    pub fn forget(&mut self, doc: DocId, number: u32) {
        let Some(Value::Object(entries)) = self.file(doc).and_then(|file| file.get_mut(CANVAS))
        else {
            return;
        };
        entries.remove(&format!("window-{number}"));
        self.kept.insert(doc);
    }

    /// Writes the windows of `doc`, the further ones of `further` with their place and layout;
    /// the keys of the file that are not the canvas windows stay, and so do the windows that
    /// were not open in this run.
    pub fn save(&mut self, doc: DocId, canvases: &Canvases, further: &[Second]) {
        let further: Vec<(u32, Value)> = further
            .iter()
            .filter(|window| window.doc == doc)
            .filter_map(|window| {
                let file = WindowFile::of(window)?;
                Some((window.number, serde_json::to_value(file).ok()?))
            })
            .collect();
        let windows: Vec<(String, Saved)> = canvases
            .iter()
            .filter(|((_, d), _)| *d == doc)
            .filter_map(|((scope, _), canvas)| Some((name_of(scope.as_ref())?, Saved::of(canvas))))
            .collect();
        if windows.is_empty() && further.is_empty() && !self.kept.contains(&doc) {
            return;
        }
        let Some(dir) = self.dir.clone() else { return };
        let Some(job) = self.jobs.get(&doc).copied() else {
            return;
        };
        let flags = self.flags.get(&doc).cloned();
        let parameters = self.parameters.get(&doc).cloned().unwrap_or_default();
        let output_dir = self.output_dirs.get(&doc).cloned();
        let Some(file) = self.file(doc) else { return };
        file.insert("version".to_owned(), VERSION.into());
        let mut kept = match file.remove(CANVAS) {
            Some(Value::Object(map)) => map,
            _ => Map::new(),
        };
        for (name, saved) in windows {
            if let Ok(mut value) = serde_json::to_value(saved) {
                // What the window needs to come back stays unless it is written again below.
                if let Some(window) = kept.get(&name).and_then(|entry| entry.get(WINDOW)) {
                    value[WINDOW] = window.clone();
                }
                kept.insert(name, value);
            }
        }
        for (number, window) in further {
            let entry = kept
                .entry(format!("window-{number}"))
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(entry) = entry {
                entry.insert(WINDOW.to_owned(), window);
            }
        }
        file.insert(CANVAS.to_owned(), Value::Object(kept));
        match flags.filter(|flags| !flags.is_empty()) {
            Some(flags) => {
                if let Ok(value) = serde_json::to_value(flags) {
                    file.insert(STRUCTURE.to_owned(), value);
                }
            }
            None => {
                file.remove(STRUCTURE);
            }
        }
        if parameters.is_empty() {
            file.remove(PARAMETERS);
        } else if let Ok(value) = serde_json::to_value(parameters) {
            file.insert(PARAMETERS.to_owned(), value);
        }
        match output_dir {
            Some(dir) => {
                file.insert(OUTPUT_DIR.to_owned(), Value::String(dir));
            }
            None => {
                file.remove(OUTPUT_DIR);
            }
        }
        let path = dir.join(format!("{job}.json"));
        let mut text = serde_json::to_string_pretty(&Value::Object(file.clone()))
            .unwrap_or_else(|_| "{}".to_owned());
        text.push('\n');
        if let Err(error) = write_atomic(&path, &text) {
            tracing::warn!("{}: {error}", path.display());
        }
        self.kept.remove(&doc);
    }

    /// Writes the files of all open documents (the program ends).
    pub fn save_all(&mut self, canvases: &Canvases, further: &[Second]) {
        let docs: Vec<DocId> = self.jobs.keys().copied().collect();
        for doc in docs {
            self.save(doc, canvases, further);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::canvas::{Change, Preset, WindowView};
    use crate::panels::PanelId;

    fn info() -> DocumentInfo {
        serde_json::from_value(json!({
            "doc": 1,
            "job_id": "00000000-0000-0000-0000-000000000001",
            "name": "Job",
            "path": null,
            "dirty": false,
            "read_only": false,
            "revision": 1,
        }))
        .expect("a document")
    }

    #[test]
    fn only_the_windows_of_a_document_have_a_name() {
        assert_eq!(name_of(None).as_deref(), Some("main"));
        let second = Key::Second {
            doc: DocId(1),
            number: 3,
        };
        assert_eq!(name_of(Some(&second)).as_deref(), Some("window-3"));
        let popout = Key::Popout {
            workspace: "impose".to_owned(),
            panel: PanelId::History,
        };
        assert_eq!(name_of(Some(&popout)), None);
    }

    #[test]
    fn without_a_folder_nothing_is_kept_and_a_closed_document_takes_its_canvases_along() {
        let mut states = ViewStates::default();
        let mut canvases = Canvases::new();
        states.follow(&[info()], &mut canvases, &[]);
        states
            .canvas(&mut canvases, &None, DocId(1))
            .apply(Change::Preset(Preset::All));
        states.save(DocId(1), &canvases, &[]);
        states.follow(&[], &mut canvases, &[]);
        assert!(canvases.is_empty());
        states.follow(&[info()], &mut canvases, &[]);
        assert_eq!(
            states.canvas(&mut canvases, &None, DocId(1)).view,
            WindowView::default()
        );
    }

    #[test]
    fn a_document_that_the_shell_does_not_know_yet_has_no_file() {
        let data = tempfile::tempdir().expect("a folder");
        let mut states = ViewStates::new(Some(data.path().to_path_buf()));
        let mut canvases = Canvases::new();
        // The canvas is drawn before the list of documents named the job: defaults, no file.
        let canvas = states.canvas(&mut canvases, &None, DocId(1));
        assert_eq!(canvas.view, WindowView::default());
        states.save(DocId(1), &canvases, &[]);
        assert_eq!(
            std::fs::read_dir(data.path()).expect("the folder").count(),
            0
        );
    }

    #[test]
    fn the_target_folder_of_the_output_is_kept_in_the_file_of_the_document() {
        let data = tempfile::tempdir().expect("a folder");
        let mut canvases = Canvases::new();
        let mut states = ViewStates::new(Some(data.path().to_path_buf()));
        states.follow(&[info()], &mut canvases, &[]);
        assert_eq!(states.output_dir(Some(DocId(1))), None);
        states.set_output_dir(DocId(1), Some("/export/ausgabe".into()));
        states.follow(&[], &mut canvases, &[]);
        assert_eq!(states.output_dir(Some(DocId(1))), None);

        let mut again = ViewStates::new(Some(data.path().to_path_buf()));
        again.follow(&[info()], &mut canvases, &[]);
        assert_eq!(again.output_dir(Some(DocId(1))), Some("/export/ausgabe"));
        // Cleared, the key leaves the file.
        again.set_output_dir(DocId(1), None);
        again.follow(&[], &mut canvases, &[]);
        let mut third = ViewStates::new(Some(data.path().to_path_buf()));
        third.follow(&[info()], &mut canvases, &[]);
        assert_eq!(third.output_dir(Some(DocId(1))), None);
    }

    #[test]
    fn the_shared_parameters_of_a_document_are_kept_in_its_file() {
        let data = tempfile::tempdir().expect("a folder");
        let mut canvases = Canvases::new();
        let parameter: TemplateParameter = serde_json::from_value(json!({
            "name": "spine",
            "label": "Bundsteg",
            "kind": "length",
            "default": "10mm",
            "bindings": [{
                "target": {"kind": "layout", "id": "0190d3a0-0000-8000-8000-000000000001"},
                "pointer": "/generator/cell/spine",
            }],
        }))
        .expect("a parameter");
        let mut states = ViewStates::new(Some(data.path().to_path_buf()));
        states.follow(&[info()], &mut canvases, &[]);
        assert!(states.parameters(Some(DocId(1))).is_empty());
        states.set_parameters(DocId(1), vec![parameter.clone()]);
        // The document closes: the file is written.
        states.follow(&[], &mut canvases, &[]);
        assert!(states.parameters(Some(DocId(1))).is_empty());

        let mut again = ViewStates::new(Some(data.path().to_path_buf()));
        again.follow(&[info()], &mut canvases, &[]);
        assert_eq!(again.parameters(Some(DocId(1))), [parameter]);
        // None left: the key goes from the file.
        again.set_parameters(DocId(1), Vec::new());
        again.save_all(&canvases, &[]);
        let file = std::fs::read_to_string(
            data.path()
                .join("00000000-0000-0000-0000-000000000001.json"),
        )
        .expect("the file");
        assert!(!file.contains(PARAMETERS), "{file}");
    }
}

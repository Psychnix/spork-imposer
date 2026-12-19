// SPDX-License-Identifier: GPL-3.0-or-later

//! What the panel "Layout suggestions" asks of the session beyond its task: the first sheet of a
//! suggestion for the picture on its card (`preview_suggestion`, `panels-core.md` 10.3, PC8).

use spork_model::suggest::Suggestion;
use spork_session::{DocId, Request, Response};

use super::Shell;
use crate::session::SuggestionPreview;

impl Shell {
    /// Asks for the sheet of the suggestion at `index`, unless it was asked for already. A
    /// refusal is not a toast: the card keeps its plain picture.
    pub(super) fn preview_suggestion(
        &mut self,
        doc: DocId,
        index: usize,
        suggestion: Box<Suggestion>,
    ) {
        let key = (doc, suggestion.layout.id, index);
        let previews = &mut self.connection.state_mut().suggestion_previews;
        if previews.contains_key(&key) {
            return;
        }
        // Only the previews of the newest list of a document are kept.
        previews.retain(|(d, layout, _), _| *d != doc || *layout == key.1);
        previews.insert(key, SuggestionPreview::Asked);
        self.connection.request(
            Request::PreviewSuggestion { doc, suggestion },
            move |state, result| {
                let preview = match result {
                    Ok(Response::Sheet { sheet }) => SuggestionPreview::Sheet(sheet),
                    _ => SuggestionPreview::Failed,
                };
                if let Some(slot) = state.suggestion_previews.get_mut(&key) {
                    *slot = preview;
                }
            },
        );
    }
}

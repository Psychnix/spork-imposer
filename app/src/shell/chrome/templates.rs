// SPDX-License-Identifier: GPL-3.0-or-later

//! What the template gallery and the page "Vorlage speichern" ask of the session
//! (`docs/specs/ui/panels-core.md` 7.4, 7.5): the list of templates, a new job made from one, a
//! template applied to a job, and a job saved as a template. How each went goes into the state
//! under the number the panel gave it, so the panel shows a refusal at its form.

use spork_session::{Command, Label, Request, Response, TaskSpec};

use super::{Shell, TemplateOp};
use crate::session::TemplateRun;

impl Shell {
    /// A job a template replaced has new objects: the parameters shared on the old ones go. A
    /// template applied from the quick start (its card "Template") ends the quick start: the
    /// document goes on in the imposition workspace.
    pub(super) fn follow_replaced_jobs(&mut self, ctx: &egui::Context) {
        let replaced = std::mem::take(&mut self.connection.state_mut().replaced_jobs);
        for doc in replaced {
            self.view_states.set_parameters(doc, Vec::new());
            let in_start = self.connection.state().start_docs.contains(&doc)
                || self.workspace_of.get(&doc).map(String::as_str)
                    == Some(crate::workspaces::START);
            if in_start {
                crate::panels::quickstart::forget(ctx, doc);
                self.finish_quickstart(doc);
            }
        }
    }

    /// Asks for the templates of the library, unless the list is there or on its way.
    pub(super) fn load_templates(&mut self) {
        if !self.connection.state_mut().want_templates() {
            return;
        }
        self.connection
            .request(Request::ListTemplates, move |state, result| match result {
                Ok(Response::Templates { items }) => state.set_templates(items),
                Ok(_) => state.set_templates(Vec::new()),
                Err(error) => {
                    state.set_templates(Vec::new());
                    state.report(error);
                }
            });
    }

    /// Sends what the panel asked for.
    pub(super) fn template_op(&mut self, op: TemplateOp) {
        match op {
            TemplateOp::New {
                template,
                params,
                files,
                ticket,
            } => {
                let spec = TaskSpec::NewFromTemplate {
                    template,
                    params,
                    files,
                };
                let for_store = spec.clone();
                self.connection.state_mut().template_runs.remove(&ticket);
                // The document the task makes is opened by `document_opened`, in the workspace
                // of the imposition like any other document that was opened.
                self.connection.request(
                    Request::StartTask {
                        task: Box::new(spec),
                    },
                    move |state, result| match result {
                        Ok(Response::TaskStarted { task }) => {
                            state.tasks.started(task, for_store);
                            state
                                .template_runs
                                .insert(ticket, TemplateRun::Started(task));
                        }
                        Ok(_) => {}
                        Err(error) => {
                            state
                                .template_runs
                                .insert(ticket, TemplateRun::Failed(error));
                        }
                    },
                );
            }
            TemplateOp::Apply {
                doc,
                template,
                params,
                ticket,
            } => {
                self.connection.state_mut().template_runs.remove(&ticket);
                self.connection.request(
                    Request::InstantiateTemplate {
                        doc,
                        template,
                        params,
                    },
                    move |state, result| match result {
                        // The job is made from the document at `revision`: the transaction is
                        // refused when the document changed in between, so no edit is lost; the
                        // template counts as applied only once the replacement is committed.
                        Ok(Response::Job { job, revision }) => {
                            state.transact(
                                doc,
                                vec![
                                    Request::BeginTx {
                                        doc,
                                        label: Some(Label::new("history-apply-template")),
                                        if_revision: Some(revision),
                                    },
                                    Request::Dispatch {
                                        doc,
                                        command: Command::ReplaceJob { job },
                                        if_revision: None,
                                    },
                                    Request::CommitTx { doc },
                                ],
                                move |state, result| {
                                    let run = match result {
                                        Ok(()) => {
                                            state.replaced_jobs.push(doc);
                                            TemplateRun::Done(None)
                                        }
                                        Err(error) => TemplateRun::Failed(error),
                                    };
                                    state.template_runs.insert(ticket, run);
                                },
                            );
                        }
                        Ok(_) => {}
                        Err(error) => {
                            state
                                .template_runs
                                .insert(ticket, TemplateRun::Failed(error));
                        }
                    },
                );
            }
            TemplateOp::Save {
                doc,
                id,
                name,
                parameters,
                layer,
                done,
                ticket,
            } => {
                self.connection.state_mut().template_runs.remove(&ticket);
                self.connection.request(
                    Request::SaveTemplate {
                        doc,
                        id,
                        name,
                        parameters,
                        layer,
                    },
                    move |state, result| match result {
                        Ok(Response::AssetSaved { path }) => {
                            state.forget_library();
                            state.tell(format!("{done} {path}"));
                            state
                                .template_runs
                                .insert(ticket, TemplateRun::Done(Some(path)));
                        }
                        Ok(_) => {
                            state.forget_library();
                            state.tell(done);
                            state.template_runs.insert(ticket, TemplateRun::Done(None));
                        }
                        Err(error) => {
                            state
                                .template_runs
                                .insert(ticket, TemplateRun::Failed(error));
                        }
                    },
                );
            }
        }
    }
}

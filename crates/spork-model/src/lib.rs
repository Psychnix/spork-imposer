// SPDX-License-Identifier: GPL-3.0-or-later

//! Domain model of imposition jobs (plan chapter 4): entities with serde and JSON schemas,
//! structural validation, migration of stored files.
//!
//! The model holds no randomness, no system time and no unordered maps (ADR-0016): the same
//! input always gives the same bytes.

pub mod analysis;
pub mod common;
pub mod compose;
pub mod data;
pub mod drawing;
pub mod imposed;
pub mod issue;
pub mod job;
pub mod layout;
pub mod library;
pub mod marks;
pub mod migrate;
pub mod output;
pub mod schema;
pub mod suggest;
pub mod validate;

pub use common::{
    AssetId, Count, EntityPath, GangItemId, IdGen, JobId, LayoutId, List, MarkId, PageId, PartId,
    ProductId, PropertyPath, SeededIdGen, SlotId, SourceId,
};
pub use data::{DataFormat, DataSource, Delimiter, TextEncoding};
pub use imposed::{ImposedJob, ImposedSheet, JobStats, Placement, SheetKey, Surface};
pub use issue::{Issue, IssueCode, IssueLoc, Severity};
pub use job::{Job, LogicalPage, Product, ProductPart, RenderContext, SCHEMA_VERSION, SourceDoc};
pub use layout::{Generator, Layout};
pub use library::{
    ASSET_SCHEMA_VERSION, Asset, AssetFile, AssetKind, AssetRef, JobTemplate, LibrarySnapshots,
};
pub use migrate::{
    LoadError, Loaded, MigrateError, load_asset, load_job, load_template, to_file_string,
};
pub use validate::validate;

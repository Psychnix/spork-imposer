// SPDX-License-Identifier: GPL-3.0-or-later
//
// Thin C++ shim around qpdf for spork-qpdf (ADR-0004). Only what the Rust side needs;
// all qpdf exceptions become Rust errors through cxx.

#pragma once

#include "rust/cxx.h"

#include <qpdf/QPDF.hh>

#include <cstddef>
#include <memory>
#include <string>
#include <vector>

namespace spork_qpdf {

struct Rect;
struct PageInfo;
struct PageSpec;
struct ObjRef;
struct LayerRef;
struct WriteSpec;
struct BaseInfo;
struct BaseObject;
struct CheckReport;
struct PageScan;
struct DocScan;

// Results of scanned forms and patterns of one document, reused across pages (scan.cc).
struct ScanCache;

// One qpdf document (a source or the output).
class Doc {
  public:
    Doc();
    ~Doc();
    QPDF qpdf;
    std::unique_ptr<ScanCache> scan_cache;
    // Problems the shim found itself (not qpdf warnings), for take_repairs.
    std::vector<std::string> notes;
    // File data of a document opened from memory; qpdf reads it until the end.
    std::string memory;
};

rust::String qpdf_version();

std::unique_ptr<Doc> open_file(rust::Str path, rust::Str password);
std::unique_ptr<Doc> open_memory(rust::Slice<std::uint8_t const> data, rust::Str description);
std::unique_ptr<Doc> empty_doc();

std::size_t page_count(Doc& doc);
PageInfo page_info(Doc& doc, std::size_t index);
rust::Vec<rust::String> take_warnings(Doc& doc);
rust::Vec<rust::String> take_repairs(Doc& doc);

DocScan scan_document(Doc& doc);
PageScan scan_page(Doc& doc, std::size_t index);

ObjRef import_page_as_form(Doc& target, Doc& source, std::size_t index, bool bbox_from_crop);
void add_page(
    Doc& doc,
    PageSpec const& spec,
    rust::Slice<std::uint8_t const> content,
    rust::Slice<rust::String const> names,
    rust::Slice<ObjRef const> forms);
void write_encrypted(Doc& doc, rust::Str path, rust::Str user_password, rust::Str owner_password);

Rect xobject_bbox(Doc& doc, std::size_t page, rust::Str name);

CheckReport check_file(rust::Str path);
rust::String structure_json(Doc& doc);

// Composition building blocks (plan 6.4). The Rust side writes PDF syntax; `N G R` references
// resolve in the document they are parsed for.
ObjRef add_object(Doc& doc, rust::Str pdf);
ObjRef add_stream(Doc& doc, rust::Str dict, rust::Slice<std::uint8_t const> data);
void set_object_key(Doc& doc, ObjRef object, rust::Str key, rust::Str pdf);
void set_root_key(Doc& doc, rust::Str key, rust::Str pdf);
void set_info(Doc& doc, rust::Str dict);
void append_page(Doc& doc, rust::Str dict);
void flatten_annotations(Doc& doc);
rust::Vec<LayerRef> import_layers(Doc& target, Doc& source);
rust::Vec<ObjRef> import_output_intents(Doc& target, Doc& source);
void write_output(Doc& doc, rust::Str path, WriteSpec const& spec);
BaseInfo write_base(Doc& doc, rust::Str path, rust::Slice<ObjRef const> keep);
void rewrite_file(rust::Str input, rust::Str output, WriteSpec const& spec);

// A text string or name as valid UTF-8 (scan.cc).
std::string pdf_text(QPDFObjectHandle obj);

} // namespace spork_qpdf

// SPDX-License-Identifier: GPL-3.0-or-later
//
// Thin C++ shim around qpdf for spork-qpdf (ADR-0004). Only what the Rust side needs;
// all qpdf exceptions become Rust errors through cxx.

#pragma once

#include "rust/cxx.h"

#include <qpdf/QPDF.hh>

#include <cstddef>
#include <memory>

namespace spork_qpdf {

struct Rect;
struct PageInfo;
struct PageSpec;
struct FormRef;
struct CheckReport;

// One qpdf document (a source or the output).
class Doc {
  public:
    Doc();
    QPDF qpdf;
};

rust::String qpdf_version();

std::unique_ptr<Doc> open_file(rust::Str path);
std::unique_ptr<Doc> empty_doc();

std::size_t page_count(Doc& doc);
PageInfo page_info(Doc& doc, std::size_t index);
rust::Vec<rust::String> take_warnings(Doc& doc);

FormRef import_page_as_form(Doc& target, Doc& source, std::size_t index, bool bbox_from_crop);
void add_page(
    Doc& doc,
    PageSpec const& spec,
    rust::Slice<std::uint8_t const> content,
    rust::Slice<rust::String const> names,
    rust::Slice<FormRef const> forms);
void write_file(Doc& doc, rust::Str path, rust::Str min_version);

Rect xobject_bbox(Doc& doc, std::size_t page, rust::Str name);

CheckReport check_file(rust::Str path);

} // namespace spork_qpdf

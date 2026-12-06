// SPDX-License-Identifier: GPL-3.0-or-later
//
// Implementation of the spork-qpdf shim. See shim.h and src/lib.rs.

#include "spork-qpdf/src/shim.h"
#include "spork-qpdf/src/lib.rs.h"

#include <qpdf/Pl_String.hh>
#include <qpdf/QPDFJob.hh>
#include <qpdf/QPDFLogger.hh>
#include <qpdf/QPDFPageDocumentHelper.hh>
#include <qpdf/QPDFPageObjectHelper.hh>
#include <qpdf/QPDFWriter.hh>

#include <algorithm>
#include <cmath>
#include <stdexcept>
#include <string>
#include <vector>

namespace spork_qpdf {

namespace {

std::string to_string(rust::Str s)
{
    return std::string(s.data(), s.size());
}

QPDFPageObjectHelper page_at(Doc& doc, std::size_t index)
{
    auto pages = QPDFPageDocumentHelper(doc.qpdf).getAllPages();
    if (index >= pages.size()) {
        throw std::out_of_range(
            "page index " + std::to_string(index) + " out of range (" +
            std::to_string(pages.size()) + " pages)");
    }
    return pages[index];
}

// Normalized rectangle (llx <= urx, lly <= ury) of a PDF rectangle array.
Rect rect_of(QPDFObjectHandle box, char const* what)
{
    if (!box.isRectangle()) {
        throw std::runtime_error(std::string(what) + " is not a valid rectangle");
    }
    auto r = box.getArrayAsRectangle();
    return Rect{
        std::min(r.llx, r.urx), std::min(r.lly, r.ury), std::max(r.llx, r.urx),
        std::max(r.lly, r.ury)};
}

// Numbers are rounded to 4 decimals when written (ADR-0016).
QPDFObjectHandle real(double value)
{
    return QPDFObjectHandle::newReal(value, 4, true);
}

QPDFObjectHandle array_of(Rect const& r)
{
    auto array = QPDFObjectHandle::newArray();
    for (double v: {r.llx, r.lly, r.urx, r.ury}) {
        array.appendItem(real(v));
    }
    return array;
}

bool is_valid_name(std::string const& name)
{
    if (name.empty() || name.size() > 64) {
        return false;
    }
    return std::all_of(name.begin(), name.end(), [](char c) {
        return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') ||
            c == '_' || c == '-' || c == '.';
    });
}

} // namespace

Doc::Doc()
{
    // Warnings are collected and handed to Rust (take_warnings), never printed.
    qpdf.setSuppressWarnings(true);
}

rust::String qpdf_version()
{
    return rust::String(QPDF::QPDFVersion());
}

std::unique_ptr<Doc> open_file(rust::Str path)
{
    auto doc = std::make_unique<Doc>();
    doc->qpdf.processFile(to_string(path).c_str());
    return doc;
}

std::unique_ptr<Doc> empty_doc()
{
    auto doc = std::make_unique<Doc>();
    doc->qpdf.emptyPDF();
    return doc;
}

std::size_t page_count(Doc& doc)
{
    return QPDFPageDocumentHelper(doc.qpdf).getAllPages().size();
}

PageInfo page_info(Doc& doc, std::size_t index)
{
    auto page = page_at(doc, index);
    auto dict = page.getObjectHandle();

    PageInfo info{};
    info.media = rect_of(page.getMediaBox(), "MediaBox");
    info.crop = rect_of(page.getCropBox(), "CropBox");
    info.bleed = rect_of(page.getBleedBox(), "BleedBox");
    info.trim = rect_of(page.getTrimBox(), "TrimBox");
    info.has_crop = !page.getAttribute("/CropBox", false).isNull();
    info.has_bleed = dict.hasKey("/BleedBox");
    info.has_trim = dict.hasKey("/TrimBox");

    auto rotate = page.getAttribute("/Rotate", false);
    int degrees = rotate.isInteger() ? rotate.getIntValueAsInt() : 0;
    info.rotate = ((degrees % 360) + 360) % 360;

    auto unit = dict.getKey("/UserUnit");
    info.user_unit = unit.isNumber() ? unit.getNumericValue() : 1.0;
    return info;
}

rust::Vec<rust::String> take_warnings(Doc& doc)
{
    rust::Vec<rust::String> out;
    for (auto const& w: doc.qpdf.getWarnings()) {
        out.push_back(rust::String(w.what()));
    }
    return out;
}

FormRef import_page_as_form(Doc& target, Doc& source, std::size_t index, bool bbox_from_crop)
{
    auto page = page_at(source, index);
    // Without handle_transformations, Rotate and UserUnit are left to our own placement
    // matrix (plan 6.4), and qpdf does not add /Matrix.
    auto form = page.getFormXObjectForPage(false);
    // qpdf sets /BBox to the TrimBox, which would cut off the bleed. Use the full page
    // (MediaBox) or the CropBox instead; clipping is done by the placement (plan 6.4).
    auto box = bbox_from_crop ? page.getCropBox() : page.getMediaBox();
    auto dict = form.getDict();
    dict.replaceKey("/BBox", array_of(rect_of(box, bbox_from_crop ? "CropBox" : "MediaBox")));
    dict.removeKey("/Matrix");
    auto copied = target.qpdf.copyForeignObject(form);
    return FormRef{copied.getObjectID(), copied.getGeneration()};
}

void add_page(
    Doc& doc,
    PageSpec const& spec,
    rust::Slice<std::uint8_t const> content,
    rust::Slice<rust::String const> names,
    rust::Slice<FormRef const> forms)
{
    if (names.size() != forms.size()) {
        throw std::invalid_argument("names and forms differ in length");
    }
    auto xobjects = QPDFObjectHandle::newDictionary();
    for (std::size_t i = 0; i < names.size(); ++i) {
        std::string name(names[i]);
        if (!is_valid_name(name)) {
            throw std::invalid_argument("invalid XObject name: " + name);
        }
        auto form = doc.qpdf.getObject(forms[i].id, forms[i].generation);
        if (!form.isStream()) {
            throw std::invalid_argument("XObject " + name + " is not a stream in this document");
        }
        xobjects.replaceKey("/" + name, form);
    }
    auto resources = QPDFObjectHandle::newDictionary();
    resources.replaceKey("/XObject", xobjects);

    auto page = QPDFObjectHandle::newDictionary();
    page.replaceKey("/Type", QPDFObjectHandle::newName("/Page"));
    page.replaceKey("/MediaBox", array_of(spec.media));
    if (spec.has_bleed) {
        page.replaceKey("/BleedBox", array_of(spec.bleed));
    }
    if (spec.has_trim) {
        page.replaceKey("/TrimBox", array_of(spec.trim));
    }
    page.replaceKey("/Resources", resources);
    std::string data(reinterpret_cast<char const*>(content.data()), content.size());
    page.replaceKey("/Contents", QPDFObjectHandle::newStream(&doc.qpdf, data));

    QPDFPageDocumentHelper(doc.qpdf).addPage(
        QPDFPageObjectHelper(doc.qpdf.makeIndirectObject(page)), false);
}

void write_file(Doc& doc, rust::Str path, rust::Str min_version)
{
    QPDFWriter writer(doc.qpdf, to_string(path).c_str());
    // Same input, same bytes (ADR-0016): the /ID is derived from the content, not the clock.
    writer.setDeterministicID(true);
    // Never decode and re-encode source streams; only our own unfiltered streams get Flate.
    writer.setDecodeLevel(qpdf_dl_none);
    writer.setCompressStreams(true);
    if (!min_version.empty()) {
        writer.setMinimumPDFVersion(to_string(min_version));
    }
    writer.write();
}

Rect xobject_bbox(Doc& doc, std::size_t page, rust::Str name)
{
    auto xobject = page_at(doc, page)
                       .getAttribute("/Resources", false)
                       .getKey("/XObject")
                       .getKey("/" + to_string(name));
    if (!xobject.isStream()) {
        throw std::invalid_argument("page has no XObject named " + to_string(name));
    }
    return rect_of(xobject.getDict().getKey("/BBox"), "XObject /BBox");
}

CheckReport check_file(rust::Str path)
{
    std::string info;
    std::string warn;
    std::string error;
    auto logger = QPDFLogger::create();
    logger->setInfo(std::make_shared<Pl_String>("info", nullptr, info));
    logger->setWarn(std::make_shared<Pl_String>("warn", nullptr, warn));
    logger->setError(std::make_shared<Pl_String>("error", nullptr, error));

    QPDFJob job;
    job.setLogger(logger);
    job.config()->inputFile(to_string(path))->check()->checkConfiguration();
    job.run();

    CheckReport report{};
    report.exit_code = job.getExitCode();
    report.output = rust::String(info + warn + error);
    return report;
}

} // namespace spork_qpdf

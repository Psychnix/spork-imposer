// SPDX-License-Identifier: GPL-3.0-or-later
//
// Implementation of the spork-qpdf shim. See shim.h and src/lib.rs.

#include "spork-qpdf/src/shim.h"
#include "spork-qpdf/src/lib.rs.h"

#include <qpdf/Pl_String.hh>
#include <qpdf/QPDFExc.hh>
#include <qpdf/QPDFJob.hh>
#include <qpdf/QPDFLogger.hh>
#include <qpdf/QPDFPageDocumentHelper.hh>
#include <qpdf/QPDFPageObjectHelper.hh>
#include <qpdf/QPDFWriter.hh>

#include <algorithm>
#include <cmath>
#include <set>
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
    // qpdf caches this list; QPDFPageDocumentHelper::getAllPages would copy it into helpers on
    // every call, which makes page-by-page loops quadratic.
    auto const& pages = doc.qpdf.getAllPages();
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

rust::String qpdf_version()
{
    return rust::String(QPDF::QPDFVersion());
}

std::unique_ptr<Doc> open_file(rust::Str path, rust::Str password)
{
    auto doc = std::make_unique<Doc>();
    auto pw = to_string(password);
    try {
        doc->qpdf.processFile(to_string(path).c_str(), pw.empty() ? nullptr : pw.c_str());
    } catch (QPDFExc const& e) {
        if (e.getErrorCode() == qpdf_e_password) {
            // Recognized by the Rust side (Error::Password).
            throw std::runtime_error("password: " + e.getMessageDetail());
        }
        throw;
    }
    return doc;
}

std::unique_ptr<Doc> open_memory(rust::Slice<std::uint8_t const> data, rust::Str description)
{
    auto doc = std::make_unique<Doc>();
    doc->memory.assign(reinterpret_cast<char const*>(data.data()), data.size());
    doc->qpdf.processMemoryFile(
        to_string(description).c_str(), doc->memory.data(), doc->memory.size());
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
    return doc.qpdf.getAllPages().size();
}

PageInfo page_info(Doc& doc, std::size_t index)
{
    auto page = page_at(doc, index);
    auto dict = page.getObjectHandle();
    auto where = "page " + std::to_string(index + 1) + ": ";

    PageInfo info{};
    auto media = page.getAttribute("/MediaBox", false);
    auto has_area = [](Rect const& r) { return r.urx > r.llx && r.ury > r.lly; };
    if (media.isRectangle() && has_area(rect_of(media, "MediaBox"))) {
        info.media = rect_of(media, "MediaBox");
    } else {
        // Damaged file: the page size viewers assume.
        info.media = Rect{0.0, 0.0, 612.0, 792.0};
        doc.notes.push_back(where + "no valid MediaBox, US Letter assumed");
    }
    // A box that is missing or not a rectangle counts as absent and falls back as the PDF
    // specification says (CropBox to MediaBox, the others to CropBox).
    auto optional = [&](QPDFObjectHandle box, char const* what, Rect fallback, bool& given) {
        given = box.isRectangle();
        if (!given && !box.isNull()) {
            doc.notes.push_back(where + what + " is not a rectangle and was ignored");
        }
        return given ? rect_of(box, what) : fallback;
    };
    info.crop = optional(page.getAttribute("/CropBox", false), "CropBox", info.media, info.has_crop);
    info.bleed = optional(dict.getKey("/BleedBox"), "BleedBox", info.crop, info.has_bleed);
    info.trim = optional(dict.getKey("/TrimBox"), "TrimBox", info.crop, info.has_trim);
    info.art = optional(dict.getKey("/ArtBox"), "ArtBox", info.crop, info.has_art);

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

ObjRef import_page_as_form(Doc& target, Doc& source, std::size_t index, bool bbox_from_crop)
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
    return ObjRef{copied.getObjectID(), copied.getGeneration()};
}

void add_page(
    Doc& doc,
    PageSpec const& spec,
    rust::Slice<std::uint8_t const> content,
    rust::Slice<rust::String const> names,
    rust::Slice<ObjRef const> forms)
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

void write_encrypted(Doc& doc, rust::Str path, rust::Str user_password, rust::Str owner_password)
{
    QPDFWriter writer(doc.qpdf, to_string(path).c_str());
    // A deterministic ID is not possible for encrypted output; the static ID keeps test files
    // reproducible.
    writer.setStaticID(true);
    auto user = to_string(user_password);
    auto owner = to_string(owner_password);
    writer.setR6EncryptionParameters(
        user.c_str(), owner.c_str(), true, false, false, false, false, false, qpdf_r3p_full, true);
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

rust::String structure_json(Doc& doc)
{
    std::string out;
    Pl_String pipe("json", nullptr, out);
    doc.qpdf.writeJSON(2, &pipe, qpdf_dl_none, qpdf_sj_none, "", {});
    return rust::String(out);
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


// ---------------------------------------------------------------------------------------------
// Composition building blocks (plan 6.4)

namespace {

QPDFObjectHandle parse_in(Doc& doc, rust::Str pdf, char const* what)
{
    // qpdf reads `N G R` as a reference only inside an array or dictionary; at the top level
    // it stops after `N`. Parse inside an array, so a bare reference works too.
    auto wrapped = QPDFObjectHandle::parse(&doc.qpdf, "[" + to_string(pdf) + "\n]", what);
    if (wrapped.getArrayNItems() != 1) {
        throw std::runtime_error(std::string(what) + ": expected one PDF object");
    }
    return wrapped.getArrayItem(0);
}

ObjRef ref_of(QPDFObjectHandle const& object)
{
    return ObjRef{object.getObjectID(), object.getGeneration()};
}

QPDFObjectHandle dictionary_of(QPDFObjectHandle object, char const* what)
{
    auto dict = object.isStream() ? object.getDict() : object;
    if (!dict.isDictionary()) {
        throw std::invalid_argument(std::string(what) + " is not a dictionary");
    }
    return dict;
}

} // namespace

ObjRef add_object(Doc& doc, rust::Str pdf)
{
    return ref_of(doc.qpdf.makeIndirectObject(parse_in(doc, pdf, "new object")));
}

ObjRef add_stream(Doc& doc, rust::Str dict, rust::Slice<std::uint8_t const> data)
{
    auto entries = dictionary_of(parse_in(doc, dict, "new stream dictionary"), "stream dictionary");
    auto stream = doc.qpdf.newStream(
        std::string(reinterpret_cast<char const*>(data.data()), data.size()));
    auto target = stream.getDict();
    for (auto const& key: entries.getKeys()) {
        target.replaceKey(key, entries.getKey(key));
    }
    return ref_of(stream);
}

void set_object_key(Doc& doc, ObjRef object, rust::Str key, rust::Str pdf)
{
    auto found = doc.qpdf.getObject(object.id, object.generation);
    dictionary_of(found, "object").replaceKey(to_string(key), parse_in(doc, pdf, "value"));
}

void set_root_key(Doc& doc, rust::Str key, rust::Str pdf)
{
    doc.qpdf.getRoot().replaceKey(to_string(key), parse_in(doc, pdf, "catalog value"));
}

void set_info(Doc& doc, rust::Str dict)
{
    auto info = dictionary_of(parse_in(doc, dict, "document information"), "/Info");
    doc.qpdf.getTrailer().replaceKey("/Info", doc.qpdf.makeIndirectObject(info));
}

void append_page(Doc& doc, rust::Str dict)
{
    auto page = dictionary_of(parse_in(doc, dict, "page"), "page");
    page.replaceKey("/Type", QPDFObjectHandle::newName("/Page"));
    QPDFPageDocumentHelper(doc.qpdf).addPage(
        QPDFPageObjectHelper(doc.qpdf.makeIndirectObject(page)), false);
}

void flatten_annotations(Doc& doc)
{
    // Printable annotations become part of the page content; all others are left out, as a
    // placed page never carries annotations.
    QPDFPageDocumentHelper(doc.qpdf).flattenAnnotations(an_print, an_invisible | an_hidden);
}

rust::Vec<LayerRef> import_layers(Doc& target, Doc& source)
{
    rust::Vec<LayerRef> out;
    auto properties = source.qpdf.getRoot().getKey("/OCProperties");
    auto groups = properties.getKey("/OCGs");
    if (!groups.isArray()) {
        return out;
    }
    auto config = properties.getKey("/D");
    auto listed = [&config](char const* key) {
        std::set<QPDFObjGen> found;
        auto list = config.getKey(key);
        if (list.isArray()) {
            for (auto const& item: list.getArrayAsVector()) {
                found.insert(item.getObjGen());
            }
        }
        return found;
    };
    auto on = listed("/ON");
    auto off = listed("/OFF");
    auto base = config.getKey("/BaseState");
    bool base_off = base.isName() && base.getName() == "/OFF";
    std::set<QPDFObjGen> seen;
    for (auto const& group: groups.getArrayAsVector()) {
        if (!group.isIndirect() || !group.isDictionary() || !seen.insert(group.getObjGen()).second) {
            continue;
        }
        auto og = group.getObjGen();
        bool visible = base_off ? on.contains(og) : !off.contains(og);
        // qpdf remembers copied objects per source, so a group used by a copied page is the
        // same object here.
        auto copied = target.qpdf.copyForeignObject(group);
        out.push_back(LayerRef{ref_of(copied), rust::String(pdf_text(group.getKey("/Name"))), visible});
    }
    return out;
}

rust::Vec<ObjRef> import_output_intents(Doc& target, Doc& source)
{
    rust::Vec<ObjRef> out;
    auto intents = source.qpdf.getRoot().getKey("/OutputIntents");
    if (!intents.isArray()) {
        return out;
    }
    for (auto intent: intents.getArrayAsVector()) {
        if (!intent.isDictionary()) {
            continue;
        }
        if (!intent.isIndirect()) {
            intent = source.qpdf.makeIndirectObject(intent);
        }
        out.push_back(ref_of(target.qpdf.copyForeignObject(intent)));
    }
    return out;
}

namespace {

void configure(QPDFWriter& writer)
{
    // Same input, same bytes (ADR-0016): the /ID is derived from the content, not the clock.
    writer.setDeterministicID(true);
    // Never decode and re-encode source streams; only our own unfiltered streams get Flate.
    writer.setDecodeLevel(qpdf_dl_none);
    writer.setCompressStreams(true);
}

} // namespace

void write_output(Doc& doc, rust::Str path, WriteSpec const& spec)
{
    QPDFWriter writer(doc.qpdf, to_string(path).c_str());
    configure(writer);
    writer.setObjectStreamMode(spec.object_streams ? qpdf_o_generate : qpdf_o_disable);
    writer.setLinearization(spec.linearize);
    if (!spec.min_version.empty()) {
        writer.setMinimumPDFVersion(std::string(spec.min_version));
    }
    writer.write();
}


BaseInfo write_base(Doc& doc, rust::Str path, rust::Slice<ObjRef const> keep)
{
    // Only objects reachable from the trailer are written: hold the kept ones in the catalog,
    // which the page writer replaces (ADR-0021).
    auto root = doc.qpdf.getRoot();
    auto held = QPDFObjectHandle::newArray();
    for (auto const& r : keep) {
        held.appendItem(doc.qpdf.getObject(r.id, r.generation));
    }
    root.replaceKey("/SporkKeep", held);
    QPDFWriter writer(doc.qpdf, to_string(path).c_str());
    configure(writer);
    writer.setObjectStreamMode(qpdf_o_disable);
    writer.write();
    root.removeKey("/SporkKeep");

    auto renumbered = [&writer](QPDFObjGen og) {
        auto n = writer.getRenumberedObjGen(og);
        return ObjRef{n.getObj(), n.getGen()};
    };
    BaseInfo info;
    for (auto const& r : keep) {
        info.keep.push_back(renumbered(QPDFObjGen(r.id, r.generation)));
    }
    info.root = renumbered(root.getObjGen());
    info.pages = renumbered(root.getKey("/Pages").getObjGen());
    auto trailer_info = doc.qpdf.getTrailer().getKey("/Info");
    info.info = trailer_info.isIndirect() ? renumbered(trailer_info.getObjGen()) : ObjRef{0, 0};
    for (auto const& [og, entry] : writer.getWrittenXRefTable()) {
        if (entry.getType() == 1) {
            info.objects.push_back(BaseObject{og.getObj(), static_cast<std::uint64_t>(entry.getOffset())});
        }
    }
    return info;
}

void rewrite_file(rust::Str input, rust::Str output, WriteSpec const& spec)
{
    QPDF doc;
    doc.processFile(to_string(input).c_str());
    QPDFWriter writer(doc, to_string(output).c_str());
    configure(writer);
    writer.setObjectStreamMode(spec.object_streams ? qpdf_o_generate : qpdf_o_disable);
    writer.setLinearization(spec.linearize);
    if (!spec.min_version.empty()) {
        writer.setMinimumPDFVersion(std::string(spec.min_version));
    }
    writer.write();
}

} // namespace spork_qpdf

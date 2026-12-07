// SPDX-License-Identifier: GPL-3.0-or-later
//
// Structural analysis of a source (plan 6.2): which colour spaces, spot colours, fonts,
// transparency and overprint the pages use, and the document-level facts (version, output
// intents, layers, PDF/X version). See src/lib.rs (scan_document, scan_page).
//
// "Used" means named by an operator of a content stream (page, forms, tiling patterns, printable
// annotation appearances), not merely listed in a resource dictionary. Not counted: the initial
// DeviceGray of a graphics state that never sets a colour, the glyph procedures of Type 3 fonts
// and the contents of soft masks (they print nothing themselves).

#include "spork-qpdf/src/shim.h"
#include "spork-qpdf/src/lib.rs.h"

#include <qpdf/QPDFExc.hh>
#include <qpdf/QPDFObjGen.hh>
#include <qpdf/QPDFObjectHandle.hh>
#include <qpdf/QPDFPageDocumentHelper.hh>
#include <qpdf/QPDFPageObjectHelper.hh>

#include <algorithm>
#include <cstdio>
#include <map>
#include <set>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace spork_qpdf {

namespace {

// Deepest nesting of colour space names, forms and patterns that is followed.
constexpr int max_depth = 32;

struct Spot {
    std::string name;
    std::string alternate;
    bool has_full_tint = false;
    std::vector<double> full_tint;

    std::string key() const
    {
        std::string k = name + '\n' + alternate + '\n';
        if (has_full_tint) {
            for (double v: full_tint) {
                char buf[32];
                std::snprintf(buf, sizeof buf, "%.4f ", v);
                k += buf;
            }
        }
        return k;
    }
};

struct Font {
    int id = 0;
    int generation = 0;
    std::string name;
    std::string kind;
    bool embedded = false;
};

// What a content stream and everything it calls uses.
struct Usage {
    std::set<std::string> families;
    std::map<std::string, Spot> spots;
    std::map<std::string, Font> fonts;
    bool transparency = false;
    bool overprint = false;

    void merge(Usage const& other)
    {
        families.insert(other.families.begin(), other.families.end());
        spots.insert(other.spots.begin(), other.spots.end());
        fonts.insert(other.fonts.begin(), other.fonts.end());
        transparency = transparency || other.transparency;
        overprint = overprint || other.overprint;
    }
};

// Strict UTF-8 check, as Rust's `str::from_utf8` (no overlong forms, no surrogates).
bool valid_utf8(std::string const& s)
{
    std::size_t i = 0;
    auto byte = [&s](std::size_t k) { return static_cast<unsigned char>(s[k]); };
    while (i < s.size()) {
        auto c = byte(i);
        if (c < 0x80) {
            ++i;
            continue;
        }
        std::size_t extra = 0;
        unsigned char lo = 0x80;
        unsigned char hi = 0xBF;
        if (c >= 0xC2 && c <= 0xDF) {
            extra = 1;
        } else if (c >= 0xE0 && c <= 0xEF) {
            extra = 2;
            lo = c == 0xE0 ? 0xA0 : 0x80;
            hi = c == 0xED ? 0x9F : 0xBF;
        } else if (c >= 0xF0 && c <= 0xF4) {
            extra = 3;
            lo = c == 0xF0 ? 0x90 : 0x80;
            hi = c == 0xF4 ? 0x8F : 0xBF;
        } else {
            return false;
        }
        if (i + extra >= s.size()) {
            return false;
        }
        if (byte(i + 1) < lo || byte(i + 1) > hi) {
            return false;
        }
        for (std::size_t k = 2; k <= extra; ++k) {
            if ((byte(i + k) & 0xC0) != 0x80) {
                return false;
            }
        }
        i += extra + 1;
    }
    return true;
}

// Bytes as UTF-8: unchanged if they are valid UTF-8, otherwise read as Latin-1.
std::string text(std::string const& bytes)
{
    if (valid_utf8(bytes)) {
        return bytes;
    }
    std::string out;
    for (char ch: bytes) {
        auto c = static_cast<unsigned char>(ch);
        if (c < 0x80) {
            out += ch;
        } else {
            out += static_cast<char>(0xC0 | (c >> 6));
            out += static_cast<char>(0x80 | (c & 0x3F));
        }
    }
    return out;
}

// A name without its leading slash, as UTF-8.
std::string bare(std::string const& name)
{
    return text(!name.empty() && name[0] == '/' ? name.substr(1) : name);
}

// A text string (PDFDocEncoding or UTF-16) or a name as UTF-8; empty for anything else.
std::string text_of(QPDFObjectHandle obj)
{
    if (obj.isString()) {
        return text(obj.getUTF8Value());
    }
    if (obj.isName()) {
        return bare(obj.getName());
    }
    return {};
}

} // namespace

std::string pdf_text(QPDFObjectHandle obj)
{
    return text_of(obj);
}

namespace {

bool is_name(QPDFObjectHandle obj, char const* name)
{
    return obj.isName() && obj.getName() == name;
}

// resources[category][name], or null if any step is missing.
QPDFObjectHandle lookup(QPDFObjectHandle resources, char const* category, std::string const& name)
{
    if (!resources.isDictionary()) {
        return QPDFObjectHandle::newNull();
    }
    auto dict = resources.getKey(category);
    if (!dict.isDictionary()) {
        return QPDFObjectHandle::newNull();
    }
    return dict.getKey(name);
}

QPDFObjectHandle key_of(QPDFObjectHandle dict, char const* key)
{
    return dict.isDictionary() ? dict.getKey(key) : QPDFObjectHandle::newNull();
}

// The dictionary of a stream, or the object itself if it is a dictionary.
QPDFObjectHandle dict_of(QPDFObjectHandle obj)
{
    if (obj.isStream()) {
        return obj.getDict();
    }
    return obj.isDictionary() ? obj : QPDFObjectHandle::newNull();
}

class Scanner;

class Callbacks: public QPDFObjectHandle::ParserCallbacks {
  public:
    Callbacks(Scanner& scanner, QPDFObjectHandle resources, Usage& usage, int depth) :
        scanner(scanner),
        resources(std::move(resources)),
        usage(usage),
        depth(depth)
    {
    }

    void handleObject(QPDFObjectHandle obj, size_t, size_t) override;
    void handleEOF() override {}

  private:
    void handle(std::string const& op);
    std::string last_name() const
    {
        return !operands.empty() && operands.back().isName() ? operands.back().getName()
                                                             : std::string();
    }

    Scanner& scanner;
    QPDFObjectHandle resources;
    Usage& usage;
    int depth;
    std::vector<QPDFObjectHandle> operands;
};

} // namespace

struct ScanCache {
    // Usage of forms and tiling patterns with their own resources, by object.
    std::map<QPDFObjGen, Usage> streams;
};

Doc::Doc() :
    scan_cache(std::make_unique<ScanCache>())
{
    // Warnings are collected and handed to Rust (take_warnings), never printed.
    qpdf.setSuppressWarnings(true);
}

Doc::~Doc() = default;

namespace {

class Scanner {
  public:
    explicit Scanner(Doc& doc) :
        cache(*doc.scan_cache)
    {
    }

    // Family name of a colour space without recording it ("" if unknown).
    std::string family_of(QPDFObjectHandle cs, QPDFObjectHandle resources, int depth)
    {
        if (depth > max_depth) {
            return {};
        }
        if (cs.isName()) {
            auto n = cs.getName();
            if (n == "/DeviceGray" || n == "/G") {
                return "DeviceGray";
            }
            if (n == "/DeviceRGB" || n == "/RGB") {
                return "DeviceRGB";
            }
            if (n == "/DeviceCMYK" || n == "/CMYK") {
                return "DeviceCMYK";
            }
            auto named = lookup(resources, "/ColorSpace", n);
            return named.isNull() ? std::string() : family_of(named, resources, depth + 1);
        }
        if (!cs.isArray() || cs.getArrayNItems() == 0) {
            return {};
        }
        auto head = cs.getArrayItem(0);
        if (!head.isName()) {
            return {};
        }
        auto n = head.getName();
        if (cs.getArrayNItems() == 1) {
            return family_of(head, resources, depth + 1);
        }
        if (n == "/CalGray") {
            return "CalGray";
        }
        if (n == "/CalRGB") {
            return "CalRGB";
        }
        if (n == "/Lab") {
            return "Lab";
        }
        if (n == "/ICCBased") {
            auto components = key_of(dict_of(cs.getArrayItem(1)), "/N");
            int count = components.isInteger() ? components.getIntValueAsInt() : 0;
            return count == 1 ? "ICC1" : count == 3 ? "ICC3" : count == 4 ? "ICC4" : "ICC";
        }
        if (n == "/Separation") {
            return "Separation";
        }
        if (n == "/DeviceN") {
            return "DeviceN";
        }
        if (n == "/Indexed" || n == "/I") {
            return family_of(cs.getArrayItem(1), resources, depth + 1);
        }
        return {};
    }

    // Records a colour space and the spot colours it defines.
    void use_space(QPDFObjectHandle cs, QPDFObjectHandle resources, Usage& usage, int depth)
    {
        if (depth > max_depth) {
            return;
        }
        if (cs.isName()) {
            auto n = cs.getName();
            if (n == "/Pattern") {
                return;
            }
            auto family = family_of(cs, resources, depth);
            if (family == "DeviceGray" || family == "DeviceRGB" || family == "DeviceCMYK") {
                usage.families.insert(family);
                return;
            }
            auto named = lookup(resources, "/ColorSpace", n);
            if (!named.isNull()) {
                use_space(named, resources, usage, depth + 1);
            }
            return;
        }
        if (!cs.isArray() || cs.getArrayNItems() == 0) {
            return;
        }
        auto head = cs.getArrayItem(0);
        if (!head.isName()) {
            return;
        }
        auto n = head.getName();
        if (cs.getArrayNItems() == 1) {
            use_space(head, resources, usage, depth + 1);
        } else if (n == "/Indexed" || n == "/I" || n == "/Pattern") {
            use_space(cs.getArrayItem(1), resources, usage, depth + 1);
        } else if (n == "/Separation") {
            usage.families.insert("Separation");
            add_separation(cs, resources, usage, depth);
        } else if (n == "/DeviceN") {
            usage.families.insert("DeviceN");
            add_device_n(cs, resources, usage, depth);
        } else {
            auto family = family_of(cs, resources, depth);
            if (!family.empty()) {
                usage.families.insert(family);
            }
        }
    }

    void use_gstate(std::string const& name, QPDFObjectHandle resources, Usage& usage)
    {
        apply_gstate(lookup(resources, "/ExtGState", name), usage);
    }

    void apply_gstate(QPDFObjectHandle gs, Usage& usage)
    {
        if (!gs.isDictionary()) {
            return;
        }
        for (char const* key: {"/OP", "/op"}) {
            auto v = gs.getKey(key);
            if (v.isBool() && v.getBoolValue()) {
                usage.overprint = true;
            }
        }
        for (char const* key: {"/CA", "/ca"}) {
            auto v = gs.getKey(key);
            if (v.isNumber() && v.getNumericValue() < 1.0) {
                usage.transparency = true;
            }
        }
        if (gs.getKey("/SMask").isDictionary()) {
            usage.transparency = true;
        }
        // `[font size]` selects a font like `Tf` does.
        auto font = gs.getKey("/Font");
        if (font.isArray() && font.getArrayNItems() > 0) {
            add_font(font.getArrayItem(0), usage);
        }
        auto bm = gs.getKey("/BM");
        if (bm.isArray() && bm.getArrayNItems() > 0) {
            bm = bm.getArrayItem(0);
        }
        if (bm.isName() && bm.getName() != "/Normal" && bm.getName() != "/Compatible") {
            usage.transparency = true;
        }
    }

    void use_font(std::string const& name, QPDFObjectHandle resources, Usage& usage)
    {
        add_font(lookup(resources, "/Font", name), usage);
    }

    // Records a font dictionary, selected by `Tf` or by the `/Font` entry of a graphics state.
    static void add_font(QPDFObjectHandle font, Usage& usage)
    {
        if (!font.isDictionary()) {
            return;
        }
        Font f;
        auto og = font.getObjGen();
        f.id = og.getObj();
        f.generation = og.getGen();
        f.kind = bare(key_of(font, "/Subtype").isName() ? font.getKey("/Subtype").getName() : "");
        auto base = font.getKey("/BaseFont");
        if (base.isName()) {
            f.name = bare(base.getName());
        } else if (font.getKey("/Name").isName()) {
            f.name = bare(font.getKey("/Name").getName());
        }
        if (f.kind == "Type3") {
            f.embedded = true;
        } else {
            auto described = font;
            auto descendants = font.getKey("/DescendantFonts");
            if (f.kind == "Type0" && descendants.isArray() && descendants.getArrayNItems() > 0) {
                described = descendants.getArrayItem(0);
            }
            auto descriptor = key_of(described, "/FontDescriptor");
            for (char const* key: {"/FontFile", "/FontFile2", "/FontFile3"}) {
                if (key_of(descriptor, key).isStream()) {
                    f.embedded = true;
                }
            }
        }
        auto key = og.isIndirect() ? std::to_string(f.id) + ' ' + std::to_string(f.generation)
                                   : "direct " + f.kind + ' ' + f.name;
        usage.fonts.emplace(key, f);
    }

    void use_xobject(std::string const& name, QPDFObjectHandle resources, Usage& usage, int depth)
    {
        auto x = lookup(resources, "/XObject", name);
        if (!x.isStream()) {
            return;
        }
        auto dict = x.getDict();
        auto subtype = dict.getKey("/Subtype");
        if (is_name(subtype, "/Image")) {
            auto mask = dict.getKey("/ImageMask");
            if (!(mask.isBool() && mask.getBoolValue())) {
                auto cs = dict.getKey("/ColorSpace");
                if (!cs.isNull()) {
                    use_space(cs, resources, usage, depth + 1);
                }
            }
            if (dict.getKey("/SMask").isStream()) {
                usage.transparency = true;
            }
            auto in_data = dict.getKey("/SMaskInData");
            if (in_data.isInteger() && in_data.getIntValue() > 0) {
                usage.transparency = true;
            }
        } else if (is_name(subtype, "/Form")) {
            scan_form(x, resources, usage, depth + 1);
        }
    }

    void use_inline_image(std::vector<QPDFObjectHandle> const& entries, QPDFObjectHandle resources,
                          Usage& usage, int depth)
    {
        QPDFObjectHandle cs;
        bool mask = false;
        for (std::size_t i = 0; i + 1 < entries.size(); i += 2) {
            auto key = entries[i];
            if (!key.isName()) {
                continue;
            }
            auto k = key.getName();
            if (k == "/CS" || k == "/ColorSpace") {
                cs = entries[i + 1];
            } else if (k == "/IM" || k == "/ImageMask") {
                mask = entries[i + 1].isBool() && entries[i + 1].getBoolValue();
            }
        }
        if (!mask && cs) {
            use_space(cs, resources, usage, depth + 1);
        }
    }

    void use_shading(QPDFObjectHandle shading, QPDFObjectHandle resources, Usage& usage, int depth)
    {
        auto cs = key_of(dict_of(shading), "/ColorSpace");
        if (!cs.isNull()) {
            use_space(cs, resources, usage, depth + 1);
        }
    }

    void use_pattern(std::string const& name, QPDFObjectHandle resources, Usage& usage, int depth)
    {
        auto pattern = lookup(resources, "/Pattern", name);
        auto dict = dict_of(pattern);
        auto type = key_of(dict, "/PatternType");
        if (!type.isInteger()) {
            return;
        }
        if (type.getIntValue() == 1 && pattern.isStream()) {
            auto paint = dict.getKey("/PaintType");
            if (paint.isInteger() && paint.getIntValue() == 2) {
                // Uncoloured tiling patterns take their colour from the base space of the
                // `[/Pattern base]` space, which `cs` already recorded; colours inside them are
                // ignored when drawing. Fonts, transparency and overprint still count.
                Usage inner;
                scan_form(pattern, resources, inner, depth + 1);
                inner.families.clear();
                inner.spots.clear();
                usage.merge(inner);
            } else {
                scan_form(pattern, resources, usage, depth + 1);
            }
        } else if (type.getIntValue() == 2) {
            use_shading(dict.getKey("/Shading"), resources, usage, depth);
            apply_gstate(dict.getKey("/ExtGState"), usage);
        }
    }

    // Scans a form XObject or tiling pattern. Streams with their own resources are scanned once
    // per document; streams without inherit the resources of their caller.
    void scan_form(QPDFObjectHandle stream, QPDFObjectHandle parent_resources, Usage& usage,
                   int depth)
    {
        if (depth > max_depth) {
            return;
        }
        auto dict = stream.getDict();
        auto own = dict.getKey("/Resources");
        bool has_own = own.isDictionary();
        auto og = stream.getObjGen();
        bool cacheable = has_own && og.isIndirect();
        if (cacheable) {
            auto found = cache.streams.find(og);
            if (found != cache.streams.end()) {
                usage.merge(found->second);
                return;
            }
        }
        if (og.isIndirect() && !active.insert(og).second) {
            return; // the stream calls itself
        }
        Usage inner;
        if (is_name(key_of(dict.getKey("/Group"), "/S"), "/Transparency")) {
            inner.transparency = true;
        }
        Callbacks callbacks(*this, has_own ? own : parent_resources, inner, depth);
        stream.parseAsContents(&callbacks);
        if (og.isIndirect()) {
            active.erase(og);
        }
        if (cacheable) {
            cache.streams.emplace(og, inner);
        }
        usage.merge(inner);
    }

  private:
    // Full tint of a Separation tint transform, if it is an exponential function.
    static void full_tint(QPDFObjectHandle function, Spot& spot)
    {
        auto dict = dict_of(function);
        auto type = key_of(dict, "/FunctionType");
        if (!type.isInteger() || type.getIntValue() != 2) {
            return;
        }
        auto c1 = dict.getKey("/C1");
        spot.has_full_tint = true;
        if (!c1.isArray()) {
            spot.full_tint = {1.0};
            return;
        }
        for (auto const& v: c1.getArrayAsVector()) {
            if (!v.isNumber()) {
                spot.has_full_tint = false;
                spot.full_tint.clear();
                return;
            }
            spot.full_tint.push_back(v.getNumericValue());
        }
    }

    void add_separation(QPDFObjectHandle cs, QPDFObjectHandle resources, Usage& usage, int depth)
    {
        if (cs.getArrayNItems() < 4 || !cs.getArrayItem(1).isName()) {
            return;
        }
        auto name = cs.getArrayItem(1).getName();
        if (name == "/All" || name == "/None") {
            return;
        }
        Spot spot;
        spot.name = bare(name);
        spot.alternate = family_of(cs.getArrayItem(2), resources, depth + 1);
        full_tint(cs.getArrayItem(3), spot);
        usage.spots.emplace(spot.key(), spot);
    }

    void add_device_n(QPDFObjectHandle cs, QPDFObjectHandle resources, Usage& usage, int depth)
    {
        if (cs.getArrayNItems() < 4 || !cs.getArrayItem(1).isArray()) {
            return;
        }
        auto alternate = family_of(cs.getArrayItem(2), resources, depth + 1);
        QPDFObjectHandle colorants;
        if (cs.getArrayNItems() > 4) {
            colorants = key_of(cs.getArrayItem(4), "/Colorants");
        }
        for (auto const& item: cs.getArrayItem(1).getArrayAsVector()) {
            if (!item.isName()) {
                continue;
            }
            auto name = item.getName();
            if (name == "/Cyan" || name == "/Magenta" || name == "/Yellow" || name == "/Black" ||
                name == "/None" || name == "/All") {
                continue;
            }
            auto separation = key_of(colorants, name.c_str());
            if (separation.isArray() && separation.getArrayNItems() >= 4 &&
                is_name(separation.getArrayItem(0), "/Separation")) {
                add_separation(separation, resources, usage, depth + 1);
                continue;
            }
            Spot spot;
            spot.name = bare(name);
            spot.alternate = alternate;
            usage.spots.emplace(spot.key(), spot);
        }
    }

    ScanCache& cache;
    std::set<QPDFObjGen> active;
};

void Callbacks::handleObject(QPDFObjectHandle obj, size_t, size_t)
{
    if (!obj.isOperator()) {
        operands.push_back(obj);
        return;
    }
    handle(obj.getOperatorValue());
    operands.clear();
}

void Callbacks::handle(std::string const& op)
{
    if (op == "g" || op == "G") {
        usage.families.insert("DeviceGray");
    } else if (op == "rg" || op == "RG") {
        usage.families.insert("DeviceRGB");
    } else if (op == "k" || op == "K") {
        usage.families.insert("DeviceCMYK");
    } else if (op == "cs" || op == "CS") {
        if (!operands.empty()) {
            scanner.use_space(operands.back(), resources, usage, depth);
        }
    } else if (op == "scn" || op == "SCN") {
        auto name = last_name();
        if (!name.empty()) {
            scanner.use_pattern(name, resources, usage, depth);
        }
    } else if (op == "sh") {
        auto name = last_name();
        if (!name.empty()) {
            scanner.use_shading(lookup(resources, "/Shading", name), resources, usage, depth);
        }
    } else if (op == "gs") {
        auto name = last_name();
        if (!name.empty()) {
            scanner.use_gstate(name, resources, usage);
        }
    } else if (op == "Tf") {
        if (operands.size() >= 2 && operands[operands.size() - 2].isName()) {
            scanner.use_font(operands[operands.size() - 2].getName(), resources, usage);
        }
    } else if (op == "Do") {
        auto name = last_name();
        if (!name.empty()) {
            scanner.use_xobject(name, resources, usage, depth);
        }
    } else if (op == "ID") {
        scanner.use_inline_image(operands, resources, usage, depth);
    }
}

PageScan to_page_scan(Usage const& usage)
{
    PageScan out{};
    for (auto const& f: usage.families) {
        out.families.push_back(rust::String(f));
    }
    for (auto const& [key, s]: usage.spots) {
        ScanSpot spot{};
        spot.name = rust::String(s.name);
        spot.alternate = rust::String(s.alternate);
        spot.has_full_tint = s.has_full_tint;
        for (double v: s.full_tint) {
            spot.full_tint.push_back(v);
        }
        out.spots.push_back(std::move(spot));
    }
    for (auto const& [key, f]: usage.fonts) {
        ScanFont font{};
        font.id = f.id;
        font.generation = f.generation;
        font.name = rust::String(f.name);
        font.kind = rust::String(f.kind);
        font.embedded = f.embedded;
        out.fonts.push_back(std::move(font));
    }
    out.transparency = usage.transparency;
    out.overprint = usage.overprint;
    return out;
}

// The normal appearance stream of an annotation, if it has one.
QPDFObjectHandle appearance(QPDFObjectHandle annot)
{
    auto normal = key_of(key_of(annot, "/AP"), "/N");
    if (normal.isStream()) {
        return normal;
    }
    auto state = annot.getKey("/AS");
    if (normal.isDictionary() && state.isName()) {
        auto chosen = normal.getKey(state.getName());
        if (chosen.isStream()) {
            return chosen;
        }
    }
    return QPDFObjectHandle::newNull();
}

std::pair<int, int> version_number(std::string const& v)
{
    int major = 0;
    int minor = 0;
    if (std::sscanf(v.c_str(), "%d.%d", &major, &minor) < 1) {
        return {0, 0};
    }
    return {major, minor};
}

// Value of GTS_PDFXVersion in an XMP packet, element or attribute form.
std::string xmp_pdfx_version(std::string const& xmp)
{
    auto at = xmp.find("GTS_PDFXVersion");
    while (at != std::string::npos) {
        auto rest = at + std::string("GTS_PDFXVersion").size();
        if (rest < xmp.size() && (xmp[rest] == '>' || xmp[rest] == '=')) {
            auto start = rest + (xmp[rest] == '>' ? 1 : 2);
            auto end = xmp.find_first_of(xmp[rest] == '>' ? "<" : "\"'", start);
            if (end != std::string::npos && start <= end) {
                return text(xmp.substr(start, end - start));
            }
        }
        at = xmp.find("GTS_PDFXVersion", rest);
    }
    return {};
}

} // namespace

DocScan scan_document(Doc& doc)
{
    auto& q = doc.qpdf;
    DocScan out{};

    auto version = q.getPDFVersion();
    auto root = q.getRoot();
    auto catalog_version = root.getKey("/Version");
    if (catalog_version.isName()) {
        auto v = bare(catalog_version.getName());
        if (version_number(v) > version_number(version)) {
            version = v;
        }
    }
    out.version = rust::String(text(version));
    out.encrypted = q.isEncrypted();

    auto info = q.getTrailer().getKey("/Info");
    auto pdfx = text_of(key_of(info, "/GTS_PDFXVersion"));
    if (pdfx.empty()) {
        auto metadata = root.getKey("/Metadata");
        if (metadata.isStream()) {
            try {
                auto data = metadata.getStreamData(qpdf_dl_generalized);
                pdfx = xmp_pdfx_version(std::string(
                    reinterpret_cast<char const*>(data->getBuffer()), data->getSize()));
            } catch (std::exception const& e) {
                doc.notes.push_back(std::string("XMP metadata unreadable: ") + e.what());
            }
        }
    }
    out.pdfx_version = rust::String(pdfx);

    auto intents = root.getKey("/OutputIntents");
    if (intents.isArray()) {
        for (auto const& intent: intents.getArrayAsVector()) {
            if (!intent.isDictionary()) {
                continue;
            }
            IntentScan scan{};
            scan.subtype = rust::String(text_of(intent.getKey("/S")));
            scan.condition_identifier =
                rust::String(text_of(intent.getKey("/OutputConditionIdentifier")));
            scan.condition = rust::String(text_of(intent.getKey("/OutputCondition")));
            scan.registry = rust::String(text_of(intent.getKey("/RegistryName")));
            scan.info = rust::String(text_of(intent.getKey("/Info")));
            auto profile = intent.getKey("/DestOutputProfile");
            if (profile.isStream()) {
                auto n = profile.getDict().getKey("/N");
                scan.components = n.isInteger() ? n.getIntValueAsInt() : 0;
                try {
                    auto data = profile.getStreamData(qpdf_dl_generalized);
                    auto bytes = data->getBuffer();
                    for (std::size_t i = 0; i < data->getSize(); ++i) {
                        scan.profile.push_back(bytes[i]);
                    }
                    scan.has_profile = true;
                } catch (std::exception const& e) {
                    doc.notes.push_back(std::string("output intent profile unreadable: ") + e.what());
                }
            }
            out.intents.push_back(std::move(scan));
        }
    }

    auto properties = root.getKey("/OCProperties");
    auto groups = key_of(properties, "/OCGs");
    if (groups.isArray()) {
        auto config = key_of(properties, "/D");
        bool base_off = is_name(key_of(config, "/BaseState"), "/OFF");
        std::set<QPDFObjGen> listed;
        auto list = key_of(config, base_off ? "/ON" : "/OFF");
        if (list.isArray()) {
            for (auto const& item: list.getArrayAsVector()) {
                listed.insert(item.getObjGen());
            }
        }
        for (auto const& group: groups.getArrayAsVector()) {
            if (!group.isDictionary()) {
                continue;
            }
            LayerScan layer{};
            layer.name = rust::String(text_of(group.getKey("/Name")));
            bool in_list = listed.count(group.getObjGen()) > 0;
            layer.visible = base_off ? in_list : !in_list;
            out.layers.push_back(std::move(layer));
        }
    }
    return out;
}

PageScan scan_page(Doc& doc, std::size_t index)
{
    auto const& pages = doc.qpdf.getAllPages();
    if (index >= pages.size()) {
        throw std::out_of_range(
            "page index " + std::to_string(index) + " out of range (" +
            std::to_string(pages.size()) + " pages)");
    }
    QPDFPageObjectHelper page(pages[index]);
    auto dict = page.getObjectHandle();
    auto resources = page.getAttribute("/Resources", false);
    Scanner scanner(doc);
    Usage usage;
    auto where = "page " + std::to_string(index + 1) + ": ";
    try {
        Callbacks callbacks(scanner, resources, usage, 0);
        page.parseContents(&callbacks);
    } catch (std::exception const& e) {
        doc.notes.push_back(where + "content unreadable: " + e.what());
    }

    std::vector<ScanAnnot> annotations;
    auto annots = dict.getKey("/Annots");
    if (annots.isArray()) {
        for (auto const& annot: annots.getArrayAsVector()) {
            if (!annot.isDictionary()) {
                continue;
            }
            ScanAnnot a{};
            a.kind = rust::String(text_of(annot.getKey("/Subtype")));
            auto flags = annot.getKey("/F");
            a.flags = flags.isInteger() ? flags.getIntValueAsInt() : 0;
            bool printable = (a.flags & 4) != 0 && (a.flags & 2) == 0;
            auto ap = appearance(annot);
            if (printable && ap.isStream()) {
                try {
                    scanner.scan_form(ap, resources, usage, 1);
                } catch (std::exception const& e) {
                    doc.notes.push_back(where + "annotation appearance unreadable: " + e.what());
                }
            }
            annotations.push_back(std::move(a));
        }
    }

    auto out = to_page_scan(usage);
    for (auto& a: annotations) {
        out.annotations.push_back(std::move(a));
    }
    out.group = is_name(key_of(dict.getKey("/Group"), "/S"), "/Transparency");
    return out;
}

// `message` without any mention of the file name.
std::string without_file_name(std::string message, std::string const& file)
{
    if (file.empty()) {
        return message;
    }
    for (auto const& pattern: {file + ", ", file + ": ", file}) {
        for (auto at = message.find(pattern); at != std::string::npos;
             at = message.find(pattern, at)) {
            message.erase(at, pattern.size());
        }
    }
    return message;
}

rust::Vec<rust::String> take_repairs(Doc& doc)
{
    rust::Vec<rust::String> out;
    auto const file = doc.qpdf.getFilename();
    for (auto const& w: doc.qpdf.getWarnings()) {
        // Without the file name: the result is cached by content and must not depend on where
        // the file was. Object descriptions may name the file too.
        std::string message;
        if (!w.getObject().empty()) {
            message += w.getObject() + ": ";
        }
        if (w.getFilePosition() > 0) {
            message += "offset " + std::to_string(w.getFilePosition()) + ": ";
        }
        message += w.getMessageDetail();
        out.push_back(rust::String(text(without_file_name(message, file))));
    }
    for (auto const& note: doc.notes) {
        out.push_back(rust::String(text(without_file_name(note, file))));
    }
    doc.notes.clear();
    return out;
}

} // namespace spork_qpdf

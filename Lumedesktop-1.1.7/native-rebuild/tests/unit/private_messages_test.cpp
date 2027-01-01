// Every WM_APP + N definition in the host sources must be registered.
// Shared and derived protocol values belong to exactly one owner.
#include <filesystem>
#include <fstream>
#include <iostream>
#include <map>
#include <regex>
#include <set>
#include <sstream>
#include <string>

namespace fs = std::filesystem;
namespace {
int failures = 0;
void Fail(const std::string& what) { std::cerr << "FAIL: " << what << '\n'; ++failures; }
unsigned long Value(const std::string& text) { return std::stoul(text, nullptr, 0); }

using Number = std::pair<std::string, unsigned long>;
using Record = std::pair<unsigned long, std::string>;
Number Address(const Record& r) {
    // Only these two independent executables have private window procedures
    // outside Lens. Brim, shell, widgets, native DLLs and the icon helper all
    // remain subject to Lens's shared and reserved IDs.
    for (const std::string app : {"lens-installer", "lens-mifi"})
        if (r.second.rfind("../../rust/" + app + "/src/", 0) == 0)
            return {app, r.first};
    return {"Lens", r.first};
}
}

int main() {
    const fs::path root = fs::u8path(LUME_SOURCE_ROOT);
    std::map<Record, std::string> found;
    const std::regex literal(R"(WM_APP\s*\+\s*(0[xX][0-9a-fA-F]+|[0-9]+))");
    const std::regex assertion(R"(^\s*static_assert\s*\(.+==\s*$)");
    const auto scan = [&](const fs::path& top, bool rust) {
        if (!fs::is_directory(top)) { Fail("missing message source tree: " + top.generic_u8string()); return; }
        for (const auto& entry : fs::recursive_directory_iterator(top)) {
            const auto ext = entry.path().extension();
            if (!entry.is_regular_file()) continue;
            if (rust ? ext != ".rs" : (ext != ".cpp" && ext != ".h" && ext != ".hpp" && ext != ".inl")) continue;
            const auto relative = entry.path().lexically_relative(root).generic_u8string();
            if (relative.find("/upstream/") != std::string::npos) continue;
            std::ifstream in(entry.path());
            if (!in) { Fail("could not read " + relative); continue; }
            for (std::string line; std::getline(in, line);) {
                if (const auto comment = line.find("//"); comment != std::string::npos) line.resize(comment);
                if (line.find("WM_APP") == std::string::npos) continue;
                for (std::sregex_iterator m(line.begin(), line.end(), literal), end; m != end; ++m) {
                    // Static checks compare existing ABI constants. They cannot own a message.
                    if (!rust && std::regex_match(line.substr(0, static_cast<std::size_t>(m->position())), assertion)) continue;
                    const auto number = Value((*m)[1]);
                    if (number >= 0x4000) Fail("message outside WM_APP range in " + relative);
                    found[{number, relative}] = (*m)[1];
                }
            }
        }
    };
    for (const char* top : {"apps", "core", "platform"}) scan(root / top, false);
    const auto rust = root / "../../rust";
    if (!fs::is_directory(rust)) { Fail("Rust workspace missing"); return 1; }
    // Traverse crate sources only, never a generated Cargo target or vendor tree.
    for (const auto& crate : fs::directory_iterator(rust))
        if (crate.is_directory() && fs::is_directory(crate.path() / "src")) scan(crate.path() / "src", true);

    std::ifstream registry(root / "platform/windows/private_messages.txt");
    if (!registry) { Fail("registry missing"); return 1; }
    std::set<Record> registered;
    std::map<Number, std::string> exclusive;
    for (std::string line; std::getline(registry, line);) {
        if (line.empty() || line[0] == '#') continue;
        std::istringstream fields(line);
        std::string value, scope, file;
        if (!(fields >> value >> scope >> file) || (scope != "local" && scope != "shared" && scope != "reserved")) {
            Fail("bad registry line: " + line); continue;
        }
        const Record key{Value(value), file};
        if (scope != "reserved" && !registered.insert(key).second)
            Fail("duplicate message registration: " + line);
        if (scope != "local" && !exclusive.emplace(Address(key), file).second)
            Fail("value registered as shared twice: " + value);
    }
    for (const auto& [key, text] : found) {
        if (!registered.count(key)) Fail("unregistered WM_APP+" + text + " in " + key.second);
        const auto owner = exclusive.find(Address(key));
        if (owner != exclusive.end() && owner->second != key.second)
            Fail("WM_APP+" + text + " in " + key.second + " collides with the shared message of " + owner->second);
    }
    for (const auto& key : registered)
        if (!found.count(key)) Fail("registered but not in source: " + std::to_string(key.first) + " " + key.second);
    if (!failures) std::cout << "private messages passed: " << found.size() << " registered\n";
    return failures ? 1 : 0;
}

#include "apps/shell/mifi_feed.h"
#include "platform/windows/text_util.h"
#include "vendor/nlohmann/json.hpp"
#include <array>
#include <stdexcept>
#include <utility>

namespace lume::shell {
namespace {
using Json = nlohmann::json;
constexpr DWORD kMaxPacket = 16 * 1024;
constexpr ULONGLONG kTimeout = 15000;

// An explicit, protected DACL restricts the pipe to this Windows user. Other
// sessions are also separated by the pipe name and verified on connection.
HANDLE OpenFeed(const std::wstring& name) {
    HANDLE token = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token)) return INVALID_HANDLE_VALUE;
    alignas(TOKEN_USER) unsigned char storage[sizeof(TOKEN_USER) + SECURITY_MAX_SID_SIZE]{};
    DWORD bytes = 0;
    const auto read = GetTokenInformation(token, TokenUser, storage, static_cast<DWORD>(sizeof(storage)), &bytes);
    CloseHandle(token);
    if (!read) return INVALID_HANDLE_VALUE;
    const auto sid = reinterpret_cast<const TOKEN_USER*>(storage)->User.Sid;
    alignas(ACL) unsigned char memory[sizeof(ACL) + sizeof(ACCESS_ALLOWED_ACE) + SECURITY_MAX_SID_SIZE]{};
    auto* acl = reinterpret_cast<ACL*>(memory);
    SECURITY_DESCRIPTOR descriptor{};
    if (!IsValidSid(sid) ||
        !InitializeAcl(acl, static_cast<DWORD>(sizeof(memory)), ACL_REVISION) ||
        !AddAccessAllowedAce(acl, ACL_REVISION, FILE_ALL_ACCESS, sid) ||
        !InitializeSecurityDescriptor(&descriptor, SECURITY_DESCRIPTOR_REVISION) ||
        !SetSecurityDescriptorDacl(&descriptor, TRUE, acl, FALSE) ||
        !SetSecurityDescriptorControl(&descriptor, SE_DACL_PROTECTED, SE_DACL_PROTECTED))
        return INVALID_HANDLE_VALUE;
    SECURITY_ATTRIBUTES attributes{sizeof(SECURITY_ATTRIBUTES), &descriptor, FALSE};
    return CreateNamedPipeW(name.c_str(), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
        PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
        1, 0, 64 * 1024, 0, &attributes);
}

std::wstring Clean(const Json& source, std::size_t limit) {
    const auto value = text::Wide(source.get_ref<const std::string&>());
    std::wstring result;
    result.reserve(limit);
    bool space = false;
    for (std::size_t i = 0; i < value.size() && result.size() < limit; ++i) {
        const auto c = value[i];
        if (c <= 0x20 || (c >= 0x7f && c <= 0xa0) || c == 0x061c || c == 0x200b ||
            c == 0x200e || c == 0x200f || (c >= 0x2028 && c <= 0x202e) ||
            (c >= 0x2060 && c <= 0x206f) || c == 0xfeff) {
            space = !result.empty();
            continue;
        }
        // All input passed strict UTF-8 decoding. Never cut a surrogate pair.
        const bool pair = c >= 0xd800 && c <= 0xdbff;
        if (result.size() + (space ? 1u : 0u) + (pair ? 2u : 1u) > limit) break;
        if (space) result.push_back(L' ');
        space = false;
        result.push_back(c);
        if (pair && i + 1 < value.size()) result.push_back(value[++i]);
    }
    return result;
}

bool SameRows(const MifiSnapshot& a,const MifiSnapshot& b) {
    if (a.status!=b.status || a.network!=b.network || a.band!=b.band ||
        a.temp!=b.temp || a.demo!=b.demo || a.messages.size()!=b.messages.size()) return false;
    for (std::size_t i=0;i<a.messages.size();++i) {
        const auto& left=a.messages[i];const auto& right=b.messages[i];
        if(left.sender!=right.sender || left.time!=right.time ||
           left.text!=right.text || left.fresh!=right.fresh) return false;
    }
    return true;
}

bool Decode(const char* bytes, DWORD count, MifiSnapshot& out) {
    try {
        const auto doc = Json::parse(bytes, bytes + count, [](int depth, Json::parse_event_t, Json&) {
            if (depth > 4) throw std::invalid_argument("nested packet");
            return true;
        });
        MifiSnapshot data;
        data.status = text::Wide(doc.at("status").get_ref<const std::string&>());
        if (data.status != L"ok" && data.status != L"login" && data.status != L"offline" &&
            data.status != L"loading" && data.status != L"partial") return false;
        data.demo = doc.at("demo").get<bool>();
        if (data.status == L"ok" || data.status == L"partial") {
            data.network = Clean(doc.at("network"), 48);
            data.band = Clean(doc.at("band"), 48);
            data.temp = Clean(doc.at("temp"), 24);
            const auto& messages = doc.at("messages");
            if (!messages.is_array()) return false;
            for (const auto& row : messages) {
                if (data.messages.size() == 3) break;
                data.messages.push_back({Clean(row.at("sender"), 48), Clean(row.at("time"), 32),
                                         Clean(row.at("text"), 120), row.value("fresh",false)});
            }
        }
        out = std::move(data);
        return true;
    } catch (...) { return false; }
}
}  // namespace

bool MifiFeed::Start() {
    if (pipe_ != INVALID_HANDLE_VALUE) return true;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &session_)) return false;
    std::wstring path(32768, L'\0');
    const auto n = GetModuleFileNameW(nullptr, path.data(), static_cast<DWORD>(path.size()));
    if (!n || n >= path.size()) return false;
    path.resize(n);
    const auto slash = path.find_last_of(L"\\/");
    if (slash == std::wstring::npos) return false;
    image_ = path.substr(0, slash + 1) + L"WiFi\\WiFi.exe";
#ifdef LUMADESK_SIMULATION
    pipe_ = OpenFeed(L"\\\\.\\pipe\\LumaDesk.Card.Simulation." + std::to_wstring(session_));
#else
    pipe_ = OpenFeed(L"\\\\.\\pipe\\LumaDesk.Card.v2." + std::to_wstring(session_));
#endif
    if (pipe_ == INVALID_HANDLE_VALUE) return false;
    // In NOWAIT mode the first call arms the listener, without waiting for a writer.
    ConnectNamedPipe(pipe_, nullptr);
    return true;
}

bool MifiFeed::Accept() {
    if (ConnectNamedPipe(pipe_, nullptr)) return false; // New listening instance.
    const DWORD error = GetLastError();
    if (error == ERROR_PIPE_LISTENING) return false;
    if (error == ERROR_PIPE_CONNECTED) {
        ULONG pid = 0;
        DWORD session = 0;
        if (GetNamedPipeClientProcessId(pipe_, &pid) && pid &&
            ProcessIdToSessionId(pid, &session) && session == session_) {
            std::wstring path(32768, L'\0');
            const auto process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, FALSE, pid);
            if (process) {
                DWORD n = static_cast<DWORD>(path.size());
                if (QueryFullProcessImageNameW(process, 0, path.data(), &n) &&
                    CompareStringOrdinal(path.data(), static_cast<int>(n), image_.data(),
                        static_cast<int>(image_.size()), TRUE) == CSTR_EQUAL &&
                    WaitForSingleObject(process, 0) == WAIT_TIMEOUT) {
                    client_ = process;
                    lastMessage_ = GetTickCount64();
                    return true;
                }
                CloseHandle(process);
            }
        }
    }
    DisconnectNamedPipe(pipe_);
    ConnectNamedPipe(pipe_, nullptr);
    return false;
}

bool MifiFeed::Disconnect(MifiSnapshot& result) {
    CloseHandle(client_);
    client_ = nullptr;
    DisconnectNamedPipe(pipe_);
    ConnectNamedPipe(pipe_, nullptr);
    if (!published_) return false;
    published_ = false;
    result = MifiSnapshot{};
    result.status = L"offline";
    return true;
}

bool MifiFeed::Poll(MifiSnapshot& result) {
    if (pipe_ == INVALID_HANDLE_VALUE || (!client_ && !Accept())) return false;
    if (WaitForSingleObject(client_, 0) != WAIT_TIMEOUT || GetTickCount64() - lastMessage_ >= kTimeout)
        return Disconnect(result);

    bool changed = false;
    // Bound work per UI tick. One message-mode ReadFile consumes one JSON
    // document; an overlong packet disconnects the writer, never a partial parse.
    for (unsigned i = 0; i < 4; ++i) {
        DWORD pending = 0;
        if (!PeekNamedPipe(pipe_, nullptr, 0, nullptr, &pending, nullptr)) return Disconnect(result);
        if (!pending) break;
        std::array<char, kMaxPacket> packet;
        DWORD size = 0;
        const bool read = ReadFile(pipe_, packet.data(), kMaxPacket, &size, nullptr) != FALSE;
        MifiSnapshot next;
        const bool valid = read && size && Decode(packet.data(), size, next);
        SecureZeroMemory(packet.data(), packet.size());
        if (!valid) return Disconnect(result);
        lastMessage_ = GetTickCount64();
        // Refresh liveness for every packet. Only redraw when a displayed
        // field changes. In particular, expiry of the SMS highlight counts.
        if(!published_ || next.status==L"loading" || !SameRows(result,next)){
            result=std::move(next);
            changed=true;
        }
        published_=true;
    }
    return changed;
}

void MifiFeed::Stop() {
    if (client_) CloseHandle(client_);
    client_ = nullptr;
    if (pipe_ != INVALID_HANDLE_VALUE) {
        DisconnectNamedPipe(pipe_);
        CloseHandle(pipe_);
        pipe_ = INVALID_HANDLE_VALUE;
    }
    published_ = false;
    lastMessage_ = 0;
}
MifiFeed::~MifiFeed() { Stop(); }
}  // namespace lume::shell


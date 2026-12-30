#pragma once
#include <windows.h>
#include <string>
#include <vector>

namespace lume::shell {
struct MifiSms {
    std::wstring sender, time, text;
    bool fresh = false;
};
struct MifiSnapshot {
    std::wstring status = L"loading", network, band, temp;
    bool demo = false;
    std::vector<MifiSms> messages;
};

// UI-thread only. The reader does not retain a copy of the displayed data.
class MifiFeed final {
public:
    MifiFeed() = default;
    MifiFeed(const MifiFeed&) = delete;
    MifiFeed& operator=(const MifiFeed&) = delete;
    bool Start();
    void Stop();
    bool Poll(MifiSnapshot& result);
    ~MifiFeed();
private:
    bool Accept();
    bool Disconnect(MifiSnapshot& result);
    HANDLE pipe_ = INVALID_HANDLE_VALUE, client_ = nullptr;
    DWORD session_ = 0;
    ULONGLONG lastMessage_ = 0;
    std::wstring image_;
    bool published_ = false;
};
}  // namespace lume::shell


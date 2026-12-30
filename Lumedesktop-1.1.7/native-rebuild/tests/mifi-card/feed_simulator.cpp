#ifndef LUMADESK_SIMULATION
#error This receiver must be built with the isolated simulation pipe.
#endif

#include "apps/shell/mifi_feed.h"
#include <algorithm>
#include <cstdio>

namespace {
constexpr ULONGLONG timeoutMs = 75000;

void Report(ULONGLONG started, const char* line) {
    SYSTEMTIME time{};
    GetLocalTime(&time);
    std::printf("%02u:%02u:%02u.%03u +%llums  %s\n",
        static_cast<unsigned>(time.wHour), static_cast<unsigned>(time.wMinute),
        static_cast<unsigned>(time.wSecond), static_cast<unsigned>(time.wMilliseconds),
        GetTickCount64() - started, line);
    std::fflush(stdout);
}
}  // namespace

int main() {
    using namespace lume::shell;
    const auto started = GetTickCount64();
    MifiFeed feed;
    if (!feed.Start()) {
        Report(started, "FAIL receiver unavailable");
        return 2;
    }
    Report(started, "LISTEN isolated simulation, timeout=75s");
    bool baseline = false;
    while (GetTickCount64() - started < timeoutMs) {
        MifiSnapshot data;
        if (!feed.Poll(data)) {
            Sleep(50);
            continue;
        }
        // Do not print any untrusted fields, including sender names, body or time.
        if (!data.demo) {
            if (!data.messages.empty() || data.status == L"ok" || data.status == L"partial") {
                Report(started, "FAIL non-demo packet rejected");
                return 3;
            }
            Report(started, "WAIT no demo snapshot");
            continue;
        }
        const auto fresh = std::count_if(data.messages.begin(), data.messages.end(),
            [](const MifiSms& row) { return row.fresh; });
        const bool metrics = data.network == L"5G SA" && data.band == L"n78" && data.temp == L"39 \u00b0C";
        const char* status = data.status == L"ok" ? "ok" : data.status == L"partial" ? "partial" :
            data.status == L"loading" ? "loading" : data.status == L"login" ? "login" : "offline";
        char summary[192]{};
        std::snprintf(summary, sizeof(summary), "DEMO status=%s rows=%zu fresh=%zu metrics=%s",
            status, data.messages.size(), static_cast<std::size_t>(fresh),
            metrics ? "5G SA / n78 / 39 C" : "pending or unexpected");
        Report(started, summary);
        if (data.messages.size() != 3) continue;
        if (!baseline) {
            if (fresh != 0 || !metrics || data.status != L"ok") {
                Report(started, "FAIL invalid initial snapshot");
                return 4;
            }
            baseline = true;
            Report(started, "BASELINE three existing rows, no highlight");
        } else if (fresh == 1 && data.status == L"ok") {
            Report(started, "PASS three rows, exactly one newly highlighted");
            return 0;
        } else if (fresh > 1) {
            Report(started, "FAIL more than one highlighted row");
            return 5;
        }
    }
    Report(started, baseline ? "TIMEOUT waiting for a new row" : "TIMEOUT waiting for baseline");
    return 1;
}

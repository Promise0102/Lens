// Adapted from Wireless-Device-Battery-Monitor c46ba832 (GPLv3).
// Only the Da BatteryLevel parts of vgn_client.cpp, vgn_protocol.cpp
// and the 3554:FB49 entry in vgn_table.inc. See ../../SOURCES.md.
#include "drivers.h"

namespace {
constexpr BYTE vgnReport = 8;
constexpr BYTE batteryLevel = 4;
constexpr size_t frameSize = 17; // numbered report + 16-byte Da payload

// The Da frame checksum includes the report ID. The sum wraps to 85.
BYTE DaChecksum(const BYTE* frame, BYTE reportId) {
    unsigned sum = 0;
    for (int i = 0; i < 15; ++i) sum += frame[i];
    return static_cast<BYTE>(85 - (sum & 0xff) - reportId);
}

std::vector<BYTE> BuildDaRequest() {
    std::vector<BYTE> frame(frameSize, 0);
    frame[0] = vgnReport;
    frame[1] = batteryLevel;
    frame.back() = DaChecksum(frame.data() + 1, vgnReport);
    return frame;
}

bool DecodeDa(const std::vector<BYTE>& reply, DeviceStatus& s) {
    if (reply.size() != frameSize || reply[0] != vgnReport) return false;
    const BYTE* d = reply.data() + 1;
    if (d[0] != batteryLevel || d[5] > 100 || d[15] != DaChecksum(d, vgnReport)) return false;
    s.percent = d[5];
    s.charging = d[6] == 1;
    s.millivolts = (d[7] << 8) | d[8];
    return true;
}
}

bool IsVgnF2Receiver(const HidColl& c) {
    if (c.vid != 0x3554 || c.pid != 0xfb49 || c.iface != 1 ||
        c.page() != 0xff02 || c.usage() != 2 || c.inLen() != frameSize ||
        c.outLen() != frameSize || c.featLen() || HidProduct(c) != L"VGN DragonFly F2 Ultra+") return false;
    HidDev descriptor;
    return descriptor.OpenFeatureOnly(c) && descriptor.HasInputOutputReport(vgnReport);
}

void PollVgnClient(PollContext& ctx) {
    if (ctx.IsClaimed(0x3554, 0xfb49)) return;
    const auto targets = ctx.Find(0x3554, 0xfb49, IsVgnF2Receiver);
    if (targets.size() != 1) return;
    const auto& c = *targets.front();
    HidDev device;
    if (!device.Open(c)) return;
    const auto request = BuildDaRequest();
    std::vector<BYTE> reply;
    device.Flush();
    // Arm the reply before writing. No other command or input stream is needed.
    if (device.WriteAndRead(request, reply, 1000) < 0 || reply == request) return;
    DeviceStatus s;
    if (!DecodeDa(reply, s)) return;
    s.kind = DeviceKind::Mouse;
    s.name = HidProduct(c);
    s.key = L"vgn:3554:FB49:da";
    s.via = L"2.4 GHz receiver";
    ctx.Add(s, c.vid, c.pid);
}

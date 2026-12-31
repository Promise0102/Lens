// In-memory regression harness. Compile this single translation unit, never
// hid.cpp or the real receiver reader. The real cache and all three protocol
// parsers run against fabricated reports with no Windows device handles.
#include "platform/windows/control_center/peripheral_power.h"
#include "vendor/wireless-battery/src/drivers/drivers.h"
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cwctype>
#include <iterator>
#include <memory>
#include <mutex>
#include <thread>

namespace fake {
std::atomic<ULONGLONG> now{100000};
std::atomic<bool> paused{false};
std::atomic<unsigned> inventories{0}, mouseRequests{0}, keyRequests{0};
HidInventory inventory;
bool hasReport = true, asleep = false, silent = false, charging = false;
int mouseLevel = 83, keyLevel = 61;
enum class Reply { Valid, BadChecksum, Echo, WrongId, WrongCommand, Short };
Reply vgnReply=Reply::Valid;

[[noreturn]] void fail(int line, const char* condition) {
    std::fprintf(stderr, "FAIL check-cache.cpp:%d %s\n", line, condition);
    std::fflush(stderr);
    std::_Exit(1);
}
#define REQUIRE(expr) do { if (!(expr)) fake::fail(__LINE__, #expr); } while (false)

HidColl mouse() {
    HidColl c;
    c.path = L"fixture-mouse";
    c.product = L"MCHOSE K7 Ultra";
    c.vid = 0x3837; c.pid = 0x1001; c.iface = 2;
    c.caps.UsagePage = 0xff01; c.caps.Usage = 1; c.caps.FeatureReportByteLength = 65;
    return c;
}

HidColl keyboard() {
    HidColl c;
    c.path = L"fixture-keyboard";
    c.product = L"AULA F75";
    c.vid = 0x3554; c.pid = 0xfa09; c.iface = 1;
    c.caps.UsagePage = 0xff02; c.caps.Usage = 2;
    c.caps.InputReportByteLength = c.caps.OutputReportByteLength = 20;
    return c;
}
HidColl vgn() {
    auto c=keyboard();
    c.path=L"fixture-vgn"; c.product=L"VGN DragonFly F2 Ultra+"; c.pid=0xfb49;
    c.caps.InputReportByteLength=c.caps.OutputReportByteLength=17;
    return c;
}
unsigned requests() { return mouseRequests.load() + keyRequests.load(); }
BYTE sum(const std::vector<BYTE>& frame) {
    unsigned result = 0;
    for (unsigned i = 0; i < 19; ++i) result += frame[i];
    return static_cast<BYTE>(result);
}
} // namespace fake

HidInventory EnumHidInventory() {
    ++fake::inventories;
    while (fake::paused.load()) std::this_thread::sleep_for(std::chrono::milliseconds(1));
    return fake::inventory;
}
std::wstring HidProduct(const HidColl& c) { return c.product; }
std::wstring Hex4(USHORT value) {
    wchar_t text[8]{};
    std::swprintf(text, std::size(text), L"%04X", static_cast<unsigned>(value));
    return text;
}
int Clamp100(int value) { return std::clamp(value, 0, 100); }

bool HidDev::OpenFeatureOnly(const HidColl& c) { c_ = c; return true; }
bool HidDev::HasInputOutputReport(BYTE id) const {
    REQUIRE(c_.vid==0x3554 && ((c_.pid==0xfa09 && id==0x13)||(c_.pid==0xfb49 && id==8)));
    return fake::hasReport;
}
bool HidDev::Open(const HidColl& c) {
    REQUIRE(c.vid == 0x3554 && (c.pid == 0xfa09 || c.pid == 0xfb49) && fake::hasReport);
    c_ = c;
    return true;
}
void HidDev::Close() {}
void HidDev::Flush() {}
bool HidDev::SetFeature(const std::vector<BYTE>& frame) {
    REQUIRE(c_.vid == 0x3837 && c_.pid == 0x1001 && c_.iface == 2);
    REQUIRE(c_.product == L"MCHOSE K7 Ultra" && c_.page() == 0xff01 && c_.usage() == 1);
    REQUIRE(frame.size() == 65 && (frame[0] == 0x12 || frame[0] == 0x11));
    REQUIRE(frame[1] == 0xf9 && std::all_of(frame.begin() + 2, frame.end(), [](BYTE b) { return b == 0xff; }));
    ++fake::mouseRequests;
    return true;
}
bool HidDev::GetFeature(BYTE id, std::vector<BYTE>& out) {
    out.assign(65, 0xff);
    out[0] = id; out[1] = 0xf9;
    if (!fake::asleep) {
        out[2] = 0x37 ^ 0xff; out[3] = 0x38 ^ 0xff;
        out[10] = 0x09 ^ 0xff;
        out[11] = static_cast<BYTE>(fake::mouseLevel ^ 0xff);
        out[12] = fake::charging ? 0xfe : 0xff;
    }
    return true;
}
bool HidDev::Write(const std::vector<BYTE>& frame, int) {
    REQUIRE(c_.iface == 1 && c_.page() == 0xff02 && c_.usage() == 2);
    REQUIRE(frame.size() == 20 && frame[0] == 0x13 && frame[1] == 0x4a);
    REQUIRE(frame[19] == fake::sum(frame));
    ++fake::keyRequests;
    return true;
}
int HidDev::WriteAndRead(const std::vector<BYTE>& frame, std::vector<BYTE>& out, int timeoutMs, bool*) {
    REQUIRE(c_.vid==0x3554 && c_.pid==0xfb49 && c_.iface==1 && c_.product==fake::vgn().product);
    REQUIRE(c_.page()==0xff02 && c_.usage()==2 && c_.inLen()==17 && c_.outLen()==17 && !c_.featLen());
    REQUIRE(timeoutMs>0 && frame.size()==17 && frame[0]==8 && frame[1]==4 && frame.back()==0x49);
    REQUIRE(std::all_of(frame.begin()+2,frame.end()-1,[](BYTE b){return b==0;}));
    ++fake::mouseRequests;
    if(fake::silent)return -1;
    out=frame;
    using R=fake::Reply;
    if(fake::vgnReply==R::Echo)return 17;
    if(fake::vgnReply==R::WrongId)out[0]=9;
    if(fake::vgnReply==R::WrongCommand)out[1]=3;
    out[6]=static_cast<BYTE>(fake::mouseLevel);
    out[7]=fake::charging?1:0;
    out[8]=0x0e;out[9]=0x10;
    unsigned check=85;
    for(unsigned i=0;i<16;++i)check-=out[i];
    out.back()=static_cast<BYTE>(check);
    if(fake::vgnReply==R::BadChecksum)out.back()^=1;
    if(fake::vgnReply==R::Short)out.pop_back();
    return static_cast<int>(out.size());
}
int HidDev::Read(std::vector<BYTE>& out, int timeoutMs) {
    REQUIRE(timeoutMs > 0);
    if (fake::silent) {
        fake::now.fetch_add(static_cast<ULONGLONG>(timeoutMs));
        return -1;
    }
    out.assign(20, 0);
    out[0] = 0x13; out[1] = 0xca; out[2] = 1;
    out[5] = static_cast<BYTE>(fake::keyLevel);
    out[6] = fake::charging ? 0x10 : 0x01;
    out[19] = fake::sum(out);
    return 20;
}

// The mocked clock makes the 30-minute expiry instantaneous. Only the
// production code below sees the replacement time functions.
#define GetTickCount64() (fake::now.load())
#define Sleep(ms) ((void)fake::now.fetch_add(static_cast<ULONGLONG>(ms)))
#include "vendor/wireless-battery/src/drivers/mchose.cpp"
#include "vendor/wireless-battery/src/drivers/aula.cpp"
#include "vendor/wireless-battery/src/drivers/vgn_client.cpp"
#include "platform/windows/control_center/peripheral_power.cpp"
#undef Sleep
#undef GetTickCount64

namespace {
using namespace lume::platform::windows::control_center;
using State = PeripheralState;
PeripheralPower completed() {
    const auto until = std::chrono::steady_clock::now() + std::chrono::seconds(4);
    while (std::chrono::steady_clock::now() < until) {
        auto value = ReadPower();
        if (!value.loading) return value;
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    fake::fail(__LINE__, "worker did not finish");
}
PeripheralPower refresh(ULONGLONG elapsed = 60000, bool manual = false) {
    const auto before = fake::inventories.load();
    fake::now.fetch_add(elapsed);
    REQUIRE(ReadPower(true, manual).loading);
    auto value = completed();
    REQUIRE(fake::inventories == before + 1 && value.checkedAt == fake::now.load());
    return value;
}
void rejected(const std::vector<HidColl>& inputs, State mouse, State keyboard) {
    fake::inventory.colls = inputs;
    const auto before = fake::requests();
    const auto value = refresh();
    REQUIRE(value.mouse.state == mouse && value.keyboard.state == keyboard);
    REQUIRE(value.mouse.percent == -1 && value.keyboard.percent == -1);
    REQUIRE(fake::requests() == before);
}
} // namespace

int main() {
    using namespace lume::platform::windows::control_center;
    REQUIRE(!ReadPower().loading && ReadPower().mouse.state == State::Pending && !fake::inventories);
    fake::inventory.complete = true;
    fake::inventory.colls = {fake::mouse(), fake::keyboard()};
    fake::paused = true;
    REQUIRE(ReadPower(true).loading);
    for (int i = 0; i < 20; ++i) REQUIRE(ReadPower(true, true).loading);
    fake::paused = false;
    auto state = completed();
    REQUIRE(fake::inventories == 1 && fake::mouseRequests == 1 && fake::keyRequests == 1);
    REQUIRE(state.mouse.state == State::Ready && state.mouse.percent == 83);
    REQUIRE(state.keyboard.state == State::Ready && state.keyboard.percent == 61);
    REQUIRE(state.mouse.name == L"MCHOSE K7 Ultra" && state.keyboard.name == L"AULA F75");
    std::puts("PASS initial levels + one in-flight request across 20 manual refreshes");

    fake::now.fetch_add(4999);
    REQUIRE(!ReadPower(true, true).loading && fake::inventories == 1);
    fake::charging = true; fake::mouseLevel = 88; fake::keyLevel = 50;
    state = refresh(1, true);
    REQUIRE(state.mouse.state == State::Charging && state.mouse.percent == 88);
    REQUIRE(state.keyboard.state == State::Charging && state.keyboard.percent == -1);
    REQUIRE(state.keyboard.receiverPercent == 50 && state.keyboard.lastLevel == 61);
    fake::now.fetch_add(59999);
    REQUIRE(!ReadPower(true).loading && fake::inventories == 2);
    fake::keyLevel = 100;
    state = refresh(1);
    REQUIRE(state.keyboard.state == State::Charging && state.keyboard.percent == 100);
    std::puts("PASS 5s manual and 60s automatic gates + frozen charging report vs confirmed full");

    fake::charging = false; fake::asleep = true; fake::silent = true;
    state = refresh();
    REQUIRE(state.mouse.state == State::Sleeping && state.mouse.percent == -1 && state.mouse.lastLevel == 88);
    REQUIRE(state.keyboard.state == State::NoReply && state.keyboard.percent == -1);
    REQUIRE(state.keyboard.receiverPercent == -1 && state.keyboard.lastLevel == 100);
    state = refresh(30 * 60000 + 1);
    REQUIRE(state.keyboard.lastLevel == -1 && state.mouse.lastLevel == -1);
    REQUIRE(!state.mouse.lastRead && !state.keyboard.lastRead);
    std::puts("PASS sleeping mouse, silent keyboard, stale levels expire after 30 minutes");

    fake::asleep = false; fake::silent = false;
    state = refresh();
    REQUIRE(state.keyboard.lastLevel == 100 && state.mouse.lastLevel == 88);
    fake::inventory.colls.clear();
    state = refresh();
    REQUIRE(state.mouse.state == State::Missing && state.keyboard.state == State::Missing);
    REQUIRE(state.mouse.lastLevel == -1 && state.keyboard.lastLevel == -1);
    fake::inventory.complete = false;
    rejected({}, State::NoReply, State::NoReply);
    fake::inventory.complete = true;
    std::puts("PASS unplug clears cache; incomplete enumeration is not a confirmed unplug");

    auto m = fake::mouse(), k = fake::keyboard();
    m.pid = 0x1014; k.pid = 0xf000;
    rejected({m, k}, State::Missing, State::Missing);
    m = fake::mouse(); k = fake::keyboard();
    m.iface = 0; k.iface = 0;
    rejected({m, k}, State::InUse, State::InUse);
    m = fake::mouse(); k = fake::keyboard();
    m.caps.UsagePage = k.caps.UsagePage = 1;
    rejected({m, k}, State::InUse, State::InUse);
    m = fake::mouse(); k = fake::keyboard();
    m.caps.FeatureReportByteLength = 64; k.caps.OutputReportByteLength = 21;
    rejected({m, k}, State::InUse, State::InUse);
    m = fake::mouse(); k = fake::keyboard();
    m.product = L"Different mouse"; fake::hasReport = false;
    rejected({m, k}, State::InUse, State::InUse);
    fake::hasReport = true;
    m = fake::mouse(); m.path = L"second mouse"; k.path = L"second keyboard";
    rejected({m, fake::mouse(), k, fake::keyboard()}, State::Ambiguous, State::Ambiguous);
    std::puts("PASS no requests for incorrect IDs, interfaces, usage pages, lengths, name, report ID or duplicates");

    fake::inventory.colls = {fake::mouse(), fake::keyboard()};
    state = refresh();
    REQUIRE(state.mouse.percent == 88 && state.keyboard.percent == 100);
    fake::asleep = fake::silent = true;
    fake::inventory.colls = {m, k};
    state = refresh();
    REQUIRE(state.mouse.lastLevel == -1 && state.keyboard.lastLevel == -1);
    std::puts("PASS replacement receiver cannot inherit history");

    auto vgn=fake::vgn();
    fake::asleep=fake::silent=false;
    fake::mouseLevel=30;
    fake::inventory.colls={fake::mouse(),vgn,fake::keyboard()};
    const auto before=fake::mouseRequests.load();
    state=refresh();
    REQUIRE(state.mouse.state==State::Ready && state.mouse.percent==30 && state.mouse.name==vgn.product);
    REQUIRE(fake::mouseRequests==before+1 && state.keyboard.percent==100);
    fake::inventory.colls={vgn};
    fake::charging=true;fake::mouseLevel=0;
    state=refresh();
    REQUIRE(state.mouse.state==State::Charging && state.mouse.percent==0);
    fake::charging=false;fake::mouseLevel=100;
    REQUIRE(refresh().mouse.percent==100);
    using R=fake::Reply;
    for(auto reply:{R::BadChecksum,R::Echo,R::WrongId,R::WrongCommand,R::Short}){
        fake::vgnReply=reply;
        state=refresh();
        REQUIRE(state.mouse.state==State::NoReply && state.mouse.percent==-1 && state.mouse.lastLevel==100);
    }
    fake::vgnReply=R::Valid;fake::mouseLevel=101;
    REQUIRE(refresh().mouse.percent==-1);
    fake::silent=true;
    REQUIRE(refresh().mouse.state==State::NoReply);
    std::puts("PASS VGN F2 Ultra+ selected, charging and invalid battery replies");
    fake::hasReport=false;
    rejected({vgn},State::InUse,State::Missing);
    fake::hasReport=true;
    vgn.caps.UsagePage=1;
    rejected({vgn},State::InUse,State::Missing);
    vgn=fake::vgn();vgn.caps.OutputReportByteLength=16;
    rejected({vgn},State::InUse,State::Missing);
    vgn=fake::vgn();vgn.product=L"VGN USB Receiver";
    rejected({vgn},State::InUse,State::Missing);
    vgn=fake::vgn();vgn.path=L"fixture-vgn-2";
    rejected({vgn,fake::vgn()},State::Ambiguous,State::Missing);
    std::printf("PASS rejected mismatched/duplicate VGN descriptors. %u simulated scans, no HID backend.\n",
                fake::inventories.load());
    return 0;
}

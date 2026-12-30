// No player, accessibility provider or real desktop is inspected.
#include <windows.h>
#include <atomic>
#include <cassert>
#include <cstdio>
#include <string>
#include <thread>
namespace {
std::atomic<int> probes{0};
std::atomic<bool> blocked{false};
BOOL WINAPI EmptyLyricWindows(WNDENUMPROC, LPARAM) {
    ++probes;
    while (blocked.load()) Sleep(1);
    return TRUE;
}
HWND WINAPI EmptyUserTaskbar(HWND, HWND, LPCWSTR, LPCWSTR) { return nullptr; }
}
#define EnumWindows EmptyLyricWindows
#define FindWindowExW EmptyUserTaskbar
#include "apps/shell/netease_visible_lyrics.cpp"
#undef FindWindowExW
#undef EnumWindows
using namespace lume::shell;
int main() {
    assert(IsPlayerPath(L"D:\\Mock\\CloudMusic.exe"));
    assert(!IsPlayerPath(L"D:\\Mock\\cloudmusic-helper.exe"));
    assert(!IsPlayerPath(L"D:\\Mock\\mycloudmusic.exe"));
    assert(Dedicated(Identifier(L"OrpheusDesktopLyrics")));
    assert(Dedicated(Identifier(L"任务栏歌词")));
    assert(!Dedicated(Identifier(L"网易云音乐")));
    assert(ExplicitRow(Identifier(L"current-lyric"),{},{}));
    assert(ExplicitRow({},Identifier(L"lrc-line active"),{}));
    assert(ExplicitRow(L"lyricitem",{},L"live=polite;current=true;selected=true"));
    assert(!ExplicitRow({},L"active",L"current=true"));
    assert(!ExplicitRow(L"lyricitem",{},{ }));
    assert(!ExplicitRow(L"lyricitem",{},L"current=trueish"));
    assert(!ExplicitRow(L"currentlyric",{},L"current=false"));
    assert(!ExplicitRow(L"lyric",L"inactive",{}));
    for(auto tag : {L"playlist", L"recommended", L"history", L"search", L"prev", L"next", L"button"})
        assert(!ExplicitRow(L"currentlyric",tag,L"current=true"));
    assert(!Sanitize(L"暂无歌词"));
    assert(!Sanitize(L"00:07 / 02:50"));
    assert(!Sanitize(L"测试行 1\n测试行 2"));
    assert(!Sanitize(std::wstring(351,L'A')));
    assert(!Sanitize(std::wstring(1,wchar_t(0xd800))));
    assert(Sanitize(L"  测试样例  😊  ") == L"测试样例  😊");
    Selection check;
    check.Consider(false,{},L"active",{},L"无关提示");
    assert(!check.Value());
    check.Consider(true,{},L"",{},L"测试行 A");
    assert(check.Value() == L"测试行 A");
    check.Consider(true,{},{},{},L"测试行 A");
    assert(check.Value() == L"测试行 A");
    check.Consider(true,{},{},{},L"测试行 B");
    assert(!check.Value());
    check.Consider(false,Identifier(L"Lyric-Current"),{},{},L"测试行 C");
    assert(check.Value() == L"测试行 C");
    check.Consider(true,{},L"lyricnext",{},L"测试行 D");
    assert(check.Value() == L"测试行 C");
    check.Consider(true,{},L"lyric",L"current=true",L"测试行 E");
    assert(!check.Value());
    Selection id;
    id.Consider(false,L"lyricline",{},L"current=false",L"其他行");
    assert(!id.Value());
    id.Consider(false,L"lyricline",{},L"current=true",L"当前测试行");
    assert(id.Value()==L"当前测试行");
    NeteaseVisibleLyrics reader;
    blocked=true;
    assert(!reader.Snapshot());
    for (int i = 0; i < 400 && !probes.load(); ++i) Sleep(5);
    assert(probes.load()==1);
    const auto start=GetTickCount64();
    for(int i=0;i<10000;++i)assert(!reader.Snapshot());
    reader.Clear();
    assert(GetTickCount64()-start<250);
    assert(!reader.Snapshot());
    blocked=false;
    for (int i = 0; i < 400 && probes.load()<2; ++i) Sleep(5);
    assert(probes.load()==2);
    for(int i=0;i<50;++i){assert(!reader.Snapshot());Sleep(5);}
    assert(probes.load()==2);
    reader.Clear();
    std::puts("PASS: visible-text selection, ambiguity, current-row priority, suppression, bounded polling, cancellation and idle backoff.");
}

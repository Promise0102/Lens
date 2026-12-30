#include "platform/windows/wallpaper/desktop_still.h"
#include "platform/windows/wallpaper/engine_frame.h"
#include "vendor/nlohmann/json.hpp"
#include <tlhelp32.h>
#include <wincrypt.h>
#include <objbase.h>
#include <cwctype>
#include <fstream>
#include <mutex>
#include <thread>
#include <utility>
#include <vector>
namespace lume::platform::windows {
namespace {
namespace fs=std::filesystem;
using Json=nlohmann::json;
bool Local(const fs::path& file){
    const auto& p=file.native();
    if(p.size()<4||p.size()>32700||!iswalpha(p[0])||p[1]!=L':'||p[2]!=L'\\'||
        p.find(L':',2)!=p.npos||p.find(L'\0')!=p.npos||GetDriveTypeW(file.root_path().c_str())!=DRIVE_FIXED)return false;
    auto dir=file.root_path();
    for(const auto& part:file.relative_path()){
        if(part==L".."||part==L".")return false;
        dir/=part;
        auto attrs=GetFileAttributesW(dir.c_str());
        if(attrs==INVALID_FILE_ATTRIBUTES||(attrs&FILE_ATTRIBUTE_REPARSE_POINT))return false;
    }
    return true;
}
std::string SmallFile(const fs::path& file){
    if(!Local(file))return {};
    std::ifstream stream(file,std::ios::binary|std::ios::ate);
    const auto n=static_cast<std::streamoff>(stream.tellg());
    if(n<=0||n>8*1024*1024)return {};
    std::string data(static_cast<size_t>(n),'\0');
    stream.seekg(0);if(!stream.read(data.data(),n))return {};
    return data;
}
fs::path RunningEngine(){
    auto list=CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0);
    if(list==INVALID_HANDLE_VALUE)return {};
    fs::path root;
    PROCESSENTRY32W e{};e.dwSize=sizeof(e);
    DWORD session=0;ProcessIdToSessionId(GetCurrentProcessId(),&session);
    for(BOOL ok=Process32FirstW(list,&e);ok;ok=Process32NextW(list,&e)){
        if(_wcsicmp(e.szExeFile,L"wallpaper64.exe")&&_wcsicmp(e.szExeFile,L"wallpaper32.exe"))continue;
        DWORD other=0;
        if(!ProcessIdToSessionId(e.th32ProcessID,&other)||session!=other)continue;
        auto process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,e.th32ProcessID);
        if(!process)continue;
        std::wstring path(32768,0);DWORD length=static_cast<DWORD>(path.size());
        const auto read=QueryFullProcessImageNameW(process,0,path.data(),&length);
        CloseHandle(process);if(!read)continue;
        path.resize(length);
        auto dir=fs::path(path).parent_path();
        if(!_wcsicmp(dir.filename().c_str(),L"wallpaper_engine")&&Local(dir/L"config.json")){root=dir;break;}
    }
    CloseHandle(list);return root;
}
fs::path LocateEngine(){
    if(auto root=RunningEngine();!root.empty())return root;
    wchar_t path[2048]{};DWORD size=sizeof(path);
    if(RegGetValueW(HKEY_CURRENT_USER,L"Software\\Valve\\Steam",L"SteamPath",RRF_RT_REG_SZ,
        nullptr,path,&size)!=ERROR_SUCCESS)return {};
    const auto steam=fs::path(path).make_preferred();
    std::vector<fs::path> roots{steam};
    auto vdf=SmallFile(steam/L"steamapps"/L"libraryfolders.vdf");
    for(size_t p=0;roots.size()<48&&(p=vdf.find("\"path\"",p))!=vdf.npos;){
        const auto a=vdf.find('"',p+6);if(a==vdf.npos)break;
        const auto b=vdf.find('"',a+1);if(b==vdf.npos)break;
        auto raw=vdf.substr(a+1,b-a-1);p=b+1;
        for(size_t j=0;(j=raw.find("\\\\",j))!=raw.npos;++j)raw.erase(j,1);
        roots.push_back(fs::u8path(raw));
    }
    for(const auto& dir:roots){
        const auto root=dir/L"steamapps"/L"common"/L"wallpaper_engine";
        if(Local(root/L"config.json"))return root;
    }
    return {};
}
unsigned Index(HWND hwnd){
    MONITORINFOEXW m{};m.cbSize=sizeof(m);
    if(!GetMonitorInfoW(MonitorFromWindow(hwnd,MONITOR_DEFAULTTOPRIMARY),&m)||(m.dwFlags&MONITORINFOF_PRIMARY))return 0;
    std::wstring name=m.szDevice;
    const auto at=name.find_last_not_of(L"0123456789");
    if(at!=name.npos&&at+1<name.size()){
        const auto n=wcstoul(name.c_str()+at+1,nullptr,10);
        if(n>1&&n<=32)return static_cast<unsigned>(n-1);
    }
    return 1;
}
std::wstring MessageFor(const std::vector<unsigned char>& image){
    std::wstring payload;
    if(!image.empty()&&image.size()<=8*1024*1024){
        DWORD n=0;
        const auto size=static_cast<DWORD>(image.size());
        const DWORD flags=CRYPT_STRING_BASE64|CRYPT_STRING_NOCRLF;
        if(!CryptBinaryToStringW(image.data(),size,flags,nullptr,&n)||!n)return {};
        payload.resize(n);
        if(!CryptBinaryToStringW(image.data(),size,flags,payload.data(),&n))return {};
        payload.resize(n);
    }
    return L"{\"version\":1,\"type\":\"desktop-still\",\"jpeg\":\""+payload+L"\"}";
}
}
std::filesystem::path SelectedEngineWallpaper(unsigned monitor){
    try{
        const auto root=LocateEngine();if(root.empty())return {};
        const auto config=Json::parse(SmallFile(root/L"config.json"),nullptr,false);
        if(!config.is_object())return {};
        for(const auto& profile:config){
            if(!profile.is_object()||!profile.contains("general"))continue;
            const auto& general=profile["general"];
            if(!general.is_object()||!general.contains("wallpaperconfig"))continue;
            const auto& prefs=general["wallpaperconfig"];
            if(!prefs.is_object()||!prefs.contains("selectedwallpapers"))continue;
            const auto& list=prefs["selectedwallpapers"];
            if(!list.is_object()||list.empty())continue;
            auto entry=list.find("Monitor"+std::to_string(monitor));
            if(entry==list.end())entry=list.find("Monitor0");
            if(entry==list.end())entry=list.begin();
            if(!entry->is_object()||!entry->contains("file")||!(*entry)["file"].is_string())continue;
            auto file=fs::u8path((*entry)["file"].get<std::string>()).make_preferred();
            if(!file.is_absolute())file=root/file;
            auto lower=file.wstring();
            for(auto& ch:lower)ch=static_cast<wchar_t>(std::towlower(ch));
            if(lower.find(L"\\steamapps\\workshop\\content\\431960\\")==lower.npos&&
               lower.find(L"\\wallpaper_engine\\projects\\")==lower.npos)continue;
            if(!_wcsicmp(file.filename().c_str(),L"scene.json")&&Local(file.parent_path()/L"scene.pkg"))
                file=file.parent_path()/L"scene.pkg";
            if(Local(file))return file;
        }
    } catch(...){}
    return {};
}
struct DesktopStill::State {
    std::mutex mutex;
    bool reading=false;
    ULONGLONG checked=0;
    unsigned monitor=0;
    fs::path file;
    fs::file_time_type stamp{};
    std::wstring pending;
};
DesktopStill::DesktopStill():state_(std::make_shared<State>()){}
void DesktopStill::Request(HWND hwnd,UINT complete){
    const auto index=Index(hwnd);
    const auto shared=state_;
    std::lock_guard<std::mutex> lock(shared->mutex);
    const auto now=GetTickCount64();
    if(shared->reading||(index==shared->monitor&&shared->checked&&now-shared->checked<1800))return;
    shared->reading=true;shared->monitor=index;shared->checked=now;
    try{
        std::thread([shared,index,hwnd,complete]{
            std::wstring pending;
            const auto com=CoInitializeEx(nullptr,COINIT_MULTITHREADED);
            try{
                auto file=SelectedEngineWallpaper(index);
                std::error_code ec;
                const auto stamp=file.empty()?fs::file_time_type{}:fs::last_write_time(file,ec);
                if(!ec&&(file!=shared->file||stamp!=shared->stamp)){
                    const auto bytes=file.empty()?std::vector<unsigned char>{}:ReadEngineFrameJpeg(file);
                    pending=MessageFor(bytes);
                    shared->file=bytes.empty()?fs::path{}:file;
                    shared->stamp=bytes.empty()?fs::file_time_type{}:stamp;
                }
            }catch(...){}
            if(SUCCEEDED(com))CoUninitialize();
            std::lock_guard<std::mutex> guard(shared->mutex);
            shared->reading=false;
            if(!pending.empty()){
                shared->pending=std::move(pending);
                PostMessageW(hwnd,complete,0,0);
            }
        }).detach();
    }catch(...){shared->reading=false;}
}
std::wstring DesktopStill::Take(){
    std::lock_guard<std::mutex> lock(state_->mutex);
    return std::exchange(state_->pending,{});
}
} // namespace lume::platform::windows

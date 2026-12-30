#pragma once
#include "platform/windows/organizer/organizer_icons.h"
#include "platform/windows/text_util.h"
#include <tlhelp32.h>
#include <algorithm>
#include <atomic>
#include <cwctype>
#include <deque>
#include <memory>
#include <string>
#include <string_view>

namespace lume::platform::windows::player_icon {
using Bitmap=std::shared_ptr<const WidgetBitmap>;
#if defined(LENS_SYNTHETIC_PLAYER_ICON)
// Offline harness: no registry, process enumeration, Shell or icon-host access.
Bitmap SyntheticBadge(const std::wstring& identity);
#endif
// SMTC carries an application identifier, never a trusted executable path.
// Map only identities known here, or an exact process basename found locally.
inline std::wstring Identity(const std::string& app){
    if(app.empty()||app.size()>768||app=="LumaDesk:preview")return {};
    auto id=text::Wide(app);
    if(id.empty()||id.find_first_of(L"\\/:")!=id.npos){
        if(app=="LumaDesk:caption")return L"cloudmusic.exe";
        return {};
    }
    for(auto& ch:id){
        if(ch<32)return {};
        ch=static_cast<wchar_t>(std::towlower(ch));
    }
    const auto token=[&](std::wstring_view name){
        auto pos=id.find(name);
        while(pos!=id.npos){
            const auto end=pos+name.size();
            if((!pos||!std::iswalnum(id[pos-1]))&&(end==id.size()||!std::iswalnum(id[end])))return true;
            pos=id.find(name,pos+1);
        }
        return false;
    };
    if(token(L"cloudmusic")||token(L"neteasecloudmusic")||token(L"网易云音乐"))return L"cloudmusic.exe";
    if(token(L"qqmusic")||token(L"qq音乐"))return L"qqmusic.exe";
    if(token(L"spotify")||token(L"spotifyab"))return L"spotify.exe";
    if(token(L"kugou")||token(L"kugoumusic"))return L"kugou.exe";
    if(token(L"kuwo")||token(L"kwmusic"))return L"kwmusic.exe";
    if(token(L"foobar2000"))return L"foobar2000.exe";
    if(token(L"vlc"))return L"vlc.exe";
    if(token(L"chrome"))return L"chrome.exe";
    if(token(L"msedge")||token(L"microsoftedge"))return L"msedge.exe";
    if(token(L"firefox"))return L"firefox.exe";
    if(id.size()>4&&id.size()<=144&&id.compare(id.size()-4,4,L".exe")==0&&
       id.find_first_of(L"*?\"<>|!")==id.npos)return id;
    return {};
}
inline bool LocalPlayer(const std::wstring& path,const std::wstring& name){
    if(path.size()<7||path.size()>32766||path[1]!=L':'||path[2]!=L'\\'||path.find(L':',2)!=path.npos||
       path.find_first_of(L"/*?\"<>|")!=path.npos||path.find(L'\0')!=path.npos)return false;
    const auto slash=path.find_last_of(L'\\');
    if(slash==path.npos||_wcsicmp(path.c_str()+slash+1,name.c_str()))return false;
    const wchar_t drive[]{path.front(),L':',L'\\',0};
    const auto type=GetDriveTypeW(drive);
    if(type!=DRIVE_FIXED&&type!=DRIVE_REMOVABLE&&type!=DRIVE_RAMDISK)return false;
    const DWORD attr=GetFileAttributesW(path.c_str());
    return attr!=INVALID_FILE_ATTRIBUTES&&!(attr&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT|FILE_ATTRIBUTE_OFFLINE));
}
inline std::wstring Registered(const std::wstring& name){
    const auto paths=std::wstring(L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\")+name;
    const auto uninstall=std::wstring(L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\");
    for(auto root:{HKEY_CURRENT_USER,HKEY_LOCAL_MACHINE})for(DWORD flags:{RRF_SUBKEY_WOW6464KEY,RRF_SUBKEY_WOW6432KEY}){
        const auto read=[&](const std::wstring& key,const wchar_t* field)->std::wstring{
            wchar_t buf[4096]{};DWORD bytes=sizeof(buf);
            if(RegGetValueW(root,key.c_str(),field,RRF_RT_REG_SZ|flags,nullptr,buf,&bytes)!=ERROR_SUCCESS)return {};
            std::wstring value=buf;
            if(value.empty())return {};
            if(value.front()==L'"'){
                const auto quote=value.find(L'"',1);
                if(quote==value.npos)return {};
                value=value.substr(1,quote-1);
            }else if(const auto comma=value.rfind(L',');comma!=value.npos&&
                    value.find_first_not_of(L" -0123456789",comma+1)==value.npos)value.resize(comma);
            return LocalPlayer(value,name)?value:std::wstring{};
        };
        if(auto value=read(paths,nullptr);!value.empty())return value;
        if(name==L"cloudmusic.exe"){
            for(const auto* key:{L"网易云音乐",L"CloudMusic",L"NetEase Cloud Music"})
                if(auto value=read(uninstall+key,L"DisplayIcon");!value.empty())return value;
        }else if(name==L"qqmusic.exe"){
            for(const auto* key:{L"QQMusic",L"QQ音乐"})
                if(auto value=read(uninstall+key,L"DisplayIcon");!value.empty())return value;
        }
    }
    return {};
}
inline std::wstring Resolve(const std::wstring& name,const std::atomic_bool& cancelled){
    if(name.empty()||cancelled)return {};
    if(auto path=Registered(name);!path.empty())return path;
    DWORD session=0;
    if(cancelled||!ProcessIdToSessionId(GetCurrentProcessId(),&session))return {};
    const HANDLE list=CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0);
    if(list==INVALID_HANDLE_VALUE)return {};
    PROCESSENTRY32W row{};row.dwSize=sizeof(row);
    wchar_t path[32768]{};
    for(BOOL more=Process32FirstW(list,&row);more&&!cancelled;more=Process32NextW(list,&row)){
        DWORD which=0;
        if(_wcsicmp(row.szExeFile,name.c_str())||!ProcessIdToSessionId(row.th32ProcessID,&which)||which!=session)continue;
        HANDLE process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,row.th32ProcessID);
        if(!process)continue;
        DWORD size=ARRAYSIZE(path);
        const bool ok=QueryFullProcessImageNameW(process,0,path,&size)!=FALSE;
        CloseHandle(process);
        if(ok){CloseHandle(list);return LocalPlayer(path,name)?path:std::wstring{};}
    }
    CloseHandle(list);
    return {};
}
// A bounded identity cache shares the desktop's existing isolated Shell icon
// reader. No folder scan, media access, blocking wait or idle worker per island.
class Cache final {
    struct Task {
        HWND window=nullptr;
        UINT message=0;
        std::wstring identity;
        std::atomic_bool cancelled{false},complete{false};
        Bitmap result;
    };
    struct Entry {std::wstring identity;Bitmap icon;ULONGLONG at;};
    std::deque<Entry> previous_;
    std::shared_ptr<Task> work_;
    std::string app_;
    Bitmap icon_;
    bool netease_=false;
    static void CALLBACK Read(PTP_CALLBACK_INSTANCE,void* ctx)noexcept{
        std::unique_ptr<std::shared_ptr<Task>> holder(static_cast<std::shared_ptr<Task>*>(ctx));
        auto& task=**holder;
        try{
#if defined(LENS_SYNTHETIC_PLAYER_ICON)
            if(!task.cancelled)task.result=SyntheticBadge(task.identity);
#else
            const auto path=Resolve(task.identity,task.cancelled);
            if(!path.empty()&&!task.cancelled)task.result=ReadOrganizerIcon(path,task.cancelled,128);
#endif
        }catch(...){}
        task.complete.store(true,std::memory_order_release);
#if !defined(LENS_SYNTHETIC_PLAYER_ICON)
        if(!task.cancelled)PostMessageW(task.window,task.message,0,0);
#endif
    }
    void Cancel(){if(work_)work_->cancelled=true;work_.reset();}
public:
    ~Cache(){Cancel();}
    void Clear(){Cancel();icon_.reset();app_.clear();previous_.clear();netease_=false;}
    const Bitmap& Image()const{return icon_;}
    bool NetEase()const{return netease_;}
    bool Complete(){
        if(!work_||!work_->complete.load(std::memory_order_acquire))return false;
        auto current=std::move(work_);
        icon_=current->result;
        previous_.push_front({std::move(current->identity),icon_,GetTickCount64()});
        if(previous_.size()>6)previous_.pop_back();
        return true;
    }
    void Select(HWND window,UINT message,const std::string& app){
        if(!window||app==app_)return;
        Cancel();app_=app;icon_.reset();
        auto id=Identity(app);
        netease_=id==L"cloudmusic.exe";
        if(id.empty())return;
        auto prior=std::find_if(previous_.begin(),previous_.end(),[&](const auto& item){return item.identity==id;});
        if(prior!=previous_.end()){
            if(prior->icon||GetTickCount64()-prior->at<30000){icon_=prior->icon;return;}
            previous_.erase(prior);
        }
        work_=std::make_shared<Task>();
        work_->window=window;work_->message=message;work_->identity=std::move(id);
        auto context=std::make_unique<std::shared_ptr<Task>>(work_);
        if(TrySubmitThreadpoolCallback(Read,context.get(),nullptr))context.release();
        else Cancel();
    }
};
} // namespace lume::platform::windows::player_icon

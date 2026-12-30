#include "apps/shell/explorer_glass.h"
#include "apps/shell/explorer_glass_files.h"
#include <windows.h>
#include <bcrypt.h>
#include <tlhelp32.h>
#include <algorithm>
#include <array>
#include <cstring>
#include <cwchar>
#include <filesystem>
#include <mutex>
#include <thread>
#include <utility>
#include <vector>

namespace lume::shell {
namespace {
namespace fs = std::filesystem;
using explorer_files::Style;
fs::path ModFile(const fs::path& root,const Style& style){
    return root/L"AppData"/L"Engine"/L"Mods"/(std::wstring(style.id)+L".ini");
}
struct Handle {
    HANDLE h=nullptr;
    explicit Handle(HANDLE value=nullptr):h(value){}
    Handle(const Handle&)=delete;
    Handle& operator=(const Handle&)=delete;
    Handle(Handle&& other)noexcept:h(std::exchange(other.h,nullptr)){}
    ~Handle(){reset();}
    explicit operator bool()const{return h&&h!=INVALID_HANDLE_VALUE;}
    void reset(HANDLE v=nullptr){if(*this)CloseHandle(h);h=v;}
};
fs::path EngineRoot(){
    std::wstring module(32768,L'\0');
    const DWORD n=GetModuleFileNameW(nullptr,module.data(),static_cast<DWORD>(module.size()));
    if(!n||n>=module.size())return {};
    module.resize(n);
    return fs::path(module).parent_path()/L"Glass"/L"Windhawk";
}
bool IsPath(const fs::path& p,bool folder){
    DWORD flags=GetFileAttributesW(p.c_str());
    return flags!=INVALID_FILE_ATTRIBUTES&&!(flags&FILE_ATTRIBUTE_REPARSE_POINT)&&
        !!(flags&FILE_ATTRIBUTE_DIRECTORY)==folder;
}
bool MatchFile(const fs::path& p,const char* hex,Handle& lock){
    if(!IsPath(p,false)||std::strlen(hex)!=64)return false;
    lock.reset(CreateFileW(p.c_str(),GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,
        FILE_FLAG_SEQUENTIAL_SCAN|FILE_FLAG_OPEN_REPARSE_POINT,nullptr));
    BY_HANDLE_FILE_INFORMATION info{};
    if(!lock||GetFileType(lock.h)!=FILE_TYPE_DISK||!GetFileInformationByHandle(lock.h,&info)||
        (info.dwFileAttributes&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT))||
        info.nFileSizeHigh||!info.nFileSizeLow||info.nFileSizeLow>64*1024*1024u)return false;
    struct Digest {
        BCRYPT_ALG_HANDLE alg=nullptr;
        BCRYPT_HASH_HANDLE hash=nullptr;
        ~Digest(){if(hash)BCryptDestroyHash(hash);if(alg)BCryptCloseAlgorithmProvider(alg,0);}
    } d;
    if(BCryptOpenAlgorithmProvider(&d.alg,BCRYPT_SHA256_ALGORITHM,nullptr,0)<0||
        BCryptCreateHash(d.alg,&d.hash,nullptr,0,nullptr,0,0)<0)return false;
    std::array<UCHAR,32768> bytes{};
    for(;;){
        DWORD size=0;
        if(!ReadFile(lock.h,bytes.data(),static_cast<DWORD>(bytes.size()),&size,nullptr))return false;
        if(!size)break;
        if(BCryptHashData(d.hash,bytes.data(),size,0)<0)return false;
    }
    std::array<UCHAR,32> sum{};
    if(BCryptFinishHash(d.hash,sum.data(),static_cast<ULONG>(sum.size()),0)<0)return false;
    constexpr char digits[]="0123456789abcdef";
    char actual[65]{};
    for(std::size_t i=0;i<sum.size();++i){actual[2*i]=digits[sum[i]>>4];actual[2*i+1]=digits[sum[i]&15];}
    return !_stricmp(hex,actual);
}
std::wstring Field(const fs::path& p,const wchar_t* section,const wchar_t* key){
    wchar_t value[512]{};
    GetPrivateProfileStringW(section,key,L"",value,ARRAYSIZE(value),p.c_str());
    return value;
}
// Keep an upgraded portable profile intact. LumaDesk owns the controls for
// this runtime, which ships without Windhawk's separate desktop interface.
// This is called only after validating our private root and before starting it.
bool ConfigurePortablePreferences(const fs::path& root){
    const auto file=root/L"AppData"/L"settings.ini";
    if(!IsPath(file,false))return false;
    Handle guard(CreateFileW(file.c_str(),FILE_READ_ATTRIBUTES,FILE_SHARE_READ|FILE_SHARE_WRITE,
        nullptr,OPEN_EXISTING,FILE_FLAG_OPEN_REPARSE_POINT,nullptr));
    BY_HANDLE_FILE_INFORMATION info{};
    if(!guard||!GetFileInformationByHandle(guard.h,&info)||info.nNumberOfLinks!=1||
        (info.dwFileAttributes&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT)))return false;
    for(const auto* key:{L"HideTrayIcon",L"DisableUpdateCheck"}){
        if(Field(file,L"Settings",key)==L"1")continue;
        if(!WritePrivateProfileStringW(L"Settings",key,L"1",file.c_str())||
           Field(file,L"Settings",key)!=L"1")return false;
    }
    return true;
}
// Keep ZenDesktop's four unmodified modules. On Windows 11 24H2+
// the paired surfaces live in distinct processes. Windhawk's exclusion list
// can narrow each shared theme without ever extending the original targets.
struct Scope {
    unsigned mask;
    const wchar_t* excluded;
};
Scope Selected(const Style& style,unsigned requested){
    if(style.mask==1u){
        switch(requested&17u){
            case 1u:return {1u,L"SearchHost.exe|SearchApp.exe"};
            case 16u:return {16u,L"StartMenuExperienceHost.exe"};
            default:return {requested&17u,L""};
        }
    }
    if(style.mask==4u){
        switch(requested&36u){
            case 4u:return {4u,L"ShellHost.exe"};
            case 32u:return {32u,L"ShellExperienceHost.exe"};
            default:return {requested&36u,L""};
        }
    }
    return {requested&style.mask,L""};
}
bool ValidExclusion(const Style& style,const std::wstring& value){
    return value.empty()||value==Selected(style,style.mask).excluded||
        value==Selected(style,16u|32u).excluded;
}
bool OnlyBundledStyles(const fs::path& root){
    const auto area=root/L"AppData"/L"Engine";
    const auto mods=area/L"Mods",cfg=area/L"settings.ini";
    for(const auto& dir:{root.parent_path(),root,root/L"AppData",area,mods,mods/L"64"})
        if(!IsPath(dir,true))return false;
    if(!IsPath(cfg,false))return false;
    if(Field(cfg,L"Settings",L"Include")!=explorer_files::targets||Field(cfg,L"Settings",L"Exclude")!=L"*")return false;
    for(const auto* key:{L"InjectIntoCriticalProcesses",L"InjectIntoGames",L"InjectIntoIncompatiblePrograms"})
        if(Field(cfg,L"Settings",key)!=L"0")return false;
    for(const auto& f:fs::directory_iterator(mods)){
        if(_wcsicmp(f.path().extension().c_str(),L".ini"))continue;
        bool known=false;
        for(const auto& style:explorer_files::modules)if(f.path()==ModFile(root,style)){known=true;break;}
        if(!known)return false;
    }
    for(const auto& style:explorer_files::modules){
        const auto mod=ModFile(root,style);
        if(!IsPath(mod,false)||Field(mod,L"Mod",L"LibraryFileName")!=style.library||
           Field(mod,L"Mod",L"Include")!=style.targets||Field(mod,L"Mod",L"Architecture")!=L"x86-64"||
           !Field(mod,L"Mod",L"IncludeCustom").empty()||!ValidExclusion(style,Field(mod,L"Mod",L"ExcludeCustom"))||
           Field(mod,L"Mod",L"IncludeExcludeCustomOnly")==L"1"||
           !Field(mod,L"Mod",L"Exclude").empty())return false;
        const auto flag=Field(mod,L"Mod",L"Disabled");
        if(flag!=L"0"&&flag!=L"1")return false;
    }
    return true;
}
enum class Running{None,Private,Other};
Running Instances(const fs::path& root){
    const auto exe=root/L"windhawk.exe";
    Handle list(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0));
    if(!list)return Running::Other;
    PROCESSENTRY32W e{};e.dwSize=sizeof(e);
    if(!Process32FirstW(list.h,&e))return Running::Other;
    bool own=false;
    do{
        if(_wcsicmp(e.szExeFile,L"windhawk.exe"))continue;
        Handle target(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,e.th32ProcessID));
        std::wstring name(32768,L'\0');DWORD n=static_cast<DWORD>(name.size());
        if(!target||!QueryFullProcessImageNameW(target.h,0,name.data(),&n))return Running::Other;
        name.resize(n);if(_wcsicmp(name.c_str(),exe.c_str()))return Running::Other;
        own=true;
    }while(Process32NextW(list.h,&e));
    return own?Running::Private:Running::None;
}
// Official portable CLI with fixed actions and a bounded integer. No paths,
// command fragments or mod names are supplied by the settings page.
bool Run(const fs::path& root,const wchar_t* name,const std::wstring& args,Handle* child=nullptr){
    const auto exe=root/name;
    auto command=L"\""+exe.wstring()+L"\" "+args;
    STARTUPINFOW si{};si.cb=sizeof(si);si.dwFlags=STARTF_USESHOWWINDOW;si.wShowWindow=SW_HIDE;
    PROCESS_INFORMATION pi{};
    if(!CreateProcessW(exe.c_str(),command.data(),nullptr,nullptr,FALSE,CREATE_NO_WINDOW,
                     nullptr,root.c_str(),&si,&pi))return false;
    Handle h(pi.hProcess);CloseHandle(pi.hThread);
    if(child){child->reset(std::exchange(h.h,nullptr));return true;}
    DWORD code=1;
    return WaitForSingleObject(h.h,5000)==WAIT_OBJECT_0&&GetExitCodeProcess(h.h,&code)&&code==0;
}
using Options=std::vector<std::pair<const wchar_t*,std::wstring>>;
Options Theme(const Style& style,const std::string& mode,int transparency,const std::string& preset){
    if(style.mask==2u){
        const bool zen=mode=="zen",light=mode=="lite";
        // The upstream theme selects blur and automatically changes its tint.
        // Leave desktop context menus alone: they are outside the six surfaces.
        return {{L"theme",style.custom},{L"backgroundTranslucentEffect",zen?L"":L"acrylicblur"},
            {L"backgroundTranslucentEffectRegion",L""},{L"fieldOpacity",L"0"},{L"contextMenuEnable",L"0"},
            {L"tintPreset",zen?L"followSystem":light?L"white":L"darkGray"},
            {L"textColorMode",zen?L"system":light?L"dark":L"white"},
            {L"tintOpacity",std::to_wstring(100-std::clamp(transparency,45,100))}};
    }
    // Seed the visual values from ZenDesktop v5.3.0 deploy.ps1, including
    // the implicit zero opacity for notifications. Always replace the whole
    // triple; otherwise a previous preset's opaque fill leaks into this one.
    const bool liquid=preset=="liquid",soft=preset=="soft",clear=preset=="clear";
    const bool start=style.mask==1u,settings=style.mask==8u;
    int blur=start?5:settings?0:3,opacity=0,luminosity=settings?10:20;
    if(soft){blur=38;opacity=42;luminosity=24;}
    else if(clear){blur=14;opacity=17;luminosity=14;}
    else if(liquid&&!settings){blur=12;opacity=8;luminosity=18;}
    Options options={{L"theme",liquid?L"AppleLiquidGlass":style.custom},
        {L"bgColorMode",L"Default"},{L"textColorMode",L"default"},
        {L"blurPreset",std::to_wstring(blur)},{L"opacityPreset",std::to_wstring(opacity)},
        {L"luminosityPreset",std::to_wstring(luminosity)}};
    if(settings)options.emplace_back(L"lightModeBase",L"20");
    if(style.mask==4u)options.emplace_back(L"lightModeContrast",L"standard");
    return options;
}
bool ConfigureStyles(const fs::path& root,unsigned mask,const std::string& mode,int transparency,const std::string& preset){
    for(const auto& style:explorer_files::modules){
        const auto file=ModFile(root,style);
        const auto scope=Selected(style,mask);
        const bool use=scope.mask!=0;
        if(use){
            if(Field(file,L"Mod",L"ExcludeCustom")!=scope.excluded){
                std::wstring args=std::wstring(L"mod config set ")+style.id+L" excludeCustom";
                if(*scope.excluded){
                    std::wstring excluded=scope.excluded;
                    std::replace(excluded.begin(),excluded.end(),L'|',L' ');
                    args+=L" "+excluded;
                }
                if(!Run(root,L"windhawk-cli.exe",args)||Field(file,L"Mod",L"ExcludeCustom")!=scope.excluded)
                    return false;
            }
            const auto options=Theme(style,mode,transparency,preset);
            const auto matches=[&]{
                for(const auto& [key,value]:options)if(Field(file,L"Settings",key)!=value)return false;
                return true;
            };
            if(!matches()){
                std::wstring args=std::wstring(L"mod settings set ")+style.id;
                for(const auto& [key,value]:options){
                    args+=L" ";args+=key;args+=L"=";
                    args+=!wcscmp(key,L"contextMenuEnable")?L"false":value;
                }
                if(!Run(root,L"windhawk-cli.exe",args)||!matches())return false;
            }
        }
        const auto desired=use?L"0":L"1";
        if(Field(file,L"Mod",L"Disabled")!=desired){
            const auto args=std::wstring(use?L"mod enable ":L"mod disable ")+style.id;
            if(!Run(root,L"windhawk-cli.exe",args)||Field(file,L"Mod",L"Disabled")!=desired)return false;
        }
    }
    return OnlyBundledStyles(root);
}
}
struct ExplorerGlass::Worker{
    std::function<void()> wake;
    std::mutex mutex;
    Handle signal{CreateEventW(nullptr,FALSE,FALSE,nullptr)},process;
    std::vector<Handle> locks;
    std::thread thread;
    fs::path root=EngineRoot();
    bool closing=false,dirty=false;
    unsigned mask=0;
    std::string preset="zen",mode="zen";
    int transparency=77;
    unsigned revision=0;
    std::string status="off";

    explicit Worker(std::function<void()> w):wake(std::move(w)){}
    ~Worker(){Stop();}
    void Stop(){
        {std::lock_guard guard(mutex);closing=true;mask=0;++revision;}
        if(signal)SetEvent(signal.h);
        if(thread.joinable())thread.join();
    }
    void Set(unsigned on,const std::string& appearance,int strength,const std::string& style,bool retry){
        std::lock_guard guard(mutex);
        if(closing)return;
        if(on==mask&&(!(on&2u)||(mode==appearance&&transparency==strength))&&(!(on&61u)||preset==style)&&
           !(retry&&(status=="failed"||status=="missing"||status=="conflict")))return;
        mask=on;mode=appearance;transparency=strength;preset=style;++revision;
        if(!signal){status="failed";return;}
        if(!thread.joinable()){
            if(!on){status="off";return;}
            try{thread=std::thread([this]{Loop();});}catch(...){status="failed";return;}
        }
        status="pending";SetEvent(signal.h);
    }
    bool Alive()const{return process&&WaitForSingleObject(process.h,0)==WAIT_TIMEOUT;}
    const char* ExitEngine(){
        // Never address a separate user's Windhawk instance.
        if(Alive()){
            if(Instances(root)!=Running::Private)return "conflict";
            Run(root,L"windhawk.exe",L"-exit -wait");
            if(WaitForSingleObject(process.h,1000)!=WAIT_OBJECT_0)return "failed";
        }
        process.reset();locks.clear();
        return "off";
    }
    const char* Apply(unsigned on,const std::string& appearance,int strength,const std::string& style){
        if(root.empty()||!IsPath(root/L"windhawk.exe",false))return "missing";
        const auto existing=Instances(root);
        if(existing==Running::Other||(existing==Running::Private&&!Alive()))return "conflict";
        if(!OnlyBundledStyles(root))return "failed";
        if(!Alive()){
            process.reset();locks.clear();
            for(const auto& pinned:explorer_files::files){
                auto path=root/pinned.path;
                for(auto p=path.parent_path();p!=root && !p.empty() && p.has_relative_path();p=p.parent_path())
                    if(!IsPath(p,true))return "failed";
                Handle locked;
                if(!MatchFile(path,pinned.sha,locked)){locks.clear();return "failed";}
                locks.push_back(std::move(locked));
            }
            if(!ConfigurePortablePreferences(root))return "failed";
        }
        if(!ConfigureStyles(root,on,appearance,strength,style))return "failed";
        if(!Alive()){
            if(Instances(root)!=Running::None)return "conflict";
            if(!Run(root,L"windhawk.exe",L"-tray-only",&process))return "failed";
            if(WaitForSingleObject(process.h,650)!=WAIT_TIMEOUT)return "failed";
        }
        return "active";
    }
    void Loop(){
        for(;;){
            const HANDLE handles[]={signal.h,process.h};
            const auto result=WaitForMultipleObjects(process?2u:1u,handles,FALSE,INFINITE);
            if(result==WAIT_FAILED)break;
            unsigned on;std::string appearance,style;
            int strength;unsigned task;
            {
                std::lock_guard guard(mutex);
                if(closing)break;
                on=mask;appearance=mode;strength=transparency;task=revision;style=preset;
            }
            const char* state="off";
            try{
                if(!on)state=ExitEngine();
                else if(result==WAIT_OBJECT_0+1){process.reset();locks.clear();state="failed";}
                else state=Apply(on,appearance,strength,style);
            }catch(...){state="failed";}
            if(on&&!std::strcmp(state,"failed")&&process){try{ExitEngine();}catch(...){}}
            if(!process)locks.clear();
            {
                std::lock_guard guard(mutex);
                if(closing)break;
                if(task!=revision)continue;
                status=state;dirty=true;
            }
            if(wake)wake();
        }
        try{ExitEngine();}catch(...){}
    }
};
ExplorerGlass::ExplorerGlass(std::function<void()> wake):worker_(std::make_unique<Worker>(std::move(wake))){}
ExplorerGlass::~ExplorerGlass()=default;
void ExplorerGlass::Set(unsigned mask,const std::string& mode,int strength,const std::string& style,bool retry){
    worker_->Set(mask&63u,mode,strength,style,retry);
}
void ExplorerGlass::Shutdown(){worker_->Stop();}
std::string ExplorerGlass::Status()const{std::lock_guard guard(worker_->mutex);return worker_->status;}
bool ExplorerGlass::Changed(){std::lock_guard guard(worker_->mutex);return std::exchange(worker_->dirty,false);}
}

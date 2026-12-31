#include "apps/shell/link_session.h"
#include "apps/shell/link_progress.h"
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include "apps/shell/drop_hash.h"
#include "apps/shell/link_receive.h"
#include "platform/windows/paste_history.h"
#include "core/paste_selection.h"
#include <atomic>
#include "platform/windows/local_settings_file_store.h"
#include <thread>
#include <condition_variable>
#include <mutex>
#include <chrono>
#include <deque>
#include <bcrypt.h>
#include <iphlpapi.h>
#include <shlobj.h>
#include <shellapi.h>
#include <tlhelp32.h>
#include "platform/windows/text_util.h"
#include "vendor/nlohmann/json.hpp"
#include <algorithm>
#include <array>
#include <cstdint>
#include <filesystem>
#include <set>
#include <utility>
#include <vector>

namespace lume::shell {
namespace {
namespace fs=std::filesystem;
using Json=nlohmann::json;
constexpr unsigned Port=6779;
constexpr wchar_t WindName[]=L"WindSend-S-Rust.exe";
// Upstream WindSend v1.8.1, unmodified Windows x64 archive.
constexpr char ExecutableDigest[]="264032B4F245808FFD9AF9197CA31C86B179C5BCD8C80A3DC589559745F42BB4";
constexpr char IconDigest[]="270072B2E2D1F1949D6AE50763F277D90395A7DC3F48F7964266A76F99B73E9F";

struct Handle {
    HANDLE value=nullptr;
    Handle()=default;
    ~Handle(){Reset();}
    Handle(const Handle&)=delete;
    Handle& operator=(const Handle&)=delete;
    explicit operator bool() const{return value&&value!=INVALID_HANDLE_VALUE;}
    void Reset(){if(*this)CloseHandle(value);value=nullptr;}
};

fs::path LinkDirectory(){
    std::wstring module(32768,L'\0');
    const auto n=GetModuleFileNameW(nullptr,module.data(),static_cast<DWORD>(module.size()));
    if(!n||n>=module.size())return {};
    module.resize(n);
    return fs::path(module).parent_path()/L"Link";
}

bool Ordinary(const fs::path& file,bool directory){
    const auto a=GetFileAttributesW(file.c_str());
    return a!=INVALID_FILE_ATTRIBUTES&&!(a&FILE_ATTRIBUTE_REPARSE_POINT)&&
           static_cast<bool>(a&FILE_ATTRIBUTE_DIRECTORY)==directory;
}
struct Hash {
    BCRYPT_ALG_HANDLE algorithm=nullptr;
    BCRYPT_HASH_HANDLE hash=nullptr;
    ~Hash(){
        if(hash)BCryptDestroyHash(hash);
        if(algorithm)BCryptCloseAlgorithmProvider(algorithm,0);
    }
};
bool Verified(const fs::path& path,const char* expected,Handle& locked){
    // Keep the verified file open with no write/delete sharing until launch.
    locked.value=CreateFileW(path.c_str(),GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,
                              FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_SEQUENTIAL_SCAN,nullptr);
    BY_HANDLE_FILE_INFORMATION meta{};
    if(!locked||GetFileType(locked.value)!=FILE_TYPE_DISK||
       !GetFileInformationByHandle(locked.value,&meta)||
       (meta.dwFileAttributes&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT))||
       meta.nFileSizeHigh||!meta.nFileSizeLow||meta.nFileSizeLow>64u*1024*1024)return false;
    Hash ctx;
    if(BCryptOpenAlgorithmProvider(&ctx.algorithm,BCRYPT_SHA256_ALGORITHM,nullptr,0)<0||
       BCryptCreateHash(ctx.algorithm,&ctx.hash,nullptr,0,nullptr,0,0)<0)return false;
    std::array<unsigned char,32768> bytes;
    for(;;){
        DWORD count=0;
        if(!ReadFile(locked.value,bytes.data(),static_cast<DWORD>(bytes.size()),&count,nullptr))return false;
        if(!count)break;
        if(BCryptHashData(ctx.hash,bytes.data(),count,0)<0)return false;
    }
    std::array<unsigned char,32> sum{};
    if(BCryptFinishHash(ctx.hash,sum.data(),static_cast<ULONG>(sum.size()),0)<0)return false;
    constexpr char hex[]="0123456789ABCDEF";
    const auto upper=[](char c){return c>='a'&&c<='f'?static_cast<char>(c-'a'+'A'):c;};
    if(std::char_traits<char>::length(expected)!=64)return false;
    for(std::size_t i=0;i<sum.size();++i)
        if(hex[sum[i]>>4]!=upper(expected[2*i])||hex[sum[i]&15]!=upper(expected[2*i+1]))return false;
    return true;
}

bool Absent(const fs::path& file){
    if(GetFileAttributesW(file.c_str())!=INVALID_FILE_ATTRIBUTES)return false;
    const DWORD code=GetLastError();
    return code==ERROR_FILE_NOT_FOUND||code==ERROR_PATH_NOT_FOUND;
}
bool StartupConflict(){
    // v1.8.1 clears a shared Run value and legacy Startup VBS on initialization
    // even with its default autoStart:false. Refuse launch if either exists.
    DWORD bytes=0;
    const auto status=RegGetValueW(HKEY_CURRENT_USER,
        L"Software\\Microsoft\\Windows\\CurrentVersion\\Run",L"WindSend-S-Rust",
        RRF_RT_ANY|RRF_NOEXPAND,nullptr,nullptr,&bytes);
    if(status!=ERROR_FILE_NOT_FOUND&&status!=ERROR_PATH_NOT_FOUND)return true;
    constexpr wchar_t script[]=L"WindSend-S-Rust_start.vbs";
    for(const auto* id:{&FOLDERID_Profile,&FOLDERID_Startup}){
        PWSTR raw=nullptr;
        const HRESULT hr=SHGetKnownFolderPath(*id,KF_FLAG_DONT_VERIFY,nullptr,&raw);
        const fs::path dir=raw?raw:L"";
        CoTaskMemFree(raw);
        if(FAILED(hr)||dir.empty()||!dir.is_absolute())return true;
        const auto root=id==&FOLDERID_Profile?
            dir/L"AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup":dir;
        if(!Absent(root/script))return true;
    }
    return false;
}
bool OtherInstance(){
    Handle snapshot;
    snapshot.value=CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0);
    if(!snapshot)return true;
    PROCESSENTRY32W p{};p.dwSize=sizeof(p);
    if(!Process32FirstW(snapshot.value,&p))return true;
    do{
        if(!_wcsicmp(p.szExeFile,WindName)||!_wcsicmp(p.szExeFile,L"WindSend-S.exe"))return true;
    }while(Process32NextW(snapshot.value,&p));
    return GetLastError()!=ERROR_NO_MORE_FILES;
}

bool PortBusy(){
    // The stock Rust server binds a dual-stack [::] listener with SO_REUSEADDR.
    // Check both TCP tables without creating a socket or probing any device.
    for(const ULONG family:{AF_INET,AF_INET6}){
        ULONG size=0;
        std::vector<DWORD> buf;
        for(int i=0;i<3;++i){
            const DWORD err=GetExtendedTcpTable(buf.empty()?nullptr:buf.data(),&size,FALSE,
                                                  family,TCP_TABLE_OWNER_PID_LISTENER,0);
            if(err==ERROR_INSUFFICIENT_BUFFER&&size&&size<=8u*1024*1024){
                buf.resize((size+sizeof(DWORD)-1)/sizeof(DWORD));continue;
            }
            if(err==ERROR_NO_DATA)break;
            if(err!=NO_ERROR||buf.empty())return true;
            const auto occupied=[](const auto* table){
                for(DWORD k=0;k<table->dwNumEntries;++k)
                    if(ntohs(static_cast<u_short>(table->table[k].dwLocalPort))==Port)return true;
                return false;
            };
            if(family==AF_INET?occupied(reinterpret_cast<const MIB_TCPTABLE_OWNER_PID*>(buf.data())):
                               occupied(reinterpret_cast<const MIB_TCP6TABLE_OWNER_PID*>(buf.data())))return true;
            break;
        }
    }
    return false;
}


bool LocalAddress(const BYTE* p,bool tailscale){
    return p[0]==10||(p[0]==172&&p[1]>=16&&p[1]<=31)||(p[0]==192&&p[1]==168)||
        (tailscale&&p[0]==100&&p[1]>=64&&p[1]<=127);
}
bool Tailscale(const wchar_t* text){
    return text&&FindStringOrdinal(FIND_FROMSTART,text,-1,L"Tailscale",-1,TRUE)>=0;
}
Json Addresses(){
    Json results=Json::array();
    ULONG size=16*1024;
    std::vector<unsigned char> buf;
    constexpr ULONG flags=GAA_FLAG_SKIP_ANYCAST|GAA_FLAG_SKIP_MULTICAST|GAA_FLAG_SKIP_DNS_SERVER;
    for(unsigned attempt=0;attempt<3;++attempt){
        if(!size||size>2u*1024*1024)break;
        buf.resize(size);
        auto* head=reinterpret_cast<IP_ADAPTER_ADDRESSES*>(buf.data());
        const auto result=GetAdaptersAddresses(AF_INET,flags,nullptr,head,&size);
        if(result==ERROR_BUFFER_OVERFLOW)continue;
        if(result!=NO_ERROR)break;
        std::set<std::string> seen;
        for(auto* a=head;a&&results.size()<128;a=a->Next){
            if(a->OperStatus!=IfOperStatusUp||a->IfType==IF_TYPE_SOFTWARE_LOOPBACK)continue;
            const bool tailscale=Tailscale(a->FriendlyName)||Tailscale(a->Description);
            std::wstring name=a->FriendlyName?a->FriendlyName:L"";
            name.erase(std::remove_if(name.begin(),name.end(),[](wchar_t c){
                return c<32||c==127||(c>=0x202a&&c<=0x202e)||(c>=0x2066&&c<=0x2069);
            }),name.end());
            if(name.size()>160)name.resize(160);
            auto label=text::Utf8(name);
            if(label.empty())label=tailscale?"Tailscale":"LAN";
            for(auto* u=a->FirstUnicastAddress;u&&results.size()<128;u=u->Next){
                const auto* sa=u->Address.lpSockaddr;
                if(!sa||sa->sa_family!=AF_INET||u->Address.iSockaddrLength<static_cast<int>(sizeof(sockaddr_in))||
                   u->DadState!=IpDadStatePreferred)continue;
                const auto& addr=reinterpret_cast<const sockaddr_in*>(sa)->sin_addr;
                if(!LocalAddress(reinterpret_cast<const BYTE*>(&addr),tailscale))continue;
                char ip[INET_ADDRSTRLEN]{};
                if(InetNtopA(AF_INET,&addr,ip,sizeof(ip))&&seen.insert(ip).second)
                    results.push_back({{"ip",ip},{"name",label}});
            }
        }
        break;
    }
    return results;
}

bool OpenApk(){
    const auto home=LinkDirectory();
    if(home.empty()||!Ordinary(home,true)||!Ordinary(home/L"Android",true))return false;
    const auto android=home/L"Android";
    SHELLEXECUTEINFOW request{};request.cbSize=sizeof(request);
    request.fMask=SEE_MASK_FLAG_NO_UI|SEE_MASK_NOASYNC;
    request.lpVerb=L"open";request.lpFile=android.c_str();request.nShow=SW_SHOWNORMAL;
    return ShellExecuteExW(&request)!=FALSE;
}
using PasteLook=platform::windows::PasteAppearance;
Json EncodeLook(const PasteLook& look){
    return Json{{"position",look.position},{"material",look.material},{"offsetX",look.offsetX},{"offsetY",look.offsetY},
        {"radius",look.radius},{"fontSize",look.fontSize},{"width",look.width},{"opacity",look.opacity},{"accent",look.accent}};
}
bool InRange(const Json& value,int minimum,int maximum){
    return value.is_number_integer()&&value>=minimum&&value<=maximum;
}
bool DecodeLook(const Json& j,PasteLook& next,bool legacy=false){
    if(!j.is_object()||(j.size()!=9&&!(legacy&&j.size()==4)))return false;
    const auto range=[&](const char* key,int low,int high){
        return j.contains(key)&&InRange(j[key],low,high);
    };
    if(!range("position",0,4)||!range("material",0,3)||!range("offsetX",-400,400)||!range("offsetY",-400,400))return false;
    PasteLook look{};
    look.position=j["position"].get<int>();look.material=j["material"].get<int>();
    look.offsetX=j["offsetX"].get<int>();look.offsetY=j["offsetY"].get<int>();
    if(j.size()==9){
        if(!range("radius",0,28)||!range("fontSize",11,18)||!range("width",260,480)||
           !range("opacity",20,100)||!range("accent",0,0xffffff))return false;
        look.radius=j["radius"].get<int>();look.fontSize=j["fontSize"].get<int>();
        look.width=j["width"].get<int>();look.opacity=j["opacity"].get<int>();look.accent=j["accent"].get<int>();
    }
    next=look;return true;
}
std::string Action(std::wstring_view raw,std::string& id,bool& flag,PasteLook& look,int& limit){
    if(raw.size()>512||raw.find(L"\"link\"")==raw.npos)return {};
    std::set<std::string> keys;
    bool valid=true;
    const auto j=Json::parse(raw.begin(),raw.end(),[&](int depth,Json::parse_event_t e,Json& v){
        if(depth>2||e==Json::parse_event_t::array_start||(depth>1&&e==Json::parse_event_t::object_start)||
           (e==Json::parse_event_t::key&&!keys.insert(v.get<std::string>()).second))valid=false;
        return valid;
    },false);
    if(!valid||!j.is_object()||(j.size()!=3&&j.size()!=4)||!j.contains("version")||!j["version"].is_number_integer()||
       j["version"]!=1||!j.contains("scope")||j["scope"]!="link"||
       !j.contains("action")||!j["action"].is_string())return {};
    const auto& action=j["action"].get_ref<const std::string&>();
    if(j.size()==4){
        if(!j.contains("value"))return {};
        if((action=="codex"||action=="pasteHistory")&&j["value"].is_boolean()){
            flag=j["value"].get<bool>();return action;
        }
        if(action=="pasteAppearance"&&DecodeLook(j["value"],look))return action;
        if(action=="pasteLimit"&&InRange(j["value"],paste::MinLimit,paste::MaxLimit)){
            limit=j["value"].get<int>();return action;
        }
        if(action=="watchProgress"&&j["value"].is_string()){
            id=j["value"].get<std::string>();
            if(id.size()==16&&id.find_first_not_of("0123456789abcdef")==id.npos)return action;
        }
        return {};
    }
    if(action=="clearPasteHistory"||action=="chooseReceiveFolder"||action=="openReceiveFolder"||action=="restartLink"||
       action=="snapshot"||action=="enable"||action=="disable"||
       action=="refresh"||action=="openApk"||action=="scanProgress"||action=="stopProgress")return action;
    return {};
}
using LinkPhone=platform::windows::LinkPhone;
constexpr std::size_t MaxLine=256*1024;
constexpr std::size_t MaxCommands=4;

bool ValidId(const std::string& id){
    return id.size()==32&&id.find_first_not_of("0123456789abcdef")==id.npos;
}
bool Phones(const std::string& raw,std::vector<LinkPhone>& rows){
    if(raw.size()>16384||raw.find('\0')!=raw.npos)return false;
    bool valid=true;
    auto j=Json::parse(raw,[&](int depth,Json::parse_event_t,Json&){if(depth>3)valid=false;return valid;},false);
    if(!valid||!j.is_object()||j.size()!=2||!j.contains("type")||j["type"]!="devices"||
       !j.contains("phones")||!j["phones"].is_array()||j["phones"].size()>2)return false;
    for(const auto& m:j["phones"]){
        if(!m.is_object()||m.size()!=3||!m.contains("id")||!m["id"].is_string()||
           !m.contains("name")||!m["name"].is_string()||!m.contains("online")||!m["online"].is_boolean())return false;
        auto id=m["id"].get<std::string>();
        auto name=text::Wide(m["name"].get<std::string>());
        if(!ValidId(id)||name.empty()||name.size()>512||(!rows.empty()&&rows.front().id==id))return false;
        for(auto& c:name)if(c<32||(c>=127&&c<=159)||(c>=0x2028&&c<=0x202e)||(c>=0x2066&&c<=0x2069))c=L' ';
        if(std::all_of(name.begin(),name.end(),[](wchar_t c){return iswspace(c)||c==0x3000||c==0xfeff||c==0xa0;}))
            name=L"Android";
        rows.push_back({std::move(id),std::move(name),m["online"].get<bool>()});
    }
    return true;
}

struct AttributeList final {
    std::vector<unsigned char> storage;
    LPPROC_THREAD_ATTRIBUTE_LIST list = nullptr;
    ~AttributeList() { if (list) DeleteProcThreadAttributeList(list); }
    bool Prepare(HANDLE& job, std::array<HANDLE,3>& allowed) {
        SIZE_T size = 0;
        InitializeProcThreadAttributeList(nullptr,2,0,&size);
        if (!size) return false;
        storage.resize(size);
        auto* p = reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(storage.data());
        if (!InitializeProcThreadAttributeList(p,2,0,&size)) return false;
        list = p;
        return UpdateProcThreadAttribute(list,0,PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                   allowed.data(),sizeof(HANDLE)*allowed.size(),nullptr,nullptr) &&
               UpdateProcThreadAttribute(list,0,PROC_THREAD_ATTRIBUTE_JOB_LIST,
                   &job,sizeof(job),nullptr,nullptr);
    }
};

bool Launch(Handle& process, Handle& job, Handle& output, Handle& input) {
    const auto directory=LinkDirectory();
    const auto exe=directory/L"LumaDrop.exe";
    Handle locked;
    if(directory.empty()||!Ordinary(directory,true)||!Ordinary(exe,false)||
       !Verified(exe,LUMA_DROP_SHA256,locked))return false;
    SECURITY_ATTRIBUTES sa{sizeof(sa),nullptr,TRUE};
    Handle toChild, fromChild, errors;
    if (!CreatePipe(&toChild.value,&input.value,&sa,0) ||
        !SetHandleInformation(input.value,HANDLE_FLAG_INHERIT,0) ||
        !CreatePipe(&output.value,&fromChild.value,&sa,0) ||
        !SetHandleInformation(output.value,HANDLE_FLAG_INHERIT,0)) return false;
    errors.value = CreateFileW(L"NUL",GENERIC_WRITE,FILE_SHARE_READ|FILE_SHARE_WRITE,
                               &sa,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
    if (!errors) return false;
    job.value = CreateJobObjectW(nullptr,nullptr);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if (!job || !SetInformationJobObject(job.value,JobObjectExtendedLimitInformation,
                                          &limits,sizeof(limits))) return false;
    std::array<HANDLE,3> allowed{toChild.value,fromChild.value,errors.value};
    AttributeList attributes;
    if (!attributes.Prepare(job.value,allowed)) return false;
    STARTUPINFOEXW startup{};
    startup.StartupInfo.cb = sizeof(startup);
    startup.StartupInfo.dwFlags = STARTF_USESHOWWINDOW|STARTF_USESTDHANDLES;
    startup.StartupInfo.wShowWindow = SW_HIDE;
    startup.StartupInfo.hStdInput = toChild.value;
    startup.StartupInfo.hStdOutput = fromChild.value;
    startup.StartupInfo.hStdError = errors.value;
    startup.lpAttributeList = attributes.list;
    std::wstring command = L"\"" + exe.wstring() + L"\" --stdio";
    PROCESS_INFORMATION created{};
    if (!CreateProcessW(exe.c_str(),command.data(),nullptr,nullptr,TRUE,
                        CREATE_NO_WINDOW|EXTENDED_STARTUPINFO_PRESENT,nullptr,directory.c_str(),
                        &startup.StartupInfo,&created)) return false;
    process.value = created.hProcess;
    CloseHandle(created.hThread);
    return true;
}
// Bounded outbound control queue and one replaceable state. Idle readers
// block in the kernel. Neither direction streams the file or clipboard data.
struct Channel final {
    explicit Channel(std::function<void()> callback): wake(std::move(callback)) {}
    ~Channel(){Stop();}
    Channel(const Channel&)=delete;
    Channel& operator=(const Channel&)=delete;
    std::function<void()> wake;
    Handle job, process, output, input;
    std::mutex mutex;
    std::condition_variable changed;
    std::deque<std::string> commands;
    std::thread reader,writer;
    std::vector<LinkPhone> latest;
    bool dirty=false,waiting=false;
    bool stopping=false, failed=false, first=false;

    bool Start(){
        if(!Launch(process,job,output,input))return false;
        reader=std::thread([this]{
            try{Read();}catch(...){}
            Fail();
        });
        writer=std::thread([this]{
            try{Write();}catch(...){Fail();}
            input.Reset(); // EOF is also a shutdown request.
        });
        return true;
    }
    void Fail() noexcept {
        {
            std::lock_guard lock(mutex);
            if(stopping||failed)return;
            failed=true;
        }
        changed.notify_all();
        try{wake();}catch(...){}
    }
    void Stop() noexcept {
        {
            std::lock_guard lock(mutex);
            if(stopping)return;
            stopping=true;commands.clear();
        }
        changed.notify_all();
        if(!writer.joinable())input.Reset();
        if(process) {
            // A picker or a stalled transport cannot block shutdown forever.
            // The job owns only the companion created by this instance.
            const auto ended=WaitForSingleObject(process.value,650);
            job.Reset();
            if(ended!=WAIT_OBJECT_0) {
                if(reader.joinable())CancelSynchronousIo(reader.native_handle());
                if(writer.joinable())CancelSynchronousIo(writer.native_handle());
                WaitForSingleObject(process.value,250);
            }
        }
        if(writer.joinable())writer.join();
        if(reader.joinable())reader.join();
        output.Reset();process.Reset();
    }
    bool Enqueue(std::string value) {
        std::lock_guard lock(mutex);
        if(stopping||failed||commands.size()>=MaxCommands||value.size()>MaxLine)return false;
        commands.push_back(std::move(value));
        changed.notify_one();
        return true;
    }
    void Write() {
        const auto timeout=std::chrono::steady_clock::now()+std::chrono::seconds(45);
        for(;;) {
            std::string line;
            bool last=false;
            {
                std::unique_lock lock(mutex);
                const auto work=[this]{return stopping||failed||!commands.empty();};
                if(!first) {
                    if(!changed.wait_until(lock,timeout,[&]{return first||work();})){
                        lock.unlock();Fail();return;
                    }
                }
                changed.wait(lock,work);
                if(failed)return;
                last=stopping;
                if(last)line=R"({"action":"stop"})";
                else{line=std::move(commands.front());commands.pop_front();}
            }
            line.push_back('\n');
            for(std::size_t offset=0;offset<line.size();){
                DWORD sent=0;
                if(!WriteFile(input.value,line.data()+offset,static_cast<DWORD>(line.size()-offset),&sent,nullptr)||!sent){
                    Fail();return;
                }
                offset+=sent;
            }
            if(last)return;
        }
    }
    void Read() {
        std::array<char,4096> bytes{};
        std::string line;
        line.reserve(1024);
        for(;;){
            DWORD count=0;
            if(!ReadFile(output.value,bytes.data(),static_cast<DWORD>(bytes.size()),&count,nullptr)||!count)return;
            for(DWORD i=0;i<count;++i){
                if(bytes[i]!='\n'){
                    if(line.size()>=16384)return;
                    line.push_back(bytes[i]);continue;
                }
                if(!line.empty()&&line.back()=='\r')line.pop_back();
                if(line.compare(0,3,"\xef\xbb\xbf")==0)line.erase(0,3);
                std::vector<LinkPhone> value;
                const bool paused=line==R"({"type":"waiting"})";
                if(!paused&&!Phones(line,value))return;
                line.clear();
                bool notify=false;
                {
                    std::lock_guard lock(mutex);
                    if(stopping||failed)return;
                    notify=!dirty;dirty=true;
                    waiting=paused;latest=std::move(value);
                    first=true;
                }
                changed.notify_one();
                if(notify)wake();
            }
        }
    }
};
} // namespace


struct LinkSession::Impl final {
    explicit Impl(std::function<void()> callback,bool check):wake(std::move(callback)),verification(check),progress(wake){
        paste.SetChanged([this]{
            if(!countChanged.exchange(true)&&wake)wake();
        });
    }
    ~Impl(){Stop();}
    std::function<void()> wake;
    const bool verification;
    LinkProgress progress;
    bool codex=false;
    bool closed=false;
    Handle process,job,primary;
    HANDLE waiter=nullptr;
    Json addresses=Json::array();
    const char* error="";
    std::unique_ptr<Channel> drop;
    std::vector<LinkPhone> phones;
    std::string settingsFile;
    std::wstring folder,pendingFolder;
    std::atomic<bool> countChanged{false};
    int pasteLimit=lume::paste::DefaultLimit;
    platform::windows::PasteHistory paste;
    PasteLook look{};
    bool channelReady=false,waiting=false,firstConfig=false,picking=false;
    // Persist preferences only. Never send
    // transfer credentials, device identifiers or clipboard text to WebView.
    bool SaveOptions(bool enabled,const std::wstring& pending)const{
        if(settingsFile.empty())return false;
        const auto path=fs::u8path(settingsFile);
        const auto temp=fs::u8path(settingsFile+".new");
        if((!Absent(path)&&!Ordinary(path,false))||(!Absent(temp)&&!Ordinary(temp,false)))return false;
        platform::windows::LocalSettingsFileStore files;
        const auto value=Json{{"version",1},{"pasteHistory",enabled},{"pasteLimit",pasteLimit},{"pendingFolder",text::Utf8(pending)},{"pasteAppearance",EncodeLook(look)}}.dump();
        if(files.Write(temp.u8string(),value)&&files.Rename(temp.u8string(),settingsFile))return true;
        files.Remove(temp.u8string());return false;
    }
    void Restore(const std::string& path){
        if(verification||closed||path.empty()||!settingsFile.empty())return;
        settingsFile=path;
        platform::windows::LocalSettingsFileStore files;
        std::string data;
        if(!Ordinary(fs::u8path(path),false)||!files.ReadBounded(path,160*1024,data))return;
        const auto j=Json::parse(data,nullptr,false);
        const auto fields=3u+(j.contains("pasteAppearance")?1u:0u)+(j.contains("pasteLimit")?1u:0u);
        if(!j.is_object()||j.size()!=fields||!j.contains("version")||j["version"]!=1||
            !j.contains("pasteHistory")||!j["pasteHistory"].is_boolean()||
            !j.contains("pendingFolder")||!j["pendingFolder"].is_string())return;
        if(j.contains("pasteAppearance")&&DecodeLook(j["pasteAppearance"],look,true))paste.Configure(look);
        if(j.contains("pasteLimit")&&InRange(j["pasteLimit"],lume::paste::MinLimit,lume::paste::MaxLimit)){
            pasteLimit=j["pasteLimit"].get<int>();
        }
        paste.SetLimit(pasteLimit);
        auto next=text::Wide(j["pendingFolder"].get<std::string>());
        if(next.size()<=32767&&std::none_of(next.begin(),next.end(),[](wchar_t c){return c<32||c==127;}))
            pendingFolder=std::move(next);
        if(j["pasteHistory"].get<bool>()&&!paste.Enable())error="pasteUnavailable";
    }
    bool SetPaste(bool enable){
        if(verification)return false;
        if(enable==paste.Enabled())return SaveOptions(enable,pendingFolder);
        if(enable&&!paste.Enable())return false;
        if(!SaveOptions(enable,pendingFolder)){
            if(enable)paste.Disable();
            return false;
        }
        if(!enable)paste.Disable();
        return true;
    }
    bool SetPending(const std::wstring& next){
        if(pendingFolder==next)return true;
        if(!SaveOptions(paste.Enabled(),next))return false;
        pendingFolder=next;return true;
    }
    bool CommitFolder(){
        if(pendingFolder.empty())return true;
        const auto dir=LinkDirectory();
        if(dir.empty()||!Ordinary(dir,true)||!link_receive::Valid(pendingFolder))return false;
        if(Absent(dir/L"config.yaml"))return true; // Rust creates its own config and credentials.
        if(Active()||OtherInstance())return false;
        if(!link_receive::Set(dir,pendingFolder))return false;
        folder=link_receive::Read(dir);
        return folder==pendingFolder&&SetPending({});
    }
    void ChooseFolder(HWND parent){
        if(verification||picking||settingsFile.empty()){error="receiveConfig";return;}
        picking=true;
        const auto pick=link_receive::Pick(parent,pendingFolder.empty()?folder:pendingFolder);
        picking=false;
        if(!pick||closed)return;
        if(!link_receive::Valid(*pick)){error="receiveConfig";return;}
        const auto current=link_receive::Read(LinkDirectory());
        const auto previous=pendingFolder;
        if(!SetPending(*pick==current?std::wstring{}:*pick)){error="receiveConfig";return;}
        folder=current;
        firstConfig=false;
        if(!Active()&&!CommitFolder()){
            SetPending(previous);
            error="receiveConfig";return;
        }
        error="";
    }
    void Begin(bool resumeCodex=false){
        if(Active())return;
        try{
            const bool folderError=!verification&&!CommitFolder();
            firstConfig=!folderError&&!pendingFolder.empty()&&Absent(LinkDirectory()/L"config.yaml");
            error=Start();
            if(!*error&&folderError)error="receiveConfig";
        }catch(...){error="start";}
        if(*error&&std::string_view(error)!="receiveConfig"){Stop();return;}
        if(!Active())return;
        StartDrop();
        addresses=Addresses();
        if(resumeCodex&&drop)codex=drop->Enqueue(Json{{"action","codex"},{"enabled",true}}.dump());
        folder=link_receive::Read(LinkDirectory());
    }

    static VOID CALLBACK Finished(PVOID context,BOOLEAN) noexcept {
        const auto* self=static_cast<const Impl*>(context);
        try{if(self->wake)self->wake();}catch(...){}
    }
    bool Active()const{
        return process&&WaitForSingleObject(process.value,0)==WAIT_TIMEOUT;
    }
    void Stop(){
        progress.Stop();codex=false;
        if(waiter)UnregisterWaitEx(std::exchange(waiter,nullptr),INVALID_HANDLE_VALUE);
        drop.reset();phones.clear();channelReady=waiting=firstConfig=false;
        if(Active()){
            // Ask the tray event loop to finish before retiring the private job.
            if(primary&&WaitForSingleObject(primary.value,0)==WAIT_TIMEOUT){
                const auto thread=GetThreadId(primary.value);
                if(thread&&PostThreadMessageW(thread,WM_QUIT,0,0))
                    WaitForSingleObject(process.value,450);
            }
        }
        job.Reset();
        if(Active())WaitForSingleObject(process.value,350);
        process.Reset();primary.Reset();
    }
    bool Reap(){
        if(!process||Active())return false;
        DWORD code=1;
        GetExitCodeProcess(process.value,&code);
        Stop();
        error=code==0?"":"stopped";
        return true;
    }
    const char* Start(){
        if(Active())return "";
        if(verification)return "start";
        const auto directory=LinkDirectory();
        const auto exe=directory/WindName,icon=directory/L"icon-192.png";
        if(directory.empty()||!Ordinary(directory,true)||!Ordinary(exe,false)||!Ordinary(icon,false))return "missing";
        // WindSend sets cwd to its own directory. Leave existing settings
        // alone and reject redirected directories for mutable state.
        for(const auto* name:{L"config.yaml",L"tls",L"logs"}){
            const auto file=directory/name;
            if(!Absent(file)&&!Ordinary(file,name[0]!=L'c'))return "integrity";
        }
        if(OtherInstance()||StartupConflict())return "running";
        if(PortBusy())return "busy";
        Handle image,artwork;
        if(!Verified(exe,ExecutableDigest,image)||!Verified(icon,IconDigest,artwork))return "integrity";

        // Attach only WindSend to a fresh, unnamed job at process creation.
        // Explorer or browser windows opened from the tray must outlive us.
        job.value=CreateJobObjectW(nullptr,nullptr);
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
        limits.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE|JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
        if(!job||!SetInformationJobObject(job.value,JobObjectExtendedLimitInformation,&limits,sizeof(limits)))return "start";
        SIZE_T size=0;
        InitializeProcThreadAttributeList(nullptr,1,0,&size);
        if(!size)return "start";
        std::vector<unsigned char> storage(size);
        auto* attr=reinterpret_cast<LPPROC_THREAD_ATTRIBUTE_LIST>(storage.data());
        if(!InitializeProcThreadAttributeList(attr,1,0,&size))return "start";
        struct Attributes {
            LPPROC_THREAD_ATTRIBUTE_LIST list;
            ~Attributes(){DeleteProcThreadAttributeList(list);}
        } attrs{attr};
        if(!UpdateProcThreadAttribute(attr,0,PROC_THREAD_ATTRIBUTE_JOB_LIST,&job.value,sizeof(HANDLE),nullptr,nullptr))return "start";
        STARTUPINFOEXW si{};si.StartupInfo.cb=sizeof(si);si.lpAttributeList=attr;
        std::wstring command=L"\""+exe.wstring()+L"\"";
        PROCESS_INFORMATION child{};
        if(!CreateProcessW(exe.c_str(),command.data(),nullptr,nullptr,FALSE,
            EXTENDED_STARTUPINFO_PRESENT|CREATE_NO_WINDOW,nullptr,directory.c_str(),&si.StartupInfo,&child))return "start";
        process.value=child.hProcess;primary.value=child.hThread;
        if(!RegisterWaitForSingleObject(&waiter,process.value,Finished,this,INFINITE,
                                         WT_EXECUTEONLYONCE|WT_EXECUTEINWAITTHREAD))return "start";
        return Active()?"":"start";
    }
    void StartDrop(){
        if(!Active()||drop)return;
        try{
            auto channel=std::make_unique<Channel>(wake);
            if(channel->Start()){drop=std::move(channel);channelReady=waiting=false;}
        }catch(...){/* The independent WindSend tray still works. */}
    }
    std::wstring State()const {
        const auto& view=progress.View();
        auto rows=Json::array();
        for(const auto& row:view.items)
            rows.push_back({{"id",row.id},{"name",row.name},{"percent",row.percent}});
        const bool active=Active();
        auto peers=Json::array();
        if(active)for(const auto& phone:phones)
            peers.push_back({{"name",text::Utf8(phone.name)},{"online",channelReady&&phone.online}});
        auto path=text::Utf8(pendingFolder.empty()?folder:pendingFolder);
        const char* channel=!active?"off":!drop||waiting?"unavailable":channelReady?"ready":"starting";
        return text::Wide(Json{{"version",1},{"type","link-state"},{"enabled",active},
            {"receiveFolder",path},{"receivePending",!pendingFolder.empty()},
            {"phones",std::move(peers)},{"channel",channel},{"pasteHistory",paste.Enabled()},{"pasteAppearance",EncodeLook(look)},
            {"pasteLimit",pasteLimit},{"pasteCount",paste.Count()},
            {"codex",codex},{"progress",std::move(rows)},{"watching",view.watching},{"progressStatus",view.status},
            {"error",error},{"addresses",addresses},{"port",Port}}.dump());
    }
    std::optional<std::wstring> Receive(std::wstring_view raw,HWND parent) {
        if(closed)return {};
        std::string id;
        bool flag=false;
        PasteLook selected{};
        int limit=pasteLimit;
        const auto action=Action(raw,id,flag,selected,limit);
        if(action.empty())return {};
        Reap();
        if(action=="disable"){Stop();addresses.clear();error="";}
        else if(action=="pasteHistory"){error=SetPaste(flag)?"":"pasteUnavailable";}
        else if(action=="clearPasteHistory"){
            paste.Clear();error="";
        }
        else if(action=="pasteLimit"){
            // Save before trimming: a failed preference write must not discard clips.
            const auto before=pasteLimit;pasteLimit=limit;
            if(!verification&&SaveOptions(paste.Enabled(),pendingFolder)){
                paste.SetLimit(pasteLimit);error="";
            }else{pasteLimit=before;error="pasteSettings";}
        }
        else if(action=="pasteAppearance"){
            auto prior=look;look=selected;
            if(!verification&&SaveOptions(paste.Enabled(),pendingFolder)){paste.Configure(look);error="";}
            else {look=prior;error="pasteSettings";}
        }
        else if(action=="chooseReceiveFolder"){ChooseFolder(parent);}
        else if(action=="openReceiveFolder"){
            error=!verification&&link_receive::Open(pendingFolder.empty()?folder:pendingFolder)?"":"receiveConfig";
        }else if(action=="restartLink"){
            if(!verification&&Active()&&!pendingFolder.empty()){
                if(link_receive::Valid(pendingFolder)){
                    const bool resume=codex;Stop();Begin(resume);
                }else error="receiveConfig";
            }
        }else if(action=="enable"){
            if(!Active())Begin();
            else {StartDrop();addresses=Addresses();}
        }else if(action=="openApk"){
            error=!verification&&OpenApk()?"":"folder";
        }else if(action=="stopProgress"){
            progress.Stop();
        }else if(action=="scanProgress"||action=="watchProgress"||action=="codex"){
            if(verification||!Active()||!drop)error="start";
            else if(action=="codex"){
                if(drop->Enqueue(Json{{"action","codex"},{"enabled",flag}}.dump())){
                    codex=flag;error="";
                }else error="busy";
            }else{
                error="";
                if(action=="scanProgress")progress.Scan();
                else progress.Watch(id);
            }
        }else if(!verification&&(action=="refresh"||action=="snapshot")){
            if(action=="refresh")StartDrop();
            folder=link_receive::Read(LinkDirectory());
            addresses=Addresses();
            error="";
        }
        return State();
    }
    bool Drain(){
        if(Reap())return true;
        if(!drop)return false;
        bool failed=false;
        {
            std::lock_guard lock(drop->mutex);
            failed=drop->failed;
            if(!failed){
                if(!drop->dirty)return false;
                waiting=drop->waiting;channelReady=!waiting;
                if(waiting){for(auto& phone:phones)phone.online=false;}
                else phones=std::move(drop->latest);
                drop->dirty=false;
            }
        }
        if(failed){
            drop.reset();channelReady=waiting=false;
            for(auto& phone:phones)phone.online=false;
            progress.Stop();codex=false;
            return true;
        }
        if(channelReady){
            folder=link_receive::Read(LinkDirectory());
            if(firstConfig){
                // No peer has used this freshly created configuration yet.
                firstConfig=false;
                if(!pendingFolder.empty()&&phones.empty()){
                    const bool resume=codex;Stop();Begin(resume);
                }
            }
        }
        return true;
    }
};


LinkSession::LinkSession(std::function<void()> wake,bool verification)
    :impl_(std::make_unique<Impl>(std::move(wake),verification)){}
LinkSession::~LinkSession()=default;
void LinkSession::Restore(const std::string& path){impl_->Restore(path);}
bool LinkSession::PasteEnabled()const{return impl_->paste.Enabled();}
std::optional<int> LinkSession::TakePasteCount(){
    if(impl_->closed||!impl_->countChanged.exchange(false))return {};
    return impl_->paste.Count();
}
bool LinkSession::Enabled()const{return static_cast<bool>(impl_->process);}
bool LinkSession::DropReady()const{return impl_->Active()&&impl_->drop;}
bool LinkSession::Notify(const std::string& kind,const std::string& app){
    if(!DropReady()||!LinkProgramName(app))return false;
    if(kind!="progress"&&!(impl_->codex&&(kind=="done"||kind=="choice")))return false;
    // LumaDrop accepts a short display stem (letters, digits, spaces, -_+).
    // Keep the actual .exe name for the desktop chooser only.
    auto name=text::Wide(app);
    if(name.size()>4&&!_wcsicmp(name.c_str()+name.size()-4,L".exe"))name.resize(name.size()-4);
    for(auto& c:name)if(c==L'.'||c==L'('||c==L')')c=L' ';
    if(name.size()>32)name.resize(32);
    const auto start=name.find_first_not_of(L' ');
    if(start==name.npos)return false;
    name=name.substr(start,name.find_last_not_of(L' ')-start+1);
    return impl_->drop->Enqueue(Json{{"action","notify"},{"kind",kind},{"app",text::Utf8(name)}}.dump());
}
std::vector<LinkPhone> LinkSession::Devices()const{return impl_->phones;}
bool LinkSession::Send(const std::string& id,const std::vector<std::wstring>& paths){
    if(!DropReady()||!ValidId(id)||paths.empty()||paths.size()>32||
       std::none_of(impl_->phones.begin(),impl_->phones.end(),[&](const auto& p){return p.id==id&&p.online;}))return false;
    Json files=Json::array();
    std::size_t bytes=0;
    for(const auto& path:paths){
        if(path.size()<4||path.size()>32767||path.find(L'\0')!=path.npos||
           path[1]!=L':'||path[2]!=L'\\'||path.find(L':',2)!=path.npos||
           !((path[0]>=L'A'&&path[0]<=L'Z')||(path[0]>=L'a'&&path[0]<=L'z'))||
           !fs::path(path).is_absolute()||!Ordinary(path,false))return false;
        auto utf=text::Utf8(path);
        bytes+=utf.size();if(utf.empty()||bytes>MaxLine)return false;
        files.push_back(std::move(utf));
    }
    auto line=Json{{"action","send"},{"id",id},{"paths",std::move(files)}}.dump();
    return line.size()<MaxLine&&impl_->drop->Enqueue(std::move(line));
}
std::wstring LinkSession::State()const{return impl_->State();}
std::optional<std::wstring> LinkSession::HandleMessage(std::wstring_view raw,HWND parent){return impl_->Receive(raw,parent);}
std::optional<std::wstring> LinkSession::Drain(){
    bool updated=impl_->Drain();
    std::string app;
    if(impl_->progress.Drain(app)){
        updated=true;
        if(!app.empty()&&!Notify("progress",app))impl_->error="busy";
    }
    return updated?std::optional<std::wstring>(impl_->State()):std::nullopt;
}
void LinkSession::Shutdown(){
    impl_->closed=true;impl_->paste.Disable();impl_->Stop();impl_->addresses.clear();
}
} // namespace lume::shell

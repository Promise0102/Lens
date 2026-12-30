#include "apps/shell/link_session.h"
#include "apps/shell/link_progress.h"
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include "apps/shell/drop_hash.h"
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
std::string Action(std::wstring_view raw,std::string& id,bool& flag){
    if(raw.size()>256||raw.find(L"\"link\"")==raw.npos)return {};
    std::set<std::string> keys;
    bool valid=true;
    const auto j=Json::parse(raw.begin(),raw.end(),[&](int depth,Json::parse_event_t e,Json& v){
        if(depth>1||e==Json::parse_event_t::array_start||(depth&&e==Json::parse_event_t::object_start)||
           (e==Json::parse_event_t::key&&!keys.insert(v.get<std::string>()).second))valid=false;
        return valid;
    },false);
    if(!valid||!j.is_object()||(j.size()!=3&&j.size()!=4)||!j.contains("version")||!j["version"].is_number_integer()||
       j["version"]!=1||!j.contains("scope")||j["scope"]!="link"||
       !j.contains("action")||!j["action"].is_string())return {};
    const auto& action=j["action"].get_ref<const std::string&>();
    if(j.size()==4){
        if(!j.contains("value"))return {};
        if(action=="codex"&&j["value"].is_boolean()){
            flag=j["value"].get<bool>();return action;
        }
        if(action=="watchProgress"&&j["value"].is_string()){
            id=j["value"].get<std::string>();
            if(id.size()==16&&id.find_first_not_of("0123456789abcdef")==id.npos)return action;
        }
        return {};
    }
    if(action=="snapshot"||action=="enable"||action=="disable"||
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
    bool dirty=false;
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
                if(!Phones(line,value))return;
                line.clear();
                bool notify=false;
                {
                    std::lock_guard lock(mutex);
                    if(stopping||failed)return;
                    notify=!dirty;dirty=true;
                    latest=std::move(value);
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
    explicit Impl(std::function<void()> callback,bool check):wake(std::move(callback)),verification(check),progress(wake){}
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
        drop.reset();phones.clear();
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
            if(channel->Start())drop=std::move(channel);
        }catch(...){/* The independent WindSend tray still works. */}
    }
    std::wstring State()const {
        const auto& view=progress.View();
        auto rows=Json::array();
        for(const auto& row:view.items)
            rows.push_back({{"id",row.id},{"name",row.name},{"percent",row.percent}});
        return text::Wide(Json{{"version",1},{"type","link-state"},{"enabled",Active()},
            {"codex",codex},{"progress",std::move(rows)},{"watching",view.watching},{"progressStatus",view.status},
            {"error",error},{"addresses",addresses},{"port",Port}}.dump());
    }
    std::optional<std::wstring> Receive(std::wstring_view raw) {
        if(closed)return {};
        std::string id;
        bool flag=false;
        const auto action=Action(raw,id,flag);
        if(action.empty())return {};
        Reap();
        if(action=="disable"){Stop();addresses.clear();error="";}
        else if(action=="enable"){
            try{error=Start();}catch(...){error="start";}
            if(*error)Stop();
            if(Active()){StartDrop();addresses=Addresses();}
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
        }else if(!verification&&(action=="refresh"||Active())){
            if(action=="refresh")StartDrop();
            addresses=Addresses();
            error="";
        }
        return State();
    }
    bool Drain(){
        if(Reap())return true;
        if(!drop)return false;
        {
            std::lock_guard lock(drop->mutex);
            if(!drop->failed){
                if(!drop->dirty)return false;
                phones=std::move(drop->latest);
                drop->dirty=false;
                return true;
            }
        }
        drop.reset();phones.clear();progress.Stop();codex=false;
        return true;
    }
};


LinkSession::LinkSession(std::function<void()> wake,bool verification)
    :impl_(std::make_unique<Impl>(std::move(wake),verification)){}
LinkSession::~LinkSession()=default;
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
std::optional<std::wstring> LinkSession::HandleMessage(std::wstring_view raw){return impl_->Receive(raw);}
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
    impl_->closed=true;impl_->Stop();impl_->addresses.clear();
}
} // namespace lume::shell

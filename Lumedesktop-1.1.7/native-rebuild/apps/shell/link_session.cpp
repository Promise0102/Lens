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
#include <bcrypt.h>
#include <iphlpapi.h>
#include <shlobj.h>
#include <shellapi.h>
#include <tlhelp32.h>
#include "platform/windows/text_util.h"
#include "apps/shell/link_ffi.h"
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
using AddressList=std::vector<std::pair<std::string,std::string>>;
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
                    if(ntohs(static_cast<u_short>(table->table[k].dwLocalPort))==link::lens_link_port)return true;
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
    return link::lens_link_local_address(p[0],p[1],tailscale);
}
bool Tailscale(const wchar_t* text){
    return text&&FindStringOrdinal(FIND_FROMSTART,text,-1,L"Tailscale",-1,TRUE)>=0;
}
AddressList Addresses(){
    AddressList results;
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
            const std::wstring_view name=a->FriendlyName?a->FriendlyName:L"";
            std::string label;
            if(!link::lens_link_interface({name.data(),name.size()},tailscale,link::Output(label)))continue;
            for(auto* u=a->FirstUnicastAddress;u&&results.size()<128;u=u->Next){
                const auto* sa=u->Address.lpSockaddr;
                if(!sa||sa->sa_family!=AF_INET||u->Address.iSockaddrLength<static_cast<int>(sizeof(sockaddr_in))||
                   u->DadState!=IpDadStatePreferred)continue;
                const auto& addr=reinterpret_cast<const sockaddr_in*>(sa)->sin_addr;
                if(!LocalAddress(reinterpret_cast<const BYTE*>(&addr),tailscale))continue;
                char ip[INET_ADDRSTRLEN]{};
                if(InetNtopA(AF_INET,&addr,ip,sizeof(ip))&&seen.insert(ip).second)
                    results.emplace_back(ip,label);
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
using LinkPhone=platform::windows::LinkPhone;
using DeviceFrame=std::unique_ptr<link::Frame,decltype(&link::lens_link_frame_free)>;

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
// Rust owns framing, queue limits and wakeups. Both synchronous pipe
// threads finish before this host releases the channel.
struct Channel final {
    explicit Channel(std::function<void()> callback): wake(std::move(callback)) {}
    ~Channel(){Stop();}
    Channel(const Channel&)=delete;
    Channel& operator=(const Channel&)=delete;
    std::function<void()> wake;
    Handle job, process, output, input;
    std::unique_ptr<link::Channel,decltype(&link::lens_link_channel_free)>
        queue{link::lens_link_channel_new(),link::lens_link_channel_free};
    std::thread reader,writer;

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
        if(link::lens_link_channel_fail(queue.get()))try{wake();}catch(...){}
    }
    void Stop() noexcept {
        if(!link::lens_link_channel_stop(queue.get()))return;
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
    void Write() {
        const auto send=[](void* pipe,link::Text line) noexcept {
            for(std::size_t offset=0;offset<line.len;){
                DWORD sent=0;
                if(!WriteFile(pipe,line.ptr+offset,static_cast<DWORD>(line.len-offset),&sent,nullptr)||!sent)return false;
                offset+=sent;
            }
            return true;
        };
        if(!link::lens_link_channel_write(queue.get(),input.value,send))Fail();
    }
    void Read() {
        std::array<unsigned char,4096> bytes{};
        for(;;){
            DWORD count=0;
            if(!ReadFile(output.value,bytes.data(),static_cast<DWORD>(bytes.size()),&count,nullptr)||!count)return;
            switch(link::lens_link_channel_read(queue.get(),bytes.data(),count)){
            case link::Read::End:return;
            case link::Read::Notify:wake();break;
            case link::Read::Buffered:break;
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
    bool closed=false;
    Handle process,job,primary;
    HANDLE waiter=nullptr;
    AddressList addresses;
    std::unique_ptr<Channel> drop;
    std::string settingsFile,reply;
    std::unique_ptr<link::Session,decltype(&link::lens_link_free)>
        session{link::lens_link_new(verification),link::lens_link_free};
    const link::Host host{this,Invoke,Query};
    bool picking=false;
    std::atomic<bool> countChanged{false};
    platform::windows::PasteHistory paste;
    bool Save(const std::string& value)const{
        if(verification||settingsFile.empty())return false;
        const auto path=fs::u8path(settingsFile);
        const auto temp=fs::u8path(settingsFile+".new");
        if((!Absent(path)&&!Ordinary(path,false))||(!Absent(temp)&&!Ordinary(temp,false)))return false;
        platform::windows::LocalSettingsFileStore files;
        if(files.Write(temp.u8string(),value)&&files.Rename(temp.u8string(),settingsFile))return true;
        files.Remove(temp.u8string());return false;
    }
    void Restore(const std::string& path){
        if(verification||closed||path.empty()||!settingsFile.empty())return;
        settingsFile=path;
        platform::windows::LocalSettingsFileStore files;
        std::string data;
        if(Ordinary(fs::u8path(path),false)&&files.ReadBounded(path,160*1024,data))
            link::lens_link_restore(session.get(),&host,link::Text(data));
    }
    static VOID CALLBACK Finished(PVOID context,BOOLEAN) noexcept {
        const auto* self=static_cast<const Impl*>(context);
        try{if(self->wake)self->wake();}catch(...){}
    }
    bool Active()const{
        return process&&WaitForSingleObject(process.value,0)==WAIT_TIMEOUT;
    }
    void Stop(){
        progress.Stop();
        if(waiter)UnregisterWaitEx(std::exchange(waiter,nullptr),INVALID_HANDLE_VALUE);
        drop.reset();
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
    int ExitStatus()const{
        if(!process||Active())return -1;
        DWORD code=1;
        GetExitCodeProcess(process.value,&code);
        return code==0?0:1;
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
    // Return data until the next callback. Modal shell calls run separately
    // below so no mutable Rust session is borrowed while pumping UI messages.
    static link::Text Query(void* ctx,link::Query what)noexcept{
        auto& self=*static_cast<Impl*>(ctx);
        try{
            if(what==link::Query::Start)return link::Text(self.Start());
            self.reply=text::Utf8(link_receive::Read(LinkDirectory()));
            return link::Text(self.reply);
        }catch(...){return link::Text(what==link::Query::Start?"start":"");}
    }
    static int Invoke(void* ctx,link::Op op,link::Text value,int number,const link::Look* look)noexcept{
        auto& self=*static_cast<Impl*>(ctx);
        using Op=link::Op;
        try{
            switch(op){
            case Op::Active:return self.Active();
            case Op::HasDrop:return self.drop!=nullptr;
            case Op::ExitStatus:return self.ExitStatus();
            case Op::Stop:self.Stop();break;
            case Op::StartDrop:self.StartDrop();break;
            case Op::DropFailed:self.drop.reset();self.progress.Stop();break;
            case Op::RefreshAddresses:self.addresses=Addresses();break;
            case Op::ClearAddresses:self.addresses.clear();break;
            case Op::Enqueue:return self.drop&&link::lens_link_channel_send(self.drop->queue.get(),value);
            case Op::Ordinary:{
                const auto path=fs::path(text::Wide(value.Copy()));
                return path.is_absolute()&&Ordinary(path,false);
            }
            case Op::Save:return self.Save(value.Copy());
            case Op::PasteEnabled:return self.paste.Enabled();
            case Op::PasteEnable:return self.paste.Enable();
            case Op::PasteDisable:self.paste.Disable();break;
            case Op::PasteClear:self.paste.Clear();break;
            case Op::PasteCount:return self.paste.Count();
            case Op::Limit:self.paste.SetLimit(number);break;
            case Op::Configure:
                self.paste.Configure(PasteLook{look->position,look->material,look->offsetX,look->offsetY,
                    look->radius,look->fontSize,look->width,look->opacity,look->accent});
                break;
            case Op::Scan:self.progress.Scan();break;
            case Op::Watch:self.progress.Watch(value.Copy());break;
            case Op::ProgressStop:self.progress.Stop();break;
            case Op::OrdinaryDirectory:return Ordinary(LinkDirectory(),true);
            case Op::MissingConfig:return Absent(LinkDirectory()/L"config.yaml");
            case Op::OtherInstance:return OtherInstance();
            case Op::ValidFolder:return link_receive::Valid(text::Wide(value.Copy()));
            case Op::SetFolder:return link_receive::Set(LinkDirectory(),text::Wide(value.Copy()));
            }
            return 1;
        }catch(...){return op==Op::OtherInstance?1:0;}
    }
    std::wstring State()const {
        std::vector<link::Address> view;
        view.reserve(addresses.size());
        for(const auto& a:addresses)view.push_back({link::Text(a.first),link::Text(a.second)});
        std::string data;
        if(!link::lens_link_state(session.get(),&host,progress.View(),view.data(),view.size(),link::Output(data)))return {};
        return text::Wide(data);
    }
    void Dialog(link::Dialog action,HWND parent){
        std::string path,chosen;
        bool ok=false;
        if(!verification&&action==link::Dialog::Apk)ok=OpenApk();
        else if(!verification&&link::lens_link_path(session.get(),link::Output(path))){
            if(action==link::Dialog::Open)ok=link_receive::Open(text::Wide(path));
            else if(!picking&&!settingsFile.empty()){
                picking=true;
                const auto pick=link_receive::Pick(parent,text::Wide(path));
                picking=false;
                if(!pick||closed)return;
                chosen=text::Utf8(*pick);
                ok=true;
            }
        }
        if(!closed)link::lens_link_dialog(session.get(),&host,action,ok,link::Text(chosen));
    }
    std::optional<std::wstring> Receive(std::wstring_view raw,HWND parent){
        if(closed)return {};
        const auto action=link::lens_link_receive(session.get(),&host,{raw.data(),raw.size()});
        if(action==link::Dialog::Rejected)return {};
        if(action!=link::Dialog::Handled)Dialog(action,parent);
        return State();
    }
    bool Drain(){
        DeviceFrame value(nullptr,link::lens_link_frame_free);
        bool failed=false;
        if(drop)value.reset(link::lens_link_channel_take(drop->queue.get(),&failed));
        return link::lens_link_drain(session.get(),&host,failed,value.release());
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
    return DropReady()&&LinkProgramName(app)&&
        link::lens_link_notify(impl_->session.get(),&impl_->host,link::Text(kind),link::Text(app));
}
std::vector<LinkPhone> LinkSession::Devices()const{
    std::vector<LinkPhone> rows;
    const bool ok=link::lens_link_devices(impl_->session.get(),&rows,
        [](void* ctx,link::Text id,link::Text name,bool online)noexcept{
            try{
                static_cast<std::vector<LinkPhone>*>(ctx)->push_back({id.Copy(),text::Wide(name.Copy()),online});
                return true;
            }catch(...){return false;}
        });
    if(!ok)rows.clear();
    return rows;
}
bool LinkSession::Send(const std::string& id,const std::vector<std::wstring>& paths){
    return link::lens_link_send(impl_->session.get(),&impl_->host,link::Text(id),paths.data(),paths.size(),
        [](const void* ctx,std::size_t index)noexcept -> link::Wide {
            const auto& path=static_cast<const std::wstring*>(ctx)[index];
            return {path.data(),path.size()};
        });
}
std::wstring LinkSession::State()const{return impl_->State();}
std::optional<std::wstring> LinkSession::HandleMessage(std::wstring_view raw,HWND parent){return impl_->Receive(raw,parent);}
std::optional<std::wstring> LinkSession::Drain(){
    bool updated=impl_->Drain();
    std::string app;
    if(impl_->progress.Drain(app)){
        updated=true;
        if(!app.empty()&&!Notify("progress",app))link::lens_link_notify_failed(impl_->session.get());
    }
    return updated?std::optional<std::wstring>(impl_->State()):std::nullopt;
}
void LinkSession::Shutdown(){
    impl_->closed=true;link::lens_link_shutdown(impl_->session.get(),&impl_->host);
}
} // namespace lume::shell

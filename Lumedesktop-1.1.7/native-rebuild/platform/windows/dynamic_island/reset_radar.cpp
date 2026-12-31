#include "platform/windows/dynamic_island/reset_radar.h"
#include "platform/windows/local_settings_file_store.h"
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <winhttp.h>
#include <algorithm>
#include <chrono>
#include <condition_variable>
#include <mutex>
#include <thread>
#include <utility>
#include <memory>
#include <optional>
#include <array>
#include <charconv>

namespace lume::platform::windows::radar {
namespace {
using Json=nlohmann::json;
using Seconds=std::int64_t;
using Clock=std::chrono::system_clock;
Seconds Now(){return std::chrono::duration_cast<std::chrono::seconds>(Clock::now().time_since_epoch()).count();}
constexpr std::array<const char*,2> Names{"codex","antigravity"};
constexpr std::array<const wchar_t*,2> Endpoints{L"/api/v1/codex-resets",L"/api/v1/antigravity-resets"};
bool ValidInterval(int v){return std::find(Intervals.begin(),Intervals.end(),v)!=Intervals.end();}
bool IsTag(const std::string& v){
    if(v.size()>192||v.size()<2||v.back()!='"'||(v[0]!='"'&&v.rfind("W/\"",0)!=0))return false;
    return std::all_of(v.begin(),v.end(),[](unsigned char c){return c>=33&&c<=126;});
}
struct Internet final {
    HINTERNET h;
    explicit Internet(HINTERNET handle):h(handle){}
    ~Internet(){if(h)WinHttpCloseHandle(h);}
    Internet(const Internet&)=delete;
    Internet& operator=(const Internet&)=delete;
};
std::string Header(HINTERNET request,DWORD key){
    wchar_t buf[240]{};DWORD bytes=sizeof(buf);
    if(!WinHttpQueryHeaders(request,key,WINHTTP_HEADER_NAME_BY_INDEX,buf,&bytes,WINHTTP_NO_HEADER_INDEX))return {};
    std::string result;
    for(auto c:buf){
        if(!c)break;
        if(c<32||c>126)return {};
        result.push_back(static_cast<char>(c));
    }
    return result;
}
struct Response {
    std::optional<Summary> summary;
    bool unchanged=false;
    std::string tag;
    unsigned backoff=0;
};
Seconds RetryDeadline(const std::string& field,Seconds now){
    unsigned seconds=0;
    const auto val=std::from_chars(field.data(),field.data()+field.size(),seconds);
    if(val.ec==std::errc{}&&val.ptr==field.data()+field.size())
        return now+std::clamp(seconds,600u,86400u);
    SYSTEMTIME date{};FILETIME ft{};
    if(!field.empty()&&WinHttpTimeToSystemTime(std::wstring(field.begin(),field.end()).c_str(),&date)&&
       SystemTimeToFileTime(&date,&ft)){
        ULARGE_INTEGER value{};value.LowPart=ft.dwLowDateTime;value.HighPart=ft.dwHighDateTime;
        const auto then=static_cast<Seconds>(value.QuadPart/10000000ULL)-11644473600LL;
        return std::clamp<Seconds>(then,now+600,now+86400);
    }
    return now+3600;
}
// Full calendars are needed for the rolling 90-day counts. These are the
// only two HTTP resources; the program never follows links from the feed.
Response Get(std::size_t index,const std::string& etag){
    Internet client(WinHttpOpen(L"aihot-api/2.0.0",WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_NO_PROXY_NAME,WINHTTP_NO_PROXY_BYPASS,0));
    if(!client.h||!WinHttpSetTimeouts(client.h,4000,4500,5000,7000))return {};
    Internet host(WinHttpConnect(client.h,L"aihot.news",INTERNET_DEFAULT_HTTPS_PORT,0));
    if(!host.h)return {};
    Internet req(WinHttpOpenRequest(host.h,L"GET",Endpoints.at(index),nullptr,WINHTTP_NO_REFERER,
        WINHTTP_DEFAULT_ACCEPT_TYPES,WINHTTP_FLAG_SECURE));
    if(!req.h)return {};
    DWORD redirects=WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    DWORD disable=WINHTTP_DISABLE_COOKIES|WINHTTP_DISABLE_AUTHENTICATION;
    DWORD compression=WINHTTP_DECOMPRESSION_FLAG_GZIP|WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
    if(!WinHttpSetOption(req.h,WINHTTP_OPTION_REDIRECT_POLICY,&redirects,sizeof(redirects))||
       !WinHttpSetOption(req.h,WINHTTP_OPTION_DISABLE_FEATURE,&disable,sizeof(disable))||
       !WinHttpSetOption(req.h,WINHTTP_OPTION_DECOMPRESSION,&compression,sizeof(compression)))return {};
    std::wstring headers=L"Accept: application/json\r\n";
    if(IsTag(etag))headers+=L"If-None-Match: "+std::wstring(etag.begin(),etag.end())+L"\r\n";
    if(!WinHttpSendRequest(req.h,headers.c_str(),static_cast<DWORD>(headers.size()),
       WINHTTP_NO_REQUEST_DATA,0,0,0)||!WinHttpReceiveResponse(req.h,nullptr))return {};
    DWORD code=0,size=sizeof(code);
    if(!WinHttpQueryHeaders(req.h,WINHTTP_QUERY_STATUS_CODE|WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_HEADER_NAME_BY_INDEX,&code,&size,WINHTTP_NO_HEADER_INDEX))return {};
    Response result;
    if(code==429||code==503){
        const auto now=Now();
        result.backoff=static_cast<unsigned>(RetryDeadline(Header(req.h,WINHTTP_QUERY_RETRY_AFTER),now)-now);
        return result;
    }
    if(code==304&&IsTag(etag)){result.unchanged=true;return result;}
    if(code!=200)return {};
    std::string body;
    std::array<char,16384> buffer{};
    const auto begin=GetTickCount64();
    for(;;){
        DWORD n=0;
        if(!WinHttpReadData(req.h,buffer.data(),static_cast<DWORD>(buffer.size()),&n))return {};
        if(n==0)break;
        if(n>2*1024*1024-body.size()||GetTickCount64()-begin>12000)return {};
        body.append(buffer.data(),n);
    }
    result.summary=Parse(body);
    const auto tag=Header(req.h,WINHTTP_QUERY_ETAG);
    if(result.summary&&IsTag(tag))result.tag=tag;
    return result;
}
struct Record {
    Snapshot data;
    std::array<Seconds,2> attempt{};
    std::array<std::string,2> etag{};
    // A v1 row is useful for history, but its validator describes only a
    // partial summary. Migrate each provider independently, even if the
    // program quits after only one of the two requests has finished.
    std::array<bool,2> refresh{};
    Seconds blockedUntil=0;
    Seconds Due(std::size_t index)const{
        return refresh[index]?blockedUntil:std::max(blockedUntil,attempt[index]+data.interval*60);
    }
    void Accept(std::size_t i,const Response& response,Seconds now){
        attempt[i]=now;refresh[i]=false;
        if(response.backoff)blockedUntil=std::max(blockedUntil,now+response.backoff);
        if(response.summary){data.products[i]=*response.summary;etag[i]=response.tag;}
        data.failed[i]=!response.summary&&!(response.unchanged&&data.fetched[i]);
        if(!data.failed[i])data.fetched[i]=now;
    }
    Snapshot At(Seconds now)const{
        auto copy=data;
        for(auto& s:copy.products){
            const auto until=s.nextThrough?s.nextThrough:s.nextFrom;
            s.pendingConfirmation=!s.inferred&&until>0&&until<=now;
            const auto estimateEnd=s.estimateThrough?s.estimateThrough:s.estimateFrom;
            if(s.pendingConfirmation||(estimateEnd>0&&estimateEnd<=now)){
                s.estimateFrom=s.estimateThrough=0;
                if(s.inferred)s.next.clear();
            }
        }
        return copy;
    }
    Json Encode()const{
        Json out={{"version",2},{"interval",data.interval},{"blockedUntil",blockedUntil}};
        for(std::size_t i=0;i<Names.size();++i){
            const auto& s=data.products[i];
            out[Names[i]]={{"day",s.day},{"status",s.status},{"kind",s.kind},{"observed",s.observed},
               {"next",s.next},{"checked",s.checked},{"count",s.count},{"degraded",s.degraded},
               {"nextFrom",s.nextFrom},{"nextThrough",s.nextThrough},{"estimateFrom",s.estimateFrom},
               {"estimateThrough",s.estimateThrough},{"inferred",s.inferred},{"precision",s.precision},
               {"nextKind",s.nextKind},{"eventTime",s.eventTime},{"refresh",refresh[i]},
               {"fetched",data.fetched[i]},{"failed",data.failed[i]},{"attempt",attempt[i]},{"etag",etag[i]}};
        }
        return out;
    }
    void Restore(const Json& root,Seconds now){
        if(!root.is_object()||!root.contains("version")||
           (root["version"]!=1&&root["version"]!=2))return;
        const bool legacy=root["version"]==1;
        const auto interval=root.value("interval",120);
        if(ValidInterval(interval))data.interval=interval;
        blockedUntil=std::clamp<Seconds>(root.value("blockedUntil",Seconds{}),0,now+86400);
        for(std::size_t i=0;i<Names.size();++i)try{
            const auto& j=root.at(Names[i]);
            Summary s;
            auto text=[&](const char* key,std::size_t limit){
                auto str=j.at(key).get<std::string>();
                if(str.size()>limit||std::any_of(str.begin(),str.end(),[](unsigned char c){return c<32;}))str.clear();
                return str;
            };
            s.day=text("day",10);s.kind=text("kind",16);s.status=text("status",24);
            s.next=text("next",240);s.observed=text("observed",40);s.checked=text("checked",44);
            s.count=std::clamp(j.at("count").get<int>(),0,10000);s.degraded=j.at("degraded").get<bool>();
            auto last=j.at("fetched").get<Seconds>();auto attempted=j.at("attempt").get<Seconds>();
            const bool failed=j.at("failed").get<bool>();
            auto tag=text("etag",192);
            if(last<0||last>now+60||attempted<last||attempted>now+60)continue;
            if(last&&s.status!="none"&&(s.day.size()!=10||s.day[4]!='-'||s.day[7]!='-'))continue;
            bool needsRefresh=legacy||j.value("refresh",false);
            if(!needsRefresh){
                // Missing or corrupt forecast data must not disable updates
                // by sending a stale ETag indefinitely and receiving 304s.
                const auto tick=[&](const char* key,Seconds& target){
                    if(!j.contains(key)||!j[key].is_number_integer()||j[key]<0||j[key]>7309651200LL)return false;
                    target=j[key].get<Seconds>();return true;
                };
                needsRefresh=!tick("nextFrom",s.nextFrom)||!tick("nextThrough",s.nextThrough)||
                    !tick("estimateFrom",s.estimateFrom)||!tick("estimateThrough",s.estimateThrough)||
                    !j.contains("inferred")||!j["inferred"].is_boolean()||!j.contains("precision")||
                    !j["precision"].is_string()||!j.contains("nextKind")||!j["nextKind"].is_string()||
                    !j.contains("eventTime")||!j["eventTime"].is_string()||
                    (s.nextFrom&&s.nextThrough&&s.nextFrom>s.nextThrough)||
                    (s.estimateFrom&&s.estimateThrough&&s.estimateFrom>s.estimateThrough);
                if(!needsRefresh){
                    s.inferred=j["inferred"].get<bool>();
                    s.precision=text("precision",20);s.nextKind=text("nextKind",16);s.eventTime=text("eventTime",5);
                    if((s.nextKind!="unknown"&&s.nextKind!="direct"&&s.nextKind!="credit")||
                       (!s.precision.empty()&&s.precision!="unknown"&&s.precision!="deadline"&&
                        s.precision!="window"&&s.precision!="date"&&s.precision!="exact"&&s.precision!="approximate"))
                        needsRefresh=true;
                }
            }
            if(needsRefresh){
                s.next.clear();s.precision.clear();s.nextKind="unknown";
                s.nextFrom=s.nextThrough=s.estimateFrom=s.estimateThrough=0;
                s.inferred=false;s.degraded=true;
            }
            data.products[i]=std::move(s);data.fetched[i]=last;data.failed[i]=failed;attempt[i]=attempted;
            refresh[i]=needsRefresh;
            if(!needsRefresh&&last&&IsTag(tag))etag[i]=std::move(tag);
        }catch(...){continue;}
    }
};
struct Feed{
    std::string path;
    std::mutex mutex;
    std::condition_variable wake;
    std::thread worker;
    Record record;
    bool enabled=false,stop=false,finished=false;
    // A manual pass uses the same worker, validators and server backoff as polling.
    std::size_t manualNext=Names.size();
    void Load(){
        LocalSettingsFileStore files;std::string body;
        if(!path.empty()&&files.ReadBounded(path,8192,body))
            try{record.Restore(Json::parse(body,nullptr,false),Now());}catch(...){record={};}
    }
    bool Save(){
        try{
            LocalSettingsFileStore files;
            if(path.empty())return false;
            const auto tmp=path+".tmp";
            if(files.Write(tmp,record.Encode().dump())&&files.Rename(tmp,path))return true;
            files.Remove(tmp);
        }catch(...){}
        return false;
    }
    void Run(){
        std::unique_lock lock(mutex);
        while(!stop){
            if(!enabled){wake.wait(lock,[&]{return enabled||stop;});continue;}
            const auto now=Now();
            const bool manual=manualNext<Names.size();
            const std::size_t index=manual?manualNext:(record.Due(0)<=record.Due(1)?0u:1u);
            const auto due=manual?record.blockedUntil:record.Due(index);
            if(due>now){
                // Recheck wall time after resume, even on older Windows timers.
                wake.wait_for(lock,std::chrono::seconds(std::min<Seconds>(60,due-now)));continue;
            }
            const auto tag=record.etag[index];
            record.data.loading=true;
            lock.unlock();
            Response response;
            try{response=Get(index,tag);}catch(...){}
            lock.lock();record.data.loading=false;
            if(stop)break;
            if(manual)manualNext=enabled&&!response.backoff?index+1:Names.size();
            record.Accept(index,response,Now());
            record.data.saveFailed=!Save();
        }
        finished=true;wake.notify_all();
    }
};
std::shared_ptr<Feed> service;
std::optional<Snapshot> fixture;
}
void Start(const std::string& path,bool enabled){
    if(service||fixture)return;
    auto feed=std::make_shared<Feed>();feed->path=path;feed->Load();
    service=feed;Enable(enabled);
}
void Enable(bool enabled){
    auto f=service;if(!f)return;
    std::lock_guard lock(f->mutex);
    if(f->enabled==enabled)return;
    f->enabled=enabled;
    if(!enabled)f->manualNext=Names.size();
    if(enabled&&!f->worker.joinable()){
        try{f->worker=std::thread([f]{f->Run();});}
        catch(...){f->enabled=false;f->record.data.failed.fill(true);return;}
    }
    f->wake.notify_one();
}
void Stop(){
    auto f=std::move(service);if(!f)return;
    std::unique_lock lock(f->mutex);f->stop=true;f->wake.notify_all();
    if(!f->worker.joinable())return;
    const auto done=f->wake.wait_for(lock,std::chrono::milliseconds(300),[&]{return f->finished;});
    lock.unlock();
    if(done)f->worker.join();else f->worker.detach();
}
Snapshot Read(){
    auto f=service;
    if(!f)return fixture.value_or(Snapshot{});
    std::lock_guard lock(f->mutex);
    const auto now=Now();
    auto result=f->record.At(now);
    result.loading=result.loading||f->manualNext<Names.size();
    result.rateLimited=f->record.blockedUntil>now;
    return result;
}
bool Refresh(){
    auto f=service;if(!f)return false;
    std::lock_guard lock(f->mutex);
    if(!f->enabled||f->stop||f->record.data.loading||f->manualNext<Names.size()||
       f->record.blockedUntil>Now())return false;
    f->manualNext=0;
    f->wake.notify_one();
    return true;
}
bool ChangeInterval(int minutes){
    if(!ValidInterval(minutes))return false;
    if(fixture){fixture->interval=minutes;return true;}
    auto f=service;if(!f)return false;
    std::lock_guard lock(f->mutex);
    const auto previous=f->record.data.interval;
    f->record.data.interval=minutes;
    if(!f->Save()){f->record.data.interval=previous;f->record.data.saveFailed=true;return false;}
    f->record.data.saveFailed=false;f->wake.notify_one();return true;
}
void SetTestSnapshot(const Snapshot* data){
    if(service)return;
    if(data)fixture=*data;else fixture.reset();
}
}

// Offline checks for clock arithmetic, conditional results, cache and interval changes.
// No connections: the test client is never enabled.
#include "platform/windows/dynamic_island/reset_radar.cpp"
#include <filesystem>
#include <iostream>
#include <stdexcept>

using namespace lume::platform::windows::radar;

void Require(bool ok,const char* reason){if(!ok)throw std::runtime_error(reason);}
int main(){
    try{
        const auto base=std::filesystem::current_path();
        if(base.filename().wstring().find(L"Lens-Schedule-")!=0)return 6;
        Record test;
        constexpr Seconds now=1800000000LL;
        Require(test.data.interval==120&&test.Due(0)<now,"initial fetch");
        Response ok;Summary s;
        s.status="observed";s.day="2026-01-10";s.kind="direct";s.observed="09:43–10:00";s.count=7;
        ok.summary=s;ok.tag="\"test-tag\"";
        test.Accept(0,ok,now);
        Require(test.Due(0)==now+7200&&test.Due(1)<now,"two independent products");
        Response same;same.unchanged=true;
        test.Accept(0,same,now+7200);
        Require(test.data.products[0].count==7&&test.etag[0]==ok.tag&&test.data.fetched[0]==now+7200,"304 should retain content");
        Response error;test.Accept(0,error,now+14400);
        Require(test.data.failed[0]&&test.data.fetched[0]==now+7200&&test.data.products[0].count==7,"keep last good");
        test.data.interval=10;
        error.backoff=3600;test.Accept(1,error,now+14400);
        Require(test.Due(0)>=now+18000&&test.Due(1)>=now+18000,"shared retry-after");
        Require(!IsTag("bad\r\nx: 1")&&IsTag("W/\"v2\""),"validator");
        Require(RetryDeadline("7200",now)==now+7200,"retry seconds");
        Record saved;saved.Restore(test.Encode(),now+14400);
        Require(saved.data.products[0].status=="observed"&&saved.data.failed[0]&&saved.Due(0)==test.Due(0),"restore");
        const auto path=(base/"reset-radar.json").u8string();
        Start(path,false);
        Require(Read().interval==120&&!ChangeInterval(0)&&!ChangeInterval(2)&&!ChangeInterval(20),"interval whitelist");
        for(int step:Intervals){
            Require(ChangeInterval(step)&&Read().interval==step,"save");
            Stop();Start(path,false);Require(Read().interval==step,"reload");
        }
        Stop();
        std::cout<<"PASS default 2h, separate results, 304, timeouts, cache fallback, retry-after, six intervals and six restarts.\n";
    }catch(const std::exception& e){Stop();std::cerr<<e.what()<<"\n";return 1;}
}

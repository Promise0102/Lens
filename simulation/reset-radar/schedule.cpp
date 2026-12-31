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
        Record forecast;
        s.next="北京时间 01/15 16:00–01/16 16:00";
        s.eventTime="10:00";s.nextKind="credit";s.precision="date";
        s.nextFrom=now+300;s.nextThrough=now+3600;s.estimateFrom=now+600;s.estimateThrough=now+1200;
        ok.summary=s;
        forecast.Accept(0,ok,now);forecast.Accept(1,ok,now);
        forecast.data.interval=30;
        const auto stored=forecast.Encode();Record decoded;
        decoded.Restore(stored,now);
        const auto planned=decoded.At(now).products[0];
        Require(planned.nextFrom==s.nextFrom&&planned.nextThrough==s.nextThrough&&planned.estimateFrom==s.estimateFrom&&
            planned.estimateThrough==s.estimateThrough&&planned.nextKind=="credit"&&planned.eventTime=="10:00"&&
            planned.precision=="date"&&!planned.inferred&&!planned.pendingConfirmation&&decoded.etag[0]==ok.tag,"v2 window metadata");
        const auto noEstimate=decoded.At(now+1201).products[0];
        Require(!noEstimate.estimateFrom&&!noEstimate.estimateThrough&&!noEstimate.pendingConfirmation&&noEstimate.next==s.next,
            "estimate can expire before the announced range");
        decoded.Accept(0,same,now+1800);
        const auto pending=decoded.At(now+3600).products[0];
        Require(pending.pendingConfirmation&&pending.nextThrough==s.nextThrough&&!pending.estimateFrom&&
            pending.count==s.count&&decoded.data.fetched[0]==now+1800,"304 and expired confirmation");
        auto migration=stored;
        migration["version"]=1;
        for(const auto* product:{"codex","antigravity"}){
            auto& row=migration[product];
            for(const auto* key:{"nextFrom","nextThrough","estimateFrom","estimateThrough","nextKind","inferred",
                                 "precision","eventTime","refresh"})row.erase(key);
        }
        Record old;old.Restore(migration,now+1);
        Require(old.data.interval==30&&old.data.products[0].day==s.day&&old.data.products[0].count==s.count&&
            old.data.products[0].next.empty()&&old.data.products[0].degraded&&old.etag[0].empty()&&
            old.etag[1].empty()&&old.Due(0)<=now&&old.Due(1)<=now,"migrate v1 without stale 304");
        old.Accept(0,ok,now+2);
        Record interrupted;interrupted.Restore(old.Encode(),now+3);
        Require(interrupted.etag[0]==ok.tag&&interrupted.etag[1].empty()&&interrupted.Due(0)==now+1802&&
            interrupted.Due(1)<=now,"second product still refreshes after restart");
        interrupted.Accept(1,Response{},now+4);
        Require(interrupted.data.failed[1]&&interrupted.Due(1)==now+1804,"failed migration respects normal retry interval");
        migration["blockedUntil"]=now+50;
        Record limited;limited.Restore(migration,now+1);
        Require(limited.Due(0)==now+50,"migration respects retry-after");
        auto broken=stored;
        broken["codex"].erase("nextThrough");
        Record corrupt;corrupt.Restore(broken,now+1);
        Require(corrupt.etag[0].empty()&&corrupt.Due(0)<=now&&corrupt.etag[1]==ok.tag,"repair only broken product");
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

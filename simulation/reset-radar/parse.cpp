#include "platform/windows/dynamic_island/reset_radar_parse.h"
#include "vendor/nlohmann/json.hpp"
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <iterator>

using Json=nlohmann::json;
using namespace lume::platform::windows::radar;

void Test(bool value,const char* title){ if(!value)throw std::runtime_error(title); }
Summary Check(const Json& doc){
    const auto data=Parse(doc.dump());Test(data.has_value(),"parse");return *data;
}
Summary Saved(const char* path){
    std::ifstream file(path,std::ios::binary);
    std::string content((std::istreambuf_iterator<char>(file)),{});
    const auto data=Parse(content);Test(data.has_value(),"saved file");return *data;
}
int main(int argc,char** argv){
    try{
        Json feed={{"schemaVersion",1},{"count",0},{"events",Json::array()},{"timezone","Asia/Shanghai"},
                   {"today","2026-01-15"},{"checkedAt","2026-01-15T10:30:02.982+08:00"},{"monitor",{{"status","healthy"}}}};
        const auto empty=Check(feed);
        Test(empty.day.empty()&&empty.status=="none"&&empty.next.empty()&&!empty.degraded,"empty");
        auto event=[](std::string id,std::string day,std::string phase="completed"){
            return Json{{"id",id},{"type","direct_reset"},{"status","confirmed"},{"presentation",{{"phase",phase}}},
                        {"confirmedAt",day+"T12:34:00+08:00"}};
        };
        auto add=[&](Json e){
            feed["events"].push_back(e);feed["count"]=feed["events"].size();
        };
        auto first=event("a","2025-10-18");
        add(first);add(first);add(event("b","2025-10-17"));
        Test(Check(feed).count==1,"inclusive 90 days");
        auto same=event("c","2025-12-20");same["presentation"]["roundId"]="a";add(same);
        Test(Check(feed).count==1,"grouped");
        auto card=event("d","2025-12-25");card["type"]="reset_credit";add(card);
        Test(Check(feed).kind=="credit"&&Check(feed).count==1,"credit");
        auto ambiguous=event("e","2025-12-26");ambiguous["presentation"]["formUnclear"]=true;add(ambiguous);
        Test(Check(feed).kind=="unknown"&&Check(feed).count==1,"unknown form");
        auto start=event("f","2026-01-02","in_progress");start["status"]="announced";
        start["presentation"]["expired"]=true;
        start["presentation"]["startedAt"]="2025-12-31T16:30:00Z";
        add(start);auto s=Check(feed);
        Test(s.day=="2026-01-01"&&s.status=="started"&&s.count==2&&s.next.empty(),"start UTC boundary");
        auto delay=start;delay["id"]="delay";delay["presentation"]["startedAt"]=nullptr;add(delay);
        Test(Check(feed).count==2,"delay not counted");
        auto observed=event("g","2026-01-14","received");observed["confirmedAt"]=nullptr;
        observed["presentation"]["receipt"]={{"day","2026-01-14"},{"automatic",true},{"observed",{
            {"from","2026-01-14T12:22:10+08:00"},{"through","2026-01-14T12:23:50+08:00"}}}};
        add(observed);s=Check(feed);
        Test(s.status=="observed"&&s.count==3&&s.observed=="12:22–12:23","receipt");
        Json planned={{"id","zz"},{"status","announced"},{"type","direct_reset"},{"title","malicious"},
            {"presentation",{{"phase","announced"}}},{"estimate",{{"label","untrusted"}}}};
        add(planned);Test(Check(feed).next=="已有预告","estimate never shown");
        planned["id"]="due";planned["schedule"]={{"precision","deadline"},{"through","2026-01-16T10:00:00+08:00"},{"label","untrusted"}};add(planned);
        Test(Check(feed).next=="北京时间 01/16 10:00 前","deadline");
        planned["id"]="past";planned["schedule"]["through"]="2026-01-15T10:18:00+08:00";add(planned);
        Test(Check(feed).next=="北京时间 01/16 10:00 前","past deadline");
        planned["id"]="same";planned["presentation"]["roundId"]="a";
        planned["schedule"]["through"]="2026-01-15T10:45:00+08:00";add(planned);
        Test(Check(feed).next=="北京时间 01/16 10:00 前","same round");
        feed["monitor"]["status"]="attention";Test(Check(feed).degraded,"monitor");
        feed["today"]="2026-02-29";Test(!Parse(feed.dump()),"invalid Beijing day");
        feed["today"]="2026-01-15";feed["checkedAt"]="malicious";Test(!Parse(feed.dump()),"unsafe watermark");
        Test(!Parse("[]")&&!Parse("{}")&&!Parse(std::string(2200000,' '))&&!Parse(std::string(2000,'[')),"invalid input");
        auto now=Json{{"schemaVersion",1},{"timezone","Asia/Shanghai"},{"today","2026-01-15"},
            {"checkedAt","2026-01-15T12:30:00+08:00"},{"monitor",{{"status","healthy"}}}};
        const auto parse=[&](std::initializer_list<Json> entries){
            auto copy=now;copy["events"]=Json::array();
            for(const auto& row:entries)copy["events"].push_back(row);
            copy["count"]=entries.size();return Check(copy);
        };
        Json future={{"id","future"},{"type","direct_reset"},{"status","announced"},
            {"presentation",{{"phase","announced"},{"roundId","next-round"}}},
            {"schedule",{{"from","2026-01-15T08:00:00Z"},{"through","2026-01-16T16:00:00+08:00"},
                         {"precision","date"},{"label","ignore this title"}}},
            {"estimate",{{"from","2026-01-16T01:00:00+08:00"},{"through","2026-01-16T15:30:00+08:00"},{"basis","model"}}}};
        auto cross=parse({future});
        Test(cross.nextFrom==1768464000&&cross.nextThrough==1768550400&&cross.estimateFrom==1768496400&&
             cross.estimateThrough==1768548600&&!cross.inferred&&cross.nextKind=="direct"&&cross.precision=="date"&&
             cross.next=="北京时间 01/15 16:00–01/16 16:00","calendar interval and estimate retained separately as UTC");
        Test(cross.day.empty()&&cross.count==0&&cross.status=="none","forecast is not an observed reset");
        const auto altered=[&](Json plan){auto copy=future;copy["schedule"]=std::move(plan);return parse({copy});};
        auto dated=altered(Json{{"precision","date"},{"from","2026-01-16"}});
        Test(dated.next=="北京时间 01/16"&&dated.nextFrom==1768492800&&dated.nextThrough==1768579199,"date alone");
        auto one=altered(Json{{"precision","window"},{"from","2026-01-16T01:00:00+08:00"},{"through","2026-01-16T02:00:00+08:00"}});
        Test(one.next=="北京时间 01/16 01:00–02:00","same-day window");
        auto guessed=future;guessed["presentation"]["timeInferred"]=true;
        auto implied=parse({guessed});
        Test(implied.inferred&&!implied.nextFrom&&!implied.nextThrough&&implied.estimateThrough==1768548600,
             "inference cannot become an official deadline");
        future["type"]="reset_credit";
        Test(parse({future}).nextKind=="credit","next kind is distinct from last kind");
        auto stale=future;stale["schedule"]={{"precision","window"},{"from","2026-01-14T16:00:00+08:00"},{"through","2026-01-15T12:00:00+08:00"}};
        Test(parse({stale}).next.empty(),"past window not revived by a later estimate");
        stale=future;stale["presentation"]["expired"]=true;
        Test(parse({stale}).next.empty(),"explicit expiry");
        for(auto phase:{"completed","in_progress","received","mostly"}){
            auto seen=event("confirmation","2026-01-14",phase);seen["presentation"]["roundId"]="next-round";
            seen["status"]="announced";seen["confirmedAt"]=nullptr;
            Test(parse({future,seen}).next.empty()&&parse({seen,future}).next.empty(),"resolved round excluded in any order");
        }
        auto invalid=future;invalid["type"]="future_type";
        auto partial=parse({invalid,observed,future});
        Test(partial.degraded&&partial.count==1&&partial.nextFrom==1768464000&&partial.eventTime=="12:23",
             "unsupported extra rows do not erase the useful calendar");
        now["count"]=1;now["events"]=Json::array({invalid});
        Test(!Parse(now.dump()),"unsupported-only response is not empty success");
        if(argc==3){
            // Optional, operator-supplied snapshots. No feed contents or
            // permanently date-pinned expected results are shipped in source.
            for(int i=1;i<=2;++i){
                auto data=Saved(argv[i]);
                std::cout<<"Snapshot "<<i<<" day="<<data.day<<" status="<<data.status<<" count="<<data.count
                    <<" observed="<<data.observed<<" next="<<data.next<<" schedule="<<data.nextFrom<<"/"<<data.nextThrough
                    <<" estimate="<<data.estimateFrom<<"/"<<data.estimateThrough<<" degraded="<<data.degraded<<"\n";
                Test(data.day.size()==10&&data.count>0&&!data.degraded,"healthy calendar snapshot");
                Test(!data.nextFrom||!data.nextThrough||data.nextFrom<=data.nextThrough,"schedule ordering");
            }
        }
        std::cout<<"PASS offline calendar summaries, grouping, evidence, time zones, forecasts and input limits.\n";
    }catch(const std::exception& e){std::cerr<<e.what()<<'\n';return 1;}
}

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
        Test(Check(feed).next=="01/16 10:00 前","deadline");
        planned["id"]="past";planned["schedule"]["through"]="2026-01-15T10:18:00+08:00";add(planned);
        Test(Check(feed).next=="01/16 10:00 前","past deadline");
        planned["id"]="same";planned["presentation"]["roundId"]="a";
        planned["schedule"]["through"]="2026-01-15T10:45:00+08:00";add(planned);
        Test(Check(feed).next=="01/16 10:00 前","same round");
        feed["monitor"]["status"]="attention";Test(Check(feed).degraded,"monitor");
        feed["today"]="2026-02-29";Test(!Parse(feed.dump()),"invalid Beijing day");
        feed["today"]="2026-01-15";feed["checkedAt"]="malicious";Test(!Parse(feed.dump()),"unsafe watermark");
        Test(!Parse("[]")&&!Parse("{}")&&!Parse(std::string(2200000,' '))&&!Parse(std::string(2000,'[')),"invalid input");
        if(argc==3){
            const auto c=Saved(argv[1]),a=Saved(argv[2]);
            Test(c.day=="2026-12-30"&&c.status=="observed"&&c.observed=="09:43–10:00"&&c.count==21&&c.next.empty()&&!c.degraded,"Codex snapshot");
            Test(a.day=="2026-12-29"&&a.status=="started"&&a.observed.empty()&&a.count==11&&a.next.empty()&&!a.degraded,"Antigravity snapshot");
            std::cout<<"PASS local snapshot summaries: Codex 21; Antigravity 11.\n";
        }
        std::cout<<"PASS offline calendar summaries, grouping, evidence, time zones, forecasts and input limits.\n";
    }catch(const std::exception& e){std::cerr<<e.what()<<'\n';return 1;}
}

#include "platform/windows/dynamic_island/reset_radar_parse.h"
#include "vendor/nlohmann/json.hpp"

#include <algorithm>
#include <cstdint>
#include <set>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

namespace lume::platform::windows::radar {
namespace {
using Json = nlohmann::json;
using View = std::string_view;
using Time = std::int64_t;
constexpr Time SecondsPerDay = 86400;
constexpr Time BeijingMidnight(int day){
    // The Gregorian ordinal of 1970-01-01 is 719163.
    return (Time(day)-719163)*SecondsPerDay-8*3600;
}

const Json& Field(const Json& obj, const char* name) {
    static const Json missing = nullptr;
    const auto it = obj.find(name);
    return it == obj.end() ? missing : *it;
}
View Text(const Json& obj, const char* name) {
    const auto& value = Field(obj,name);
    return value.is_string() ? View(value.get_ref<const std::string&>()) : View{};
}
int Digits(View text, std::size_t pos, std::size_t length) {
    if(pos+length>text.size())return -1;
    int value=0;
    for(auto c : text.substr(pos,length)){
        if(c<'0'||c>'9')return -1;
        value=value*10+c-'0';
    }
    return value;
}
int MonthLength(int year,int month) {
    constexpr int days[]{0,31,28,31,30,31,30,31,31,30,31,30,31};
    return days[month]+(month==2 && year%4==0 && (year%100!=0||year%400==0));
}
int Day(View s) {
    if(s.size()!=10 || s[4]!='-' || s[7]!='-')return 0;
    int year=Digits(s,0,4),month=Digits(s,5,2),day=Digits(s,8,2);
    if(year<1970||year>2200||month<1||month>12||day<1||day>MonthLength(year,month))return 0;
    for(int i=1;i<month;++i)day+=MonthLength(year,i);
    --year;
    return 365*year+year/4-year/100+year/400+day;
}
std::string Pair(int value) {return {char('0'+value/10),char('0'+value%10)};}
struct Stamp {
    Time tick=0;
    std::string date,clock;
    explicit operator bool()const{return !date.empty();}
    std::string Short()const{return date.substr(5,2)+"/"+date.substr(8,2)+" "+clock;}
};
// The feed uses Shanghai timestamps. Normalize other explicit ISO offsets to
// that same calendar without consulting the machine's timezone or wall clock.
Stamp DateTime(View s){
    if(s.size()<20||s.size()>35||s[10]!='T'||s[13]!=':'||s[16]!=':')return {};
    const auto date=Day(s.substr(0,10));
    const int h=Digits(s,11,2),m=Digits(s,14,2),sec=Digits(s,17,2);
    if(!date||h<0||h>23||m<0||m>59||sec<0||sec>59)return {};
    std::size_t i=19;
    if(s[i]=='.'){
        const auto start=++i;
        while(i<s.size()&&s[i]>='0'&&s[i]<='9')++i;
        if(i==start||i-start>9)return {};
    }
    int offset=0;
    if(s.substr(i)!="Z"){
        if(s.size()!=i+6||(s[i]!='+'&&s[i]!='-')||s[i+3]!=':')return {};
        const auto oh=Digits(s,i+1,2),om=Digits(s,i+4,2);
        if(oh<0||oh>14||om<0||om>59||(oh==14&&om))return {};
        offset=(oh*60+om)*(s[i]=='-'?-1:1);
    }
    int y=Digits(s,0,4),month=Digits(s,5,2),d=Digits(s,8,2);
    int minutes=h*60+m+480-offset;
    const Time tick=BeijingMidnight(date)+minutes*60+sec;
    while(minutes<0){
        minutes+=1440;
        if(--d==0){if(--month==0){month=12;--y;}d=MonthLength(y,month);}
    }
    while(minutes>=1440){
        minutes-=1440;
        if(++d>MonthLength(y,month)){d=1;if(++month==13){month=1;++y;}}
    }
    return {tick,std::to_string(y)+"-"+Pair(month)+"-"+Pair(d),Pair(minutes/60)+":"+Pair(minutes%60)};
}
struct Window {
    Stamp from,through;
    bool dateOnly=false;
    bool Timed()const{return from||through;}
    Time Start()const{return from?from.tick:through.tick;}
    Time End()const{return through?through.tick:from.tick;}
};
Stamp Endpoint(View value,bool dateOnly) {
    if(dateOnly&&Day(value))return {BeijingMidnight(Day(value)),std::string(value),"00:00"};
    return DateTime(value);
}
bool ReadWindow(const Json& obj,View precision,Window& out){
    if(obj.is_null())return true;
    if(!obj.is_object())return false;
    const bool date=precision=="date";
    const auto from=Text(obj,"from"),through=Text(obj,"through");
    out.from=Endpoint(from,date);out.through=Endpoint(through,date);
    if((!Field(obj,"from").is_null()&&!out.from)||(!Field(obj,"through").is_null()&&!out.through)||
       (out.from&&out.through&&out.End()<out.Start()))return false;
    if(!out.Timed())return true;
    if(date){
        const bool dateLiterals=Day(from)||Day(through);
        if(!out.from||!out.through||out.from.date==out.through.date||dateLiterals){
            if(!out.from)out.from=out.through;
            if(!out.through)out.through=out.from;
            out.dateOnly=true;
            out.from.tick=BeijingMidnight(Day(out.from.date));
            out.through.tick=BeijingMidnight(Day(out.through.date))+SecondsPerDay-1;
        }else if(out.from.tick==BeijingMidnight(Day(out.from.date))&&
                 out.through.tick==out.from.tick+SecondsPerDay){
            // A single calendar date encoded as a half-open midnight range.
            out.dateOnly=true;out.through=out.from;out.through.tick+=SecondsPerDay-1;
        }
    }
    return true;
}
std::string Label(const Window& plan,View precision){
    if(!plan.Timed())return "已有预告";
    const auto& start=plan.from?plan.from:plan.through;
    const auto& end=plan.through?plan.through:plan.from;
    const std::string zone="北京时间 ";
    if(plan.dateOnly){
        const auto day=start.Short().substr(0,5);
        return zone+day+(start.date==end.date?std::string{}:"–"+end.Short().substr(0,5));
    }
    if(precision=="deadline")return zone+end.Short()+" 前";
    if(precision=="approximate")return zone+"约 "+start.Short();
    if(start.tick!=end.tick)return zone+start.Short()+"–"+(start.date==end.date?end.clock:end.Short());
    if(precision=="exact")return zone+start.Short();
    if(!plan.from)return zone+end.Short()+" 前";
    return zone+start.Short()+" 起";
}
struct Planned {
    Time order=0;
    std::string label,round,id,precision,kind;
    Window plan,estimate;
    bool inferred=false;
};
std::string Kind(const Json& e,const Json& p){
    if(Field(p,"formUnclear")==true)return "unknown";
    return Text(e,"type")=="direct_reset"?"direct":"credit";
}
Planned Pending(const Json& e,const Json& p,Time now,const std::string& round,bool& degraded) {
    if(Field(p,"expired")==true||Text(p,"phase")=="unverified"||
       Text(p,"status")=="expired_unconfirmed"||Text(p,"status")=="likely_completed")return {};
    const auto& s=Field(e,"schedule");
    const auto precision=Text(s,"precision");
    Planned item;
    item.round=round;item.id=std::string(Text(e,"id"));item.kind=Kind(e,p);
    item.precision=precision=="deadline"||precision=="exact"||precision=="approximate"||
        precision=="date"||precision=="window"?std::string(precision):"unknown";
    Window plan,estimate;
    if(!ReadWindow(s,precision,plan)){degraded=true;return {};}
    if(plan.Timed()&&plan.End()<now)return {};
    if(!ReadWindow(Field(e,"estimate"),"window",estimate)){
        degraded=true;estimate={};
    }
    if(estimate.Timed()&&estimate.End()<now){
        if(!plan.Timed())return {};
        estimate={};
    }
    // Distinguish an explicit announced period from the site's narrower
    // prediction. Neither AIHOT labels nor free-form post text enter the UI.
    item.inferred=Field(p,"timeInferred")==true||(!plan.Timed()&&estimate.Timed());
    if(item.inferred){
        if(!estimate.Timed())estimate=plan;
        plan={};
    }
    if(plan.Timed()&&estimate.Timed()&&
       ((plan.Start()==estimate.Start()&&plan.End()==estimate.End())||
        (precision!="deadline"&&plan.End()>plan.Start()&&
         (estimate.End()<plan.Start()||estimate.Start()>plan.End()))))estimate={};
    item.plan=plan;item.estimate=estimate;item.label=Label(plan,precision);
    item.order=plan.Timed()?plan.Start():estimate.Timed()?estimate.Start():Time(1000000000000LL);
    return item;
}
struct Limit {};
} // namespace

std::optional<Summary> Parse(const std::string& utf8) {
    if(utf8.empty()||utf8.size()>2*1024*1024)return {};
    try{
        int tokens=0;
        auto budget=[&](int depth,Json::parse_event_t,Json&){
            if(depth>26||++tokens>160000)throw Limit{};
            return true;
        };
        const Json root=Json::parse(utf8,budget,false);
        const auto& events=Field(root,"events");
        if(!root.is_object()||!Field(root,"schemaVersion").is_number_integer()||Field(root,"schemaVersion")!=1||
           Text(root,"timezone")!="Asia/Shanghai"||!events.is_array()||events.size()>1500||
           !Field(root,"count").is_number_integer()||Field(root,"count")!=events.size())return {};
        const auto checked=DateTime(Text(root,"checkedAt"));
        if(!Field(root,"checkedAt").is_null()&&!checked)return {};
        const auto date=Field(root,"today").is_null()?View(checked.date):Text(root,"today");
        const int today=Day(date);
        if(!today)return {};
        const auto now=std::max(BeijingMidnight(today),checked.tick);
        Summary result;
        if(checked)result.checked=std::string(Text(root,"checkedAt"));
        result.degraded=!checked||Text(Field(root,"monitor"),"status")!="healthy";
        std::set<std::string> counted,started;
        std::vector<Planned> pending;
        std::size_t recognized=0;
        std::tuple<int,Time,int> latest{};
        for(const auto& e:events){
            const auto& p=Field(e,"presentation");
            const auto& receipt=Field(p,"receipt");
            const auto id=Text(e,"id"),type=Text(e,"type"),status=Text(e,"status");
            const auto phase=Text(p,"phase");
            if(!e.is_object()||id.empty()||id.size()>256||Text(p,"roundId").size()>256||
               (status!="confirmed"&&status!="announced")||(type!="direct_reset"&&type!="reset_credit")||
               (!p.is_object()&&!p.is_null())){
                // A future event type or an invalid row must not hide all
                // valid rows in an otherwise well-formed calendar.
                result.degraded=true;continue;
            }
            ++recognized;
            const auto group=Text(p,"roundId").empty()?Text(e,"roundId"):Text(p,"roundId");
            if(group.size()>256){result.degraded=true;--recognized;continue;}
            const std::string round(group.empty()?id:group);
            const auto start=DateTime(Text(p,"startedAt")),confirmed=DateTime(Text(e,"confirmedAt"));
            const auto reported=DateTime(Text(p,"reportedAt"));
            const auto& observed=Field(receipt,"observed");
            const auto from=DateTime(Text(observed,"from")),through=DateTime(Text(observed,"through"));
            const bool measured=from&&through&&from.tick<=through.tick&&from.date==through.date&&
                (Field(receipt,"automatic")==true||Text(e,"confirmationBasis")=="receipt_review");
            const auto day=Text(e,"occurredOn"),receiptDay=Text(receipt,"day");
            const bool landed=Day(day)||Day(receiptDay)||measured||phase=="received"||Text(e,"confirmationBasis")=="receipt_review";
            const bool done=phase=="completed"||(phase.empty()&&status=="confirmed"&&
                (confirmed||Text(e,"confirmationBasis")=="source_post"));
            const bool mostly=phase=="mostly";
            const bool inProgress=phase=="in_progress"||Text(p,"status")=="in_progress";
            const bool resolved=status=="confirmed"||landed||done||mostly||start||confirmed||inProgress||
                Text(p,"status")=="confirmed"||Text(p,"status")=="likely_completed";
            if(resolved){started.insert(round);started.emplace(id);}
            if(!landed&&!done&&!mostly&&!start){
                if(!resolved&&status=="announced"&&(phase=="announced"||phase.empty())){
                    auto planned=Pending(e,p,now,round,result.degraded);
                    if(planned.order)pending.push_back(std::move(planned));
                }
                continue;
            }
            const auto signal=done&&confirmed?confirmed:start?start:reported;
            auto dateText=Day(day)?std::string(day):Day(receiptDay)?std::string(receiptDay):measured?through.date:signal.date;
            const int eventDay=Day(dateText);
            if(!eventDay||eventDay>today){result.degraded=true;continue;}
            const bool unknown=Field(p,"formUnclear")==true;
            const bool direct=!unknown&&type=="direct_reset";
            if(direct&&eventDay>=today-89)counted.insert(round);
            const bool verified=measured&&through.date==dateText;
            const int evidence=verified?5:done?4:mostly?3:landed?2:1;
            const auto rank=std::make_tuple(eventDay,verified?through.tick:signal.tick,evidence);
            if(rank<=latest)continue;
            latest=rank;
            result.day=std::move(dateText);
            result.kind=Kind(e,p);
            result.status=verified?"observed":done?"completed":mostly?"mostly":landed?"received":"started";
            result.observed=verified?from.clock+"–"+through.clock:std::string{};
            const auto& instant=verified?through:done?confirmed:start;
            result.eventTime=instant&&instant.date==result.day&&Field(p,"timeInferred")!=true?
                instant.clock:std::string{};
        }
        if(!events.empty()&&!recognized)return {};
        Time next=0;
        for(const auto& item:pending)if(!started.count(item.round)&&!started.count(item.id)&&(!next||item.order<next)){
            result.next=item.label;next=item.order;
            result.nextFrom=item.plan.from.tick;result.nextThrough=item.plan.through.tick;
            result.estimateFrom=item.estimate.from.tick;result.estimateThrough=item.estimate.through.tick;
            result.inferred=item.inferred;result.precision=item.precision;result.nextKind=item.kind;
        }
        result.count=static_cast<int>(counted.size());
        return result;
    }catch(...){return {};}
}
} // namespace lume::platform::windows::radar

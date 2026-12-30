// All data in this test is invented. The test build has no HTTP provider or
// account implementation, including any indirect dependency on a real service.
#include "apps/shell/external_lyrics.cpp"
#include "apps/shell/ypm_netease.cpp"
#include <iostream>
#include <limits>
#include <stdexcept>

namespace mock {
using Json=lume::music::auth::Json;
using Media=lume::dynamic_island::Media;
using Handler=lume::shell::ExternalLyrics;
std::atomic<int> searches{0},captions{0},forbidden{0},cancelledSearch{0},cancelledCaption{0};
std::atomic<bool> slowSearch{false},slowCaption{false};
std::atomic<int> covers{0},cancelledCover{0};
const std::string pixel="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
std::string Bytes(){
    std::string data(pixel.size(),'\0');DWORD n=static_cast<DWORD>(data.size());
    if(!CryptStringToBinaryA(pixel.c_str(),0,CRYPT_STRING_BASE64,reinterpret_cast<BYTE*>(data.data()),&n,nullptr,nullptr))return {};
    data.resize(n);return data;
}
void Check(bool value,const char* why){
    if(!value)throw std::runtime_error(why);
}
void Guard(bool value){
    if(!value){++forbidden;throw std::runtime_error("unexpected transport or metadata");}
}
Json Item(std::string id,std::string title,std::string artist="fixture",double length=150){
    return Json{{"id",std::move(id)},{"title",std::move(title)},{"artist",std::move(artist)},{"duration",length}};
}
Json Timed(){
    return Json{{"code",200},{"yrc",{{"lyric",
        u8"[1000,2000](1000,600,0)测试(1600,1400,0)状态\n[3000,2000](3000,2000,0)占位数据"}}},
        {"lrc",{{"lyric","[00:01.00]unused fallback"}}}};
}
Json Plain(){
    return Json{{"code",200},{"lrc",{{"lyric","[00:01]sample 01\n[00:05]sample 02"}}}};
}
Media Sample(std::wstring title){
    Media m;m.title=std::move(title);m.artist=L"fixture";m.app="cloudmusic.exe";
    m.available=true;m.playing=true;m.positionKnown=true;m.position=1.5;m.duration=150.;m.session=1;m.id="fake";
    return m;
}
template<class Fn>void Await(Fn fn,const char* name){
    const auto end=GetTickCount64()+3000;
    while(!fn()){Check(GetTickCount64()<end,name);Sleep(2);}
}
void WaitStatus(Handler& client,Media& m,std::string_view status){
    Await([&]{return client.Apply(m)==status;},"timeout waiting for lookup state");
}
void UntilCancelled(const lume::music::auth::Cancelled& cancelled,std::atomic<int>& count){
    Await([&]{return cancelled&&cancelled();},"stale request did not cancel");
    ++count;
}
}
namespace lume::music::auth {
bool ValidHttpRequest(const HttpRequest& r) noexcept{
    return r.method=="GET"&&r.headers.empty()&&r.body.empty()&&r.provider==Provider::Netease&&
        r.url.rfind("https://p1.music.126.net/",0)==0&&r.maxResponse==128*1024;
}
HttpResponse SendHttp(const HttpRequest& req,const Cancelled& cancelled){
    using namespace mock;
    Guard(ValidHttpRequest(req));++covers;
    if(req.url=="https://p1.music.126.net/slow.png?param=128y128")UntilCancelled(cancelled,cancelledCover);
    else Guard(req.url=="https://p1.music.126.net/demo.png?param=128y128");
    HttpResponse r;r.status=200;r.contentType="image/png";r.body=Bytes();return r;
}
Json NeteaseCatalogRequest(const char* path,const Json& args,bool weapi,Json& secrets,const Cancelled& cancelled,const Exchange&){
    using namespace mock;
    Guard(std::string_view(path)=="/api/song/lyric/v1"&&!weapi&&secrets.is_object()&&secrets.empty());
    Guard(args.size()==9&&args.at("id").is_string()&&args.at("cp")==false);
    for(const auto* param:{"tv","lv","rv","kv","yv","ytv","yrv"})Guard(args.at(param)==0);
    ++captions;
    const auto id=args.at("id").get<std::string>();
    if(id=="104"){slowCaption=true;UntilCancelled(cancelled,cancelledCaption);return Timed();}
    if(id=="105")return Json{{"code",503}};
    if(id=="107")return Json{{"code",200},{"uncollected",true}};
    if(id=="102")return Plain();
    Guard(id=="101");return Timed();
}
}
namespace lume::music::online {
Json Execute(auth::Provider provider,std::string_view action,const Json& args,const Json& credentials,
             const auth::Cancelled& cancelled,const auth::Exchange&){
    using namespace mock;
    Guard(provider==auth::Provider::Netease&&action=="search"&&credentials.is_null()&&
        args.size()==2&&args.at("query").is_string()&&args.at("limit")==10);
    ++searches;
    std::string q=args.at("query").get<std::string>();
    const auto cut=q.rfind(" fixture");
    Guard(cut!=q.npos&&cut+8==q.size());q.resize(cut);
    if(q=="offline")throw std::runtime_error("fixture offline");
    if(q=="blocked"){
        slowSearch=true;UntilCancelled(cancelled,cancelledSearch);
    }
    if(q=="missing")return Json{{"tracks",Json::array({Item("netease:199",q+" (live)"),Item("netease:198",q,"someone-else")})}};
    const auto id=q=="plain"?"102":q=="delayed"?"104":q=="status"?"105":q=="empty"?"107":"101";
    auto exact=Item(std::string("netease:")+id,q);
    if(q=="thumb"||q=="already")exact["artwork"]="https://p1.music.126.net/demo.png?unwanted=parameter";
    if(q=="slowthumb")exact["artwork"]="https://p1.music.126.net/slow.png";
    return Json{{"tracks",Json::array({
        Item("netease:199",q+" (live)"),Item("netease:198",q,"someone-else"),
        Item("netease:197",q,"fixture",171),Item("netease:196",q,"fixture",153),
        exact
    })}};
}
}
namespace {
using namespace mock;
void Parsing(){
    using namespace lume;
    const auto result=shell::ypm::Parse(Timed(),150);
    Check(result.lines.size()==2&&result.lines[0].words.size()==2,"YRC selected before plain LRC");
    Media m=Sample(L"timed");m.lyrics=shell::LyricCuesOf(result.lines);
    const auto line=dynamic_island::CurrentLyric(m,1.6);
    Check(line.cue&&line.text==L"测试状态"&&line.next==L"占位数据","native caption text");
    const auto& words=line.cue->words;
    Check(words.size()==2&&std::abs(words[0].start-1.)<1e-6&&std::abs(words[0].end-1.6)<1e-6&&
          std::abs(words[1].start-1.6)<1e-6&&std::abs(words[1].end-3.)<1e-6,"word timing in seconds");
    Check(dynamic_island::TimedWordRanges(*line.cue,line.end).size()==2,"renderer receives timed ranges");
    auto plain=Plain();plain["yrc"]={{"lyric","[1000,2000](1000,2000)malformed"}};
    const auto fallback=shell::ypm::Parse(plain,150);
    Check(fallback.lines.size()==2&&fallback.lines.front().fullText=="sample 01"&&
          fallback.lines.front().words.empty(),"bad YRC falls back to line timing without invented words");
    for(const auto* flag:{"nolyric","uncollected","pureMusic"}){
        auto none=Timed();none[flag]=true;
        Check(shell::ypm::Parse(none,150).lines.empty(),"unavailable flags");
    }
    auto placeholder=Plain();placeholder["lrc"]["lyric"]=u8"[00:01]纯音乐，请欣赏";
    Check(shell::ypm::Parse(placeholder,150).lines.empty(),"placeholder text suppressed");
    auto malformed=Plain();malformed["lrc"]["lyric"]=std::string(music::kLyricsMaxFileBytes+1,'x');
    Check(shell::ypm::Parse(malformed,150).lines.empty(),"oversized text discarded");
    Check(shell::ypm::Parse(Plain(),std::numeric_limits<double>::infinity()).lines.empty(),"invalid text duration");
    Check(shell::ypm::Parse(Json::array(),150).lines.empty(),"invalid text body shape");
    auto pieces=Plain();pieces["yrc"]={{"lyric",u8"[1000,2000](1000,1000,0)前段\n[1000,2000](2000,1000,0)后段"}};
    auto combined=shell::ypm::Parse(pieces,150);
    Check(combined.lines.size()==1&&combined.lines.front().fullText==u8"前段后段"&&combined.lines.front().words.size()==2,
        "duplicate start time fragments coalesced");
    for(const auto* id:{"","0","01234","netease:0","qq:101","abc","netease:../invalid","1000?flag","12345678901234567","9876543210987654321098765"}){
        bool rejected=false;
        try{(void)shell::ypm::RequestLyrics(id,{});}catch(const std::exception&){rejected=true;}
        Check(rejected&&captions==0,"invalid IDs never reach text service");
    }
}
void Requests(){
    Handler client;
    auto no=Sample(L"skip");no.positionKnown=false;no.playing=false;
    Check(std::string_view(client.Apply(no))=="waiting"&&!no.lyrics,"no guessed playback timing");
    no.positionKnown=true;no.playing=false;
    Check(std::string_view(client.Apply(no))=="waiting"&&!no.lyrics,"no first lookup on pause");
    for(auto name:{L"",L"  ",L" ... ",L"/local",L"file://local",L"C:\\local\\private",L"bad\npath",L"https://not-a-title"}){
        auto bad=Sample(name);
        Check(std::string_view(client.Apply(bad))=="waiting"&&!bad.lyrics,"do not query file or invalid metadata");
    }
    for(const auto& artist:std::vector<std::wstring>{L"",L" / / ",L",，、&;",L"\tunknown",L"C:\\artist",
                                                    std::wstring(L"A\0B",3),std::wstring(221,L'x')}){
        auto invalid=Sample(L"skip");invalid.artist=artist;
        Check(std::string_view(client.Apply(invalid))=="waiting"&&!invalid.lyrics,"invalid artist blocked");
    }
    auto hidden=Sample(L"test");hidden.available=false;
    Check(std::string_view(client.Apply(hidden))=="waiting","unavailable media blocked");
    for(double number:{-.01,86401.,std::numeric_limits<double>::infinity(),std::numeric_limits<double>::quiet_NaN()}){
        auto invalid=Sample(L"test");invalid.duration=number;
        Check(std::string_view(client.Apply(invalid))=="waiting"&&!invalid.lyrics,"invalid duration blocked");
        invalid.duration=150.;invalid.position=number;
        Check(std::string_view(client.Apply(invalid))=="waiting"&&!invalid.lyrics,"invalid playhead blocked");
    }
    Check(searches==0&&captions==0,"all invalid inputs rejected before transport");
    auto song=Sample(L"test");
    WaitStatus(client,song,"online");
    Check(song.lyrics&&song.lyrics->front().words.size()==2&&searches==1&&captions==1,"exact recording selected");
    const auto snapshot=song.lyrics;song.position=2.2;song.playing=false;
    WaitStatus(client,song,"online");
    Check(song.lyrics==snapshot&&song.position==2.2&&searches==1&&captions==1,"paused cache keeps exact playback");
    auto plain=Sample(L"plain");WaitStatus(client,plain,"online");
    Check(plain.lyrics&&plain.lyrics->at(0).words.empty(),"plain lyrics have no words");
    song.playing=true;song.position=.1;WaitStatus(client,song,"online");
    Check(song.lyrics==snapshot&&song.position==.1&&searches==2&&captions==2,"cached reuse across tracks");
    auto missing=Sample(L"missing");WaitStatus(client,missing,"nomatch");
    Check(!missing.lyrics&&searches==3&&captions==2,"covers and live versions rejected");
    auto empty=Sample(L"empty");WaitStatus(client,empty,"nomatch");Check(!empty.lyrics,"no published text is no match");
    auto offline=Sample(L"offline");WaitStatus(client,offline,"offline");
    auto failed=Sample(L"status");WaitStatus(client,failed,"offline");
    int before=searches;
    for(int i=0;i<12;++i)Check(std::string_view(client.Apply(failed))=="offline"&&!failed.lyrics,"cached failure");
    Check(searches==before,"offline backoff prevents a search storm");
    auto block=Sample(L"blocked");client.Apply(block);Await([]{return slowSearch.load();},"blocked catalog began");
    WaitStatus(client,song,"online");Await([]{return cancelledSearch.load()!=0;},"stale search discarded");
    Check(song.lyrics==snapshot,"in-flight search cannot replace a cached selection");
    auto slow=Sample(L"delayed");client.Apply(slow);Await([]{return slowCaption.load();},"delayed caption began");
    WaitStatus(client,plain,"online");Await([]{return cancelledCaption.load()!=0;},"stale caption discarded");
    WaitStatus(client,plain,"online");
    Check(plain.lyrics&&plain.lyrics->front().words.empty(),"late YRC cannot replace new LRC");
    slowSearch=false;
    const auto cancelBefore=cancelledSearch.load();
    client.Apply(block);Await([]{return slowSearch.load();},"second blocked search began");
    block.playing=false;
    Check(std::string_view(client.Apply(block))=="waiting","pause suppresses pending search");
    Await([&]{return cancelledSearch.load()>cancelBefore;},"pause cancelled in-flight search");
    const auto pausedCalls=searches.load();
    for(int i=0;i<10;++i)client.Apply(block);
    Check(searches==pausedCalls,"paused lookup stays idle");
    auto thumb=Sample(L"thumb");thumb.positionKnown=false;thumb.position=0;
    WaitStatus(client,thumb,"timing");
    Check(client.Matched()&&client.Duration()==150&&!thumb.lyrics,"untimed selection returns only a verifiable match");
    Await([&]{client.Apply(thumb);return !thumb.artwork.empty();},"artwork published");
    Check(thumb.artwork=="data:image/png;base64,"+pixel&&covers==1,"bounded image becomes an in-memory thumbnail");
    thumb.artwork="provided";thumb.positionKnown=true;
    WaitStatus(client,thumb,"online");
    Check(thumb.artwork=="provided"&&thumb.lyrics&&covers==1,"native media artwork takes priority");
    auto existing=Sample(L"already");existing.artwork="original";WaitStatus(client,existing,"online");
    Check(existing.artwork=="original"&&covers==1,"no fetch for existing artwork");
    auto slowCover=Sample(L"slowthumb");WaitStatus(client,slowCover,"online");
    Await([]{return covers==2;},"delayed cover started separately");
    auto selected=Sample(L"second");WaitStatus(client,selected,"online");
    Await([]{return cancelledCover==1;},"skip cancels pending cover");
    Check(selected.artwork.empty()&&selected.lyrics,"no cross-track contamination");
    client.Clear();
    Check(!client.Matched()&&client.Duration()==0,"clear removes active match and duration");
    const auto old=searches.load();
    for(int i=0;i<14;++i){auto item=Sample(std::to_wstring(i));WaitStatus(client,item,"online");}
    WaitStatus(client,song,"online");
    Check(searches==old+15,"bounded cache evicts oldest track");
    client.Clear();
    Check(forbidden==0,"no other service or unexpected parameters");
}
}
int main(){
    try{Parsing();Requests();}
    catch(const std::exception& e){std::cerr<<"FAIL: "<<e.what()<<" mock calls="<<mock::searches<<"/"<<mock::captions
        <<" invalid="<<mock::forbidden<<"\n";return 1;}
    std::cout<<"PASS: only mock NetEase search/text, exact edition, YRC/LRC, invalid input, pause, seek, no match, "
             <<"offline, late results and cache eviction.\n";
}

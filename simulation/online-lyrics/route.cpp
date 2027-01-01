// The production catalog and request policy build each request. An in-process
// mock supplies all responses. No player, audio service, user file or account.
#include "apps/shell/external_lyrics.cpp"
#include "apps/shell/ypm_netease.cpp"
#include <iostream>
#include <stdexcept>

namespace {
using namespace lume;
using namespace lume::music::auth;
void Check(bool ok,const char* what) {if(!ok)throw std::runtime_error(what);}
const std::string SearchUrl="https://interfacepc.music.163.com/eapi/cloudsearch/pc";
const std::string TextUrl="https://interfacepc.music.163.com/eapi/song/lyric/v1";
HttpResponse ReplyFixture(Json body){
    HttpResponse result;result.status=200;result.body=body.dump();result.contentType="application/json";
    return result;
}
Json Item(int id,std::string name,std::string second,int length){
    const auto pic="https://p2.music.126.net/fixture/"+std::to_string(id)+".png";
    return {{"id",id},{"name",name},{"dt",length},{"al",{{"picUrl",pic}}},{"ar",Json::array({Json{{"name",u8"艺人B"}},Json{{"name",second}}})}};
}
void Test(){
    const shell::Request request{"fake",L"测试标题",L"艺人A / 艺人B",115,1};
    const Cancelled cancel=[]{return false;};
    const auto searchReply=ReplyFixture(Json{{"code",200},{"result",{
      {"songCount",4},{"songs",Json::array({
        Item(501,u8"测试标题 (Live)",u8"艺人A",115000),
        Item(502,u8"测试标题",u8"艺人C",115000),
        Item(503,u8"测试标题",u8"艺人A",148000),
        Item(504,u8"测试标题",u8"艺人A",115000)
      })}
    }}});
    int searches=0,texts=0,unknown=0;
    const Exchange respond=[&](const HttpRequest& r,const Cancelled&){
        Check(r.provider==Provider::Netease&&r.method=="POST"&&ValidHttpRequest(r),"fixed HTTP policy");
        Check(!r.body.empty()&&r.maxResponse>0,"empty request envelope");
        if(r.url==SearchUrl){++searches;return searchReply;}
        if(r.url==TextUrl){
            ++texts;
            auto other=r;other.url="https://interfacepc.music.163.com/eapi/song/lyric";
            Check(!ValidHttpRequest(other),"regressed old route");
            return ReplyFixture(Json{{"code",200},{"yrc",{{"lyric",u8"[1000,2000](1000,1000,0)测试(2000,1000,0)内容"}}}});
        }
        ++unknown;throw std::runtime_error("unexpected transport");
    };
    // Verify the normalized output of the production catalog independently.
    const auto page=music::online::Execute(Provider::Netease,"search",{{"query",u8"测试标题 艺人A 艺人B"},{"limit",10}},nullptr,cancel,respond);
    Check(page.at("tracks").size()==4&&page["tracks"][3]["id"]=="netease:504"&&
        page["tracks"][3]["artist"]==u8"艺人B, 艺人A"&&page["tracks"][3]["duration"]==115,"normalized track and milliseconds");
    const auto match=shell::Match(page,request);
    Check(match&&shell::ypm::CatalogId(match->id)=="504","artist/version match and numeric ID");
    shell::Candidate selected;
    const auto lines=shell::LookupText(request,cancel,respond,&selected);
    Check(lines.size()==1&&lines.front().words.size()==2,"word timing through catalog");
    Check(selected.artwork=="https://p2.music.126.net/fixture/504.png","thumbnail belongs to the exact recording");
    Check(searches==2&&texts==1&&!unknown,"unexpected extra HTTP route");
    Check(shell::LookupText(request,[]{return true;},respond).empty()&&searches==2&&texts==1,"cancel before lookup");
    unsigned calls=0;
    const std::string png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    HttpResponse image;image.status=200;image.body=Unbase64(png);image.contentType="image/png";
    const Exchange thumbnail=[&](const HttpRequest&r,const Cancelled& stop){
        ++calls;
        Check(!stop()&&r.url==selected.artwork+"?param=128y128"&&ValidHttpRequest(r)&&r.provider==Provider::Netease&&
               r.maxResponse==128*1024&&r.method=="GET"&&r.body.empty()&&r.headers.empty(),"image request policy");
        return image;
    };
    using shell::ypm::RequestCover;
    Check(RequestCover(selected.artwork,cancel,thumbnail)=="data:image/png;base64,"+png&&calls==1,"native PNG data URL");
    for(const auto* url:{"http://p1.music.126.net/a.jpg","https://example.invalid/a.jpg","https://p1.music.126.net.evil.invalid/a.png",
                         "https://p8.music.126.net/a.jpg","https://p2.music.126.net/../a.png","https://p1.music.126.net/track.mp3",
                         "https://y.gtimg.cn/a.png","file:///C:/a.png","https://p1.music.126.net/%2E%2E/a.png"})
        Check(RequestCover(url,cancel,thumbnail).empty()&&calls==1,"rejected URL before transport");
    Check(RequestCover(selected.artwork,[]{return true;},thumbnail).empty()&&calls==1,"cancelled cover");
    image.status=302;image.location="https://p1.music.126.net/other.png";
    Check(RequestCover(selected.artwork,cancel,thumbnail).empty()&&calls==2,"no redirects");
    image.status=200;
    Check(RequestCover(selected.artwork,cancel,thumbnail).empty()&&calls==3,"unexpected Location rejected");
    image.location.clear();
    // The provider sometimes mislabels thumbnails. Only permitted image MIME
    // types reach the pinned decoder, and bytes determine the exported type.
    const auto original=image.body;
    for(const auto* mime:{"image/jpeg","image/jpg","IMAGE/JPEG; charset=binary"}){
        image.contentType=mime;
        Check(RequestCover(selected.artwork,cancel,thumbnail)=="data:image/png;base64,"+png,
              "mislabeled PNG preserves the exact decoded format and full payload");
    }
    for(const auto* mime:{"text/html","application/octet-stream","image/gif","image/png+zip",""}){
        image.contentType=mime;
        Check(RequestCover(selected.artwork,cancel,thumbnail).empty(),"non-permitted MIME rejected even with valid bytes");
    }
    image.contentType="image/jpeg";
    image.body="not an image";
    Check(RequestCover(selected.artwork,cancel,thumbnail).empty(),"image MIME alone cannot qualify arbitrary bytes");
    image.body=original.substr(0,24);
    Check(RequestCover(selected.artwork,cancel,thumbnail).empty(),"truncated PNG with JPEG label rejected");
    image.body=std::string("\xff\xd8\xff",3)+std::string(40,'x');
    Check(RequestCover(selected.artwork,cancel,thumbnail).empty(),"JPEG prefix alone is insufficient");
    image.body=original;
    image.contentType="image/png";image.body[16]=1;
    Check(RequestCover(selected.artwork,cancel,thumbnail).empty(),"bad dimensions");
    image.body=std::string(128*1024+1,'x');
    Check(RequestCover(selected.artwork,cancel,thumbnail).empty(),"cover byte budget");
}
}
int main(){
    try {Test();std::cout<<"PASS: offline production search and lyric v1 with real ValidHttpRequest, scoped ID, two artists, timing, cover policy, image bounds, cancellation.\n";}
    catch(const std::exception& e){std::cerr<<"FAIL: "<<e.what()<<'\n';return 2;}
}

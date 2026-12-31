// Adapted from lymzzyh/ypm-plugin-netease v1.3.3, index.js (MIT).
// See licenses/ypm-netease-{LICENSE.txt,SOURCES.md}.
#include "apps/shell/ypm_netease.h"
#include "platform/windows/music_providers/catalog_requests.h"
#include "core/music/music_online_lyrics.h"
#include <algorithm>
#include <cmath>
#include <stdexcept>
#include <utility>
#include <windows.h>
#include <wincodec.h>
#include <wrl/client.h>
#include <wincrypt.h>
#ifdef _MSC_VER
#pragma comment(lib,"ole32.lib")
#pragma comment(lib,"windowscodecs.lib")
#pragma comment(lib,"crypt32.lib")
#endif

namespace lume::shell::ypm {
namespace {
constexpr std::size_t CoverBytes=128*1024;
// Pin the decoder before opening untrusted bytes and check dimensions before
// allocation. Reject a malformed or truncated response on the worker thread.
bool ValidCover(std::string& data,bool png) {
    using Microsoft::WRL::ComPtr;
    if(data.size()<8||data.size()>CoverBytes)return false;
    if(png?data.compare(0,8,"\x89PNG\r\n\x1a\n")!=0:data.compare(0,3,"\xff\xd8\xff")!=0)return false;
    const auto com=CoInitializeEx(nullptr,COINIT_MULTITHREADED);
    if(FAILED(com)&&com!=RPC_E_CHANGED_MODE)return false;
    struct ScopedCom{bool release;~ScopedCom(){if(release)CoUninitialize();}} guard{SUCCEEDED(com)};
    ComPtr<IWICImagingFactory> factory;
    ComPtr<IWICStream> stream;
    ComPtr<IWICBitmapDecoder> decoder;
    ComPtr<IWICBitmapFrameDecode> frame;
    ComPtr<IWICFormatConverter> rgba;
    UINT width=0,height=0,count=0;
    if(FAILED(CoCreateInstance(CLSID_WICImagingFactory,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(factory.GetAddressOf())))||
       FAILED(factory->CreateStream(&stream))||
       FAILED(stream->InitializeFromMemory(reinterpret_cast<BYTE*>(data.data()),static_cast<DWORD>(data.size())))||
       FAILED(factory->CreateDecoder(png?GUID_ContainerFormatPng:GUID_ContainerFormatJpeg,&GUID_VendorMicrosoft,&decoder))||
       FAILED(decoder->Initialize(stream.Get(),WICDecodeMetadataCacheOnDemand))||
       FAILED(decoder->GetFrameCount(&count))||count!=1||FAILED(decoder->GetFrame(0,&frame))||
       FAILED(frame->GetSize(&width,&height))||!width||!height||width>512||height>512||
       width*height>256u*256u||FAILED(factory->CreateFormatConverter(&rgba))||
       FAILED(rgba->Initialize(frame.Get(),GUID_WICPixelFormat32bppPBGRA,WICBitmapDitherTypeNone,nullptr,0,WICBitmapPaletteTypeCustom)))return false;
    std::vector<BYTE> pixels(width*height*4);
    return SUCCEEDED(rgba->CopyPixels(nullptr,width*4,static_cast<UINT>(pixels.size()),pixels.data()));
}
}
std::string RequestCover(const std::string& url,const music::auth::Cancelled& cancel,
                         const music::auth::Exchange& exchange){
    using namespace music::auth;
    try{
        if(!exchange||url.empty()||!PublicImageUrl(url))return {};
        const auto slash=url.find('/',8);
        if(slash==std::string::npos)return {};
        const auto host=url.substr(8,slash-8);
        if(host!="p1.music.126.net"&&host!="p2.music.126.net"&&host!="p3.music.126.net"&&host!="p4.music.126.net")return {};
        const auto path=url.substr(0,url.find('?'));
        const auto file=path.substr(slash+1);
        if(file.empty()||file.size()>1024||file.front()=='/'||file.find("..")!=file.npos||
           file.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789/_=-.")!=file.npos)return {};
        const auto suffix=file.find_last_of('.');
        if(suffix==file.npos)return {};
        auto ext=file.substr(suffix);
        for(auto& c:ext)if(c>='A'&&c<='Z')c=static_cast<char>(c+32);
        if(ext!=".jpg"&&ext!=".jpeg"&&ext!=".png")return {};
        const HttpRequest request{Provider::Netease,"GET",path+"?param=128y128",{}, {},CoverBytes};
        if(!ValidHttpRequest(request))return {};
        const auto until=GetTickCount64()+4500;
        const auto stopped=[&]{return GetTickCount64()>=until||(cancel&&cancel());};
        if(stopped())return {};
        auto response=exchange(request,stopped);
        if(stopped()||response.status!=200||!response.location.empty())return {};
        auto mime=response.contentType.substr(0,response.contentType.find(';'));
        for(auto& c:mime)if(c>='A'&&c<='Z')c=static_cast<char>(c+32);
        // NetEase's thumbnail service sometimes labels a PNG as image/jpg.
        // Trust only a permitted image response, then verify its actual format
        // with the pinned WIC decoder and emit the matching data URI.
        if(mime!="image/png"&&mime!="image/jpeg"&&mime!="image/jpg")return {};
        const bool png=response.body.compare(0,8,"\x89PNG\r\n\x1a\n",8)==0;
        if(!ValidCover(response.body,png)||stopped())return {};
        mime=png?"image/png":"image/jpeg";
        DWORD count=0;
        const auto n=static_cast<DWORD>(response.body.size());
        const auto* bytes=reinterpret_cast<const BYTE*>(response.body.data());
        constexpr DWORD flags=CRYPT_STRING_BASE64|CRYPT_STRING_NOCRLF;
        if(!CryptBinaryToStringA(bytes,n,flags,nullptr,&count)||!count)return {};
        std::string encoded(count,'\0');
        if(!CryptBinaryToStringA(bytes,n,flags,encoded.data(),&count)||stopped())return {};
        encoded.resize(count);
        return "data:"+mime+";base64,"+encoded;
    }catch(...){return {};}
}
std::string_view CatalogId(std::string_view id) noexcept {
    constexpr std::string_view prefix="netease:";
    if(id.substr(0,prefix.size())==prefix)id.remove_prefix(prefix.size());
    return id.empty()||id.size()>16||id.front()=='0'||
           id.find_first_not_of("0123456789")!=id.npos?std::string_view{}:id;
}
Json RequestLyrics(const std::string& id,const music::auth::Cancelled& cancel,
                   const music::auth::Exchange& exchange) {
    const auto raw=CatalogId(id);
    if(raw.empty()||!exchange)throw std::runtime_error("invalid track");
    if(cancel&&cancel())throw std::runtime_error("cancelled");
    Json anonymous=Json::object();
    // Match the desktop provider's allowlisted v1 text request, including
    // word-level timestamps when available. No audio or account request.
    auto data=music::auth::NeteaseCatalogRequest("/api/song/lyric/v1",
        {{"id",std::string(raw)},{"cp",false},{"tv",0},{"lv",0},{"rv",0},
         {"kv",0},{"yv",0},{"ytv",0},{"yrv",0}},
        false,anonymous,cancel,exchange);
    if(!data.is_object()||!data.contains("code")||(data["code"]!=200&&data["code"]!="200"))
        throw std::runtime_error("lyrics unavailable");
    return data;
}
namespace {
std::string LyricText(const Json& j,const char* field){
    auto it=j.find(field);
    if(it==j.end())return {};
    const auto* raw=&*it;
    if(raw->is_object()&&raw->contains("lyric"))raw=&raw->at("lyric");
    if(!raw->is_string())return {};
    const auto& s=raw->get_ref<const std::string&>();
    return s.size()<=music::kLyricsMaxFileBytes?s:std::string{};
}
bool Placeholder(const std::string& s){
    return s.empty()||s=="暂无歌词"||s=="无歌词"||s=="纯音乐"||s=="纯音乐，请欣赏"||s=="纯音乐请欣赏";
}
// Duplicate YRC starts can represent pieces of a single line. Merge in
// source order and never invent timestamps for incomplete word data.
music::LocalLyricsResult Merge(music::LocalLyricsResult parsed){
    if(!parsed.error.empty()||parsed.lines.empty())return {};
    auto& lines=parsed.lines;
    std::size_t count=0;bool found=false;
    for(std::size_t i=0;i<lines.size();++i){
        auto& row=lines[i];
        found=found||!Placeholder(row.fullText);
        if(count&&row.startTime==lines[count-1].startTime){
            auto& prev=lines[count-1];
            if(prev.fullText.size()+row.fullText.size()>music::kLyricsMaxLineBytes)return {};
            prev.fullText+=row.fullText;
            prev.endTime=std::max(prev.endTime,row.endTime);
            if(prev.words.empty()||row.words.empty()||row.words.front().startTime<prev.words.back().startTime)
                prev.words.clear();
            else prev.words.insert(prev.words.end(),row.words.begin(),row.words.end());
        }else{
            if(count!=i)lines[count]=std::move(row);
            ++count;
        }
    }
    lines.resize(count);
    if(!found||!music::ValidateLyrics(lines))return {};
    return parsed;
}
// BrimDeck.Core/Lyrics.cs, ParseYrc and FindNeteaseId (Apache-2.0).
// Some word-timed replies also contain plain, timestamped rows. Keep those
// rows between the words, with YRC taking precedence at the same timestamp.
music::LocalLyricsResult WordTimed(const std::string& raw,double duration){
    auto timed=music::ParseTimedLyrics(music::LyricFormat::Yrc,raw,{},duration);
    if(!timed.error.empty())return {};
    if(raw.find(':')!=raw.npos){
        auto plain=music::ParseLrc(raw,duration);
        auto& rows=timed.lines;
        const auto count=rows.size();
        for(auto& line:plain.lines){
            const auto end=rows.begin()+static_cast<std::ptrdiff_t>(count);
            const auto next=std::lower_bound(rows.begin(),end,line.startTime,
                [](const auto& row,double time){return row.startTime<time;});
            if(next!=end){
                if(next->startTime==line.startTime)continue;
                line.endTime=std::min(line.endTime,next->startTime);
                if(!line.words.empty()&&line.words.back().endTime>line.endTime)line.words.clear();
            }
            if(rows.size()>=music::kLyricsMaxLines)return {};
            rows.push_back(std::move(line));
        }
        if(rows.size()>count)std::inplace_merge(rows.begin(),rows.begin()+static_cast<std::ptrdiff_t>(count),
            rows.end(),[](const auto& a,const auto& b){return a.startTime<b.startTime;});
    }
    return Merge(std::move(timed));
}
}
music::LocalLyricsResult Parse(const Json& data,double duration){
    if(!data.is_object()||!std::isfinite(duration)||duration<0)return {};
    if(data.contains("code")&&data["code"]!=200&&data["code"]!="200")return {};
    for(auto field:{"nolyric","uncollected","pureMusic"})if(data.contains(field)&&data[field]==true)return {};
    for(auto field:{"yrc","klyric"}){
        const auto text=LyricText(data,field);
        if(text.empty())continue;
        auto result=WordTimed(text,duration);
        if(!result.lines.empty())return result;
    }
    return Merge(music::ParseLrc(LyricText(data,"lrc"),duration));
}
}

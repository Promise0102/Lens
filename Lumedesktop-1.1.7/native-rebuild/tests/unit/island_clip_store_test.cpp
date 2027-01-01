// Legacy schema 1 writer/reader vs. Rust codec, using only synthetic files.
// No input hooks, clipboard access, UI or application profile.
#include "platform/windows/dynamic_island/island_tools_data.h"
#include "platform/windows/text_util.h"
#include "vendor/nlohmann/json.hpp"
#include <wincrypt.h>
#include <objbase.h>
#include <cstring>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <unordered_set>

namespace {
using namespace lume::platform::windows;
using Json=nlohmann::json;
using Path=std::filesystem::path;
using Bytes=std::vector<unsigned char>;
void Check(bool ok,const char* msg){if(!ok)throw std::runtime_error(msg);}
Bytes Protect(const Bytes& bytes,bool decrypt){
    DATA_BLOB in{static_cast<DWORD>(bytes.size()),const_cast<BYTE*>(bytes.data())},out{};
    const auto ok=decrypt
        ? CryptUnprotectData(&in,nullptr,nullptr,nullptr,nullptr,CRYPTPROTECT_UI_FORBIDDEN,&out)
        : CryptProtectData(&in,L"Lume island tools",nullptr,nullptr,nullptr,CRYPTPROTECT_UI_FORBIDDEN,&out);
    Check(ok!=FALSE,"test DPAPI operation failed");
    Bytes result(out.pbData,out.pbData+out.cbData);
    SecureZeroMemory(out.pbData,out.cbData);LocalFree(out.pbData);
    return result;
}
void Write(const Path& file,const Bytes& bytes){
    std::ofstream out(file,std::ios::binary);
    Check(!!out.write(reinterpret_cast<const char*>(bytes.data()),static_cast<std::streamsize>(bytes.size())),"fixture write failed");
}
Bytes Read(const Path& file){
    std::ifstream in(file,std::ios::binary);
    Check(!!in,"fixture read failed");
    return {std::istreambuf_iterator<char>(in),{}};
}
Json Entry(unsigned kind,const std::string& label){
    return Json{{"kind",kind},{"text",label},{"effect",1},{"imageType",0},{"files",Json::array()},{"image",Json::binary({})}};
}
void CheckSchema(const Path& root){
    const Path file=root/L"legacy.dat";
    const Path staged=root/L"fixture.txt";
    Write(staged,{42});
    Json first=Entry(0,u8"示例 😀");first["id"]=7;
    Json paths=Entry(1,"");paths["id"]=7;paths["files"]={lume::text::Utf8(staged.wstring())};paths["effect"]=2;
    Json invalid=Entry(0,"bad");invalid["kind"]="invalid";
    Json image=Entry(2,"");image["image"]=Json::binary({1,2,3});
    Json value={{"schema",1},{"files",{lume::text::Utf8(staged.wstring()),lume::text::Utf8(staged.wstring())}},
                {"history",{first,invalid,paths,image,Entry(0,"last")}}};
    Write(file,Protect(Json::to_cbor(value),false));
    {
        IslandToolsData data(file);
        Check(data.history.size()==3&&data.history.front()->text==L"示例 😀"&&data.history.back()->text==L"last",
              "invalid rows must not discard their valid neighbors");
        const auto& row=*data.history[1];
        Check(row.files.size()==1&&row.files[0]==staged.wstring()&&row.effect==2&&data.files==row.files,"file rows and stash");
        std::unordered_set<std::uint64_t> ids;
        for(const auto& clip:data.history)Check(clip->id&&ids.insert(clip->id).second,"stable ID migration");
        data.Flush();
    }
    const auto clear=Protect(Read(file),true);
    const auto saved=Json::from_cbor(clear);
    Check(saved.at("schema")==1&&saved.at("history").size()==3&&saved.at("history").at(0)==first,"old reader accepts new writer");
    Check(saved.at("history").at(1).at("files")==paths["files"]&&saved.at("files")==paths["files"],"stash survives restart");
    Check(clear==Json::to_cbor(saved),"normalized schema 1 output remains byte-compatible");
    {
        IslandToolsData again(file);
        again.ApplyPreferences(true,true,1);
        again.Flush();
        Check(again.history.size()==1&&again.history[0]->id==7,"lowered limit retained most recent entry");
    }
    auto truncated=clear;truncated.pop_back();
    for(const auto& broken:{Protect(truncated,false),Bytes{1,2,3,4}}){
        Write(file,broken);
        {IslandToolsData bad(file);Check(bad.history.empty()&&bad.files.empty(),"reject incomplete envelope");}
        Check(Read(file)==broken,"never rewrite unreadable files on load");
    }
    std::filesystem::remove(file);std::filesystem::remove(staged);
}
void CheckImage(const Path& root){
    const auto file=root/L"image.dat",images=root/L"image.dat.images";
    BITMAPINFOHEADER h{};h.biSize=sizeof(h);h.biWidth=4;h.biHeight=-4;h.biPlanes=1;h.biBitCount=32;h.biSizeImage=64;
    Bytes bmp(sizeof(h)+h.biSizeImage,0x7f);std::memcpy(bmp.data(),&h,sizeof(h));
    auto image=Entry(2,"");image["image"]=Json::binary(bmp);
    Json legacy={{"schema",1},{"history",{image}},{"files",Json::array()}};
    const auto original=Protect(Json::to_cbor(legacy),false);
    Write(file,original);
    Write(images,{1}); // A regular file blocks directory creation.
    std::uint64_t id=0;
    {
        IslandToolsData data(file);data.Flush();
        Check(data.history.size()==1&&data.history.front()->ImageData()==bmp,"pending image still readable");
        id=data.history.front()->id;
        Check(Read(file)==original,"failed sidecar write preserves old archive");
        Check(std::filesystem::remove(images),"remove fixture blocker");
        data.Changed();data.Flush();
    }
    const auto sidecar=images/(std::to_wstring(id)+L".bin");
    Check(Protect(Read(sidecar),true)==bmp,"pending retry writes encrypted image");
    const auto plain=Protect(Read(file),true);
    const auto saved=Json::from_cbor(plain);
    const auto& row=saved.at("history").at(0);
    Check(row.at("image").get_binary().empty()&&row.at("thumb").is_binary()&&row.at("imageBytes")==bmp.size()&&
          row.at("imageWidth")==4&&row.at("imageHeight")==4&&row.at("imageHash").is_number_unsigned(),"schema 1 thumbnail metadata");
    Check(plain==Json::to_cbor(saved),"legacy sidecar reader re-encodes identical bytes");
    {
        IslandToolsData again(file);const auto clip=again.FindClip(id);
        Check(clip&&clip->thumbnail&&clip->image.empty()&&clip->ImageData()==bmp,"lazy image restart");
        Check(again.RemoveClip(id),"remove by stable ID");again.Flush();
    }
    Check(!std::filesystem::exists(sidecar),"unreferenced sidecar collected");
    std::filesystem::remove(file);std::filesystem::remove(images);
}
}
int main(){
    if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 2;
    try{
        const auto root=std::filesystem::temp_directory_path()/(L"LensClipStore-"+std::to_wstring(GetCurrentProcessId())+
            L"-"+std::to_wstring(GetTickCount64()));
        Check(std::filesystem::create_directory(root),"expected clean fixture directory");
        CheckSchema(root);CheckImage(root);
        Check(std::filesystem::remove(root),"fixture cleanup");
        std::cout<<"PASS: schema 1, DPAPI, malformed rows, migration, stash, limits, sidecars and retry\n";
    }catch(const std::exception& e){std::cerr<<e.what()<<'\n';CoUninitialize();return 1;}
    CoUninitialize();return 0;
}

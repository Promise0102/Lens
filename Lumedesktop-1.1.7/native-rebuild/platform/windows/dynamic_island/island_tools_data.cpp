#include "platform/windows/dynamic_island/island_clip_store.h"
#include "platform/windows/text_util.h"
#include "vendor/nlohmann/json.hpp"
#include <shellapi.h>
#include <shlobj.h>
#include <wincrypt.h>
#include <wincodec.h>
#include <wrl/client.h>
#include <algorithm>
#include <condition_variable>
#include <cstring>
#include <fstream>
#include <mutex>
#include <thread>
#include <unordered_map>
#include <unordered_set>

namespace lume::platform::windows {
namespace {
using Microsoft::WRL::ComPtr;
namespace policy=clip_store;
const auto& MaxImage=policy::lens_clip_max_image;
const auto& DiskLimit=policy::lens_clip_disk_limit;
UINT PngFormat(){static const auto format=RegisterClipboardFormatW(L"PNG");return format;}
UINT EffectFormat(){static const auto format=RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT);return format;}
struct ClipboardLease { bool open=false; ~ClipboardLease(){if(open)CloseClipboard();} };
std::vector<unsigned char> ClipboardBytes(UINT format){
    const auto handle=GetClipboardData(format);const auto size=handle?GlobalSize(handle):0;
    if(!size||size>MaxImage)return {};
    const auto* bytes=static_cast<const unsigned char*>(GlobalLock(handle));if(!bytes)return {};
    std::vector<unsigned char> result(bytes,bytes+size);GlobalUnlock(handle);return result;
}
bool Data(UINT format,const void* bytes,std::size_t size){
    if(!format||!size||size>MaxImage)return false;
    const auto block=GlobalAlloc(GMEM_MOVEABLE|GMEM_ZEROINIT,size);if(!block)return false;
    auto* dest=GlobalLock(block);if(!dest){GlobalFree(block);return false;}
    std::memcpy(dest,bytes,size);GlobalUnlock(block);
    if(SetClipboardData(format,block))return true;
    GlobalFree(block);return false;
}
bool ImageFrame(const std::vector<unsigned char>& image,IslandClip::ImageType type,ComPtr<IWICImagingFactory>& factory,ComPtr<IWICBitmapFrameDecode>& frame){
    if(image.empty()||image.size()>MaxImage)return false;
    if(FAILED(CoCreateInstance(CLSID_WICImagingFactory,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&factory))))return false;
    std::vector<unsigned char> bmp;
    const unsigned char* encoded=image.data();std::size_t size=image.size();
    if(type!=IslandClip::ImageType::Png){
        if(size<sizeof(BITMAPINFOHEADER))return false;
        BITMAPINFOHEADER header{};std::memcpy(&header,encoded,sizeof(header));
        if(header.biSize<40||header.biSize>124||header.biSize>size||header.biPlanes!=1||header.biWidth<=0||!header.biHeight||header.biHeight==LONG_MIN||
           (header.biBitCount!=1&&header.biBitCount!=4&&header.biBitCount!=8&&header.biBitCount!=16&&header.biBitCount!=24&&header.biBitCount!=32))return false;
        const auto colors=header.biClrUsed?header.biClrUsed:(header.biBitCount<=8?1u<<header.biBitCount:0);
        const std::size_t masks=header.biSize==40?(header.biCompression==BI_BITFIELDS?12:header.biCompression==6?16:0):0;
        const std::size_t offset=header.biSize+masks+static_cast<std::size_t>(colors)*4;
        if(offset>=size)return false;
        BITMAPFILEHEADER file{};file.bfType=0x4d42;file.bfSize=static_cast<DWORD>(size+sizeof(file));file.bfOffBits=static_cast<DWORD>(offset+sizeof(file));
        bmp.resize(sizeof(file)+size);std::memcpy(bmp.data(),&file,sizeof(file));std::memcpy(bmp.data()+sizeof(file),encoded,size);
        encoded=bmp.data();size=bmp.size();
    }
    ComPtr<IStream> stream;
    const auto memory=GlobalAlloc(GMEM_MOVEABLE,size);if(!memory)return false;
    auto* data=GlobalLock(memory);if(!data){GlobalFree(memory);return false;}
    std::memcpy(data,encoded,size);GlobalUnlock(memory);
    if(FAILED(CreateStreamOnHGlobal(memory,TRUE,&stream))){GlobalFree(memory);return false;}
    ComPtr<IWICBitmapDecoder> decoder;
    if(FAILED(factory->CreateDecoderFromStream(stream.Get(),nullptr,WICDecodeMetadataCacheOnLoad,&decoder))||FAILED(decoder->GetFrame(0,&frame)))return false;
    UINT width=0,height=0;
    return SUCCEEDED(frame->GetSize(&width,&height))&&width&&height&&width<=16384&&height<=16384&&static_cast<std::uint64_t>(width)*height<=MaxImage/4;
}
bool Thumbnail(IslandClip& clip){
    ComPtr<IWICImagingFactory> factory;ComPtr<IWICBitmapFrameDecode> frame;
    if(!ImageFrame(clip.image,clip.imageType,factory,frame))return false;
    frame->GetSize(&clip.imageWidth,&clip.imageHeight);
    const float scale=std::min(64.f/clip.imageWidth,64.f/clip.imageHeight);
    const UINT width=std::max(1u,static_cast<UINT>(clip.imageWidth*scale)),height=std::max(1u,static_cast<UINT>(clip.imageHeight*scale));
    ComPtr<IWICBitmapScaler> scaler;ComPtr<IWICFormatConverter> converter;
    if(FAILED(factory->CreateBitmapScaler(&scaler))||FAILED(scaler->Initialize(frame.Get(),width,height,WICBitmapInterpolationModeFant))||
       FAILED(factory->CreateFormatConverter(&converter))||FAILED(converter->Initialize(scaler.Get(),GUID_WICPixelFormat32bppPBGRA,WICBitmapDitherTypeNone,nullptr,0,WICBitmapPaletteTypeCustom)))return false;
    auto bitmap=std::make_shared<WidgetBitmap>();bitmap->width=width;bitmap->height=height;bitmap->pixels.resize(static_cast<std::size_t>(width)*height);
    if(FAILED(converter->CopyPixels(nullptr,width*4,static_cast<UINT>(bitmap->pixels.size()*4),reinterpret_cast<BYTE*>(bitmap->pixels.data()))))return false;
    clip.thumbnail=std::move(bitmap);return true;
}
std::vector<unsigned char> PngDib(const std::vector<unsigned char>& png){
    ComPtr<IWICImagingFactory> factory;ComPtr<IWICBitmapFrameDecode> frame;
    if(!ImageFrame(png,IslandClip::ImageType::Png,factory,frame))return {};
    UINT width=0,height=0;frame->GetSize(&width,&height);
    if(static_cast<std::uint64_t>(width)*height*4+sizeof(BITMAPV5HEADER)>MaxImage)return {};
    ComPtr<IWICFormatConverter> converter;
    if(FAILED(factory->CreateFormatConverter(&converter))||FAILED(converter->Initialize(frame.Get(),GUID_WICPixelFormat32bppBGRA,WICBitmapDitherTypeNone,nullptr,0,WICBitmapPaletteTypeCustom)))return {};
    BITMAPV5HEADER header{};header.bV5Size=sizeof(header);header.bV5Width=width;header.bV5Height=-static_cast<LONG>(height);header.bV5Planes=1;header.bV5BitCount=32;
    header.bV5Compression=BI_BITFIELDS;header.bV5SizeImage=width*height*4;header.bV5RedMask=0x00ff0000;header.bV5GreenMask=0x0000ff00;
    header.bV5BlueMask=0x000000ff;header.bV5AlphaMask=0xff000000;header.bV5CSType=LCS_sRGB;
    std::vector<unsigned char> bytes(sizeof(header)+header.bV5SizeImage);std::memcpy(bytes.data(),&header,sizeof(header));
    if(FAILED(converter->CopyPixels(nullptr,width*4,header.bV5SizeImage,bytes.data()+sizeof(header))))return {};
    return bytes;
}
void SealImage(IslandClip& clip){
    if(clip.image.empty())return;
    clip.imageBytes=clip.image.size();
    clip.imageHash=policy::lens_clip_hash({clip.image.data(),clip.image.size()});
}
bool WriteProtected(const std::filesystem::path& file,const unsigned char* data,std::size_t size){
    DATA_BLOB source{static_cast<DWORD>(size),const_cast<BYTE*>(data)},encrypted{};
    if(!CryptProtectData(&source,L"Lume island tools",nullptr,nullptr,nullptr,CRYPTPROTECT_UI_FORBIDDEN,&encrypted))return false;
    struct Release{BYTE* p;~Release(){LocalFree(p);}}release{encrypted.pbData};
    std::error_code error;std::filesystem::create_directories(file.parent_path(),error);if(error)return false;
    const auto temporary=file.wstring()+L"."+std::to_wstring(GetCurrentProcessId())+L".tmp";
    HANDLE handle=CreateFileW(temporary.c_str(),GENERIC_WRITE,0,nullptr,CREATE_ALWAYS,FILE_ATTRIBUTE_NORMAL,nullptr);if(handle==INVALID_HANDLE_VALUE)return false;
    DWORD written=0;const bool ok=WriteFile(handle,encrypted.pbData,encrypted.cbData,&written,nullptr)&&written==encrypted.cbData&&FlushFileBuffers(handle);CloseHandle(handle);
    if(ok&&MoveFileExW(temporary.c_str(),file.c_str(),MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH))return true;
    DeleteFileW(temporary.c_str());return false;
}
// Hands the decrypted bytes to use(data,size) and wipes them afterwards.
template<class Use> bool ReadProtected(const std::filesystem::path& file,std::size_t limit,Use&& use){
    std::ifstream input(file,std::ios::binary|std::ios::ate);if(!input)return false;const auto length=input.tellg();
    if(length<=0||static_cast<std::uint64_t>(length)>limit)return false;
    std::vector<BYTE> bytes(static_cast<std::size_t>(length));input.seekg(0);if(!input.read(reinterpret_cast<char*>(bytes.data()),length))return false;
    DATA_BLOB source{static_cast<DWORD>(bytes.size()),bytes.data()},plain{};
    if(!CryptUnprotectData(&source,nullptr,nullptr,nullptr,nullptr,CRYPTPROTECT_UI_FORBIDDEN,&plain))return false;
    struct Release{BYTE* p;DWORD n;~Release(){SecureZeroMemory(p,n);LocalFree(p);}}release{plain.pbData,plain.cbData};
    if(plain.cbData>limit)return false;
    use(static_cast<const BYTE*>(plain.pbData),static_cast<std::size_t>(plain.cbData));return true;
}
// One encrypted file per image clip, so history images do not stay in RAM.
// The UI thread queues bytes; only the storage worker creates or deletes files.
struct ImageFiles {
    using Bytes=std::shared_ptr<const std::vector<unsigned char>>;
    std::filesystem::path folder;std::mutex mutex;
    std::unordered_map<std::uint64_t,Bytes> pending;
    std::size_t pendingBytes=0;
    explicit ImageFiles(std::filesystem::path value):folder(std::move(value)){}
    std::filesystem::path File(std::uint64_t id) const {return folder/(std::to_wstring(id)+L".bin");}
    bool Put(std::uint64_t id,std::vector<unsigned char>& bytes){
        std::lock_guard<std::mutex> lock(mutex);
        const auto found=pending.find(id);
        const auto oldSize=found==pending.end()?0:found->second->size();
        const auto retained=pendingBytes-oldSize;
        if(!policy::lens_clip_pending(retained,bytes.size()))return false;
        auto image=std::make_shared<const std::vector<unsigned char>>(std::move(bytes));
        const auto size=image->size();
        pending.insert_or_assign(id,std::move(image));
        pendingBytes=retained+size;
        return true;
    }
    void DiscardRemoved(const std::unordered_set<std::uint64_t>& keep){
        std::lock_guard<std::mutex> lock(mutex);
        for(auto it=pending.begin();it!=pending.end();){
            if(keep.count(it->first)){
                ++it;
                continue;
            }
            pendingBytes-=it->second->size();
            it=pending.erase(it);
        }
    }
    bool Waiting(std::uint64_t id){std::lock_guard<std::mutex> lock(mutex);return pending.count(id)!=0;}
    bool Has(std::uint64_t id){
        if(Waiting(id))return true;
        std::error_code error;return std::filesystem::is_regular_file(File(id),error);
    }
    std::vector<unsigned char> Get(std::uint64_t id){
        Bytes waiting;
        {std::lock_guard<std::mutex> lock(mutex);if(const auto found=pending.find(id);found!=pending.end())waiting=found->second;}
        if(waiting)return *waiting;
        std::vector<unsigned char> result;
        ReadProtected(File(id),MaxImage+65536,[&](const BYTE* data,std::size_t size){if(size<=MaxImage)result.assign(data,data+size);});
        return result;
    }
    void Write(std::uint64_t id){
        Bytes image;
        {
            std::lock_guard<std::mutex> lock(mutex);
            const auto found=pending.find(id);
            if(found==pending.end())return;
            image=found->second;
        }
        // Keep only the image actually being written alive outside the queue.
        if(!WriteProtected(File(id),image->data(),image->size()))return;
        std::lock_guard<std::mutex> lock(mutex);
        if(const auto found=pending.find(id);found!=pending.end()&&found->second==image){
            pendingBytes-=image->size();
            pending.erase(found);
        }
    }
    // Runs before writing this snapshot. All files present belong to earlier passes.
    void Collect(const std::unordered_set<std::uint64_t>& keep){
        std::error_code error;
        for(std::filesystem::directory_iterator it(folder,error),end;!error&&it!=end;it.increment(error)){
            const auto name=it->path().filename().wstring();
            std::uint64_t id=0;
            const auto file=policy::lens_clip_file(policy::View(name),&id);
            if(file==policy::File::Temporary||(file==policy::File::Image&&!keep.count(id)&&!Waiting(id)))
                DeleteFileW(it->path().c_str());
        }
    }
};
}
bool IslandClip::Same(const IslandClip& other) const {
    const auto a=policy::View(*this),b=policy::View(other);
    return policy::lens_clip_same(&a,&b);
}
std::vector<unsigned char> IslandClip::ImageData() const {return image.empty()&&loadImage?loadImage():image;}
IslandClipboardRead ReadIslandClipboard(HWND owner,IslandClip& output){
    ClipboardLease lease;lease.open=OpenClipboard(owner)!=FALSE;if(!lease.open)return IslandClipboardRead::Busy;
    static const UINT exclude=RegisterClipboardFormatW(L"ExcludeClipboardContentFromMonitorProcessing");
    static const UINT history=RegisterClipboardFormatW(L"CanIncludeInClipboardHistory");
    if(IsClipboardFormatAvailable(exclude))return IslandClipboardRead::Excluded;
    const auto flag=GetClipboardData(history);const auto* included=flag&&GlobalSize(flag)>=sizeof(DWORD)?static_cast<const DWORD*>(GlobalLock(flag)):nullptr;
    if(included){const bool skip=*included==0;GlobalUnlock(flag);if(skip)return IslandClipboardRead::Excluded;}
    IslandClip clip;
    if(IsClipboardFormatAvailable(CF_HDROP)){
        const auto drop=static_cast<HDROP>(GetClipboardData(CF_HDROP));const auto count=drop?DragQueryFileW(drop,0xffffffff,nullptr,0):0;
        if(!count||count>policy::lens_clip_max_files)return IslandClipboardRead::Unsupported;
        clip.kind=IslandClip::Kind::Files;
        for(UINT i=0;i<count;++i){
            const auto length=DragQueryFileW(drop,i,nullptr,0);if(!length||length>policy::lens_clip_max_path)return IslandClipboardRead::Unsupported;
            std::wstring path(length+1,L'\0');DragQueryFileW(drop,i,path.data(),length+1);path.resize(length);clip.files.push_back(std::move(path));
        }
        const auto handle=GetClipboardData(EffectFormat());const auto* effect=handle&&GlobalSize(handle)>=sizeof(DWORD)?static_cast<const DWORD*>(GlobalLock(handle)):nullptr;
        if(effect){clip.effect=(*effect&DROPEFFECT_MOVE)?DROPEFFECT_MOVE:DROPEFFECT_COPY;GlobalUnlock(handle);}
    }else{
        const std::pair<UINT,IslandClip::ImageType> formats[]{{PngFormat(),IslandClip::ImageType::Png},{CF_DIBV5,IslandClip::ImageType::DibV5},{CF_DIB,IslandClip::ImageType::Dib}};
        for(const auto& format:formats){
            if(!IsClipboardFormatAvailable(format.first))continue;
            clip.kind=IslandClip::Kind::Image;clip.imageType=format.second;clip.image=ClipboardBytes(format.first);
            if(!clip.image.empty()&&Thumbnail(clip)){SealImage(clip);break;}
            clip.image.clear();
        }
        if(clip.image.empty()){
            clip=IslandClip{};
            const auto handle=GetClipboardData(CF_UNICODETEXT);const auto count=handle?GlobalSize(handle)/sizeof(wchar_t):0;
            const auto* data=count?static_cast<const wchar_t*>(GlobalLock(handle)):nullptr;
            if(data){const auto limit=std::min(count,IslandTextLimit+1);const auto end=std::find(data,data+limit,L'\0');
                if(end!=data+limit)clip.text.assign(data,end);GlobalUnlock(handle);}
            if(clip.text.empty()||clip.text.find_first_not_of(L" \r\n\t")==std::wstring::npos)return IslandClipboardRead::Unsupported;
        }
    }
    output=std::move(clip);return IslandClipboardRead::Ready;
}
bool WriteIslandClipboard(HWND owner,const IslandClip& clip){
    std::vector<unsigned char> bytes,fallback;
    UINT format=CF_UNICODETEXT;
    if(clip.kind==IslandClip::Kind::Files){
        if(!policy::lens_clip_files_valid(policy::View(clip.files))||std::any_of(clip.files.begin(),clip.files.end(),[](const auto& path){return GetFileAttributesW(path.c_str())==INVALID_FILE_ATTRIBUTES;}))return false;
        std::size_t count=1;for(const auto& path:clip.files)count+=path.size()+1;
        bytes.resize(sizeof(DROPFILES)+count*sizeof(wchar_t));DROPFILES header{};header.pFiles=sizeof(header);header.fWide=TRUE;
        std::memcpy(bytes.data(),&header,sizeof(header));auto* dest=reinterpret_cast<wchar_t*>(bytes.data()+sizeof(header));
        for(const auto& path:clip.files){std::copy(path.begin(),path.end(),dest);dest+=path.size()+1;}format=CF_HDROP;
    }else if(clip.kind==IslandClip::Kind::Image){
        bytes=clip.ImageData();format=clip.imageType==IslandClip::ImageType::Png?PngFormat():clip.imageType==IslandClip::ImageType::DibV5?CF_DIBV5:CF_DIB;
        if(clip.imageType==IslandClip::ImageType::Png){fallback=PngDib(bytes);if(fallback.empty())return false;}
    }else{
        if(clip.text.empty()||clip.text.size()>IslandTextLimit)return false;
        bytes.resize((clip.text.size()+1)*sizeof(wchar_t));std::memcpy(bytes.data(),clip.text.data(),clip.text.size()*sizeof(wchar_t));
    }
    if(bytes.empty()||bytes.size()>MaxImage)return false;
    ClipboardLease lease;lease.open=OpenClipboard(owner)!=FALSE;if(!lease.open||!EmptyClipboard())return false;
    if(clip.kind==IslandClip::Kind::Files){
        if(!Data(EffectFormat(),&clip.effect,sizeof(clip.effect)))return false;
    }
    if(!Data(format,bytes.data(),bytes.size()))return false;
    if(!fallback.empty())Data(CF_DIBV5,fallback.data(),fallback.size());
    return true;
}
std::wstring IslandClipLabel(const IslandClip& clip,bool english){
    if(clip.kind==IslandClip::Kind::Text)return clip.text;
    if(clip.kind==IslandClip::Kind::Image)return (english?L"Image ":L"图片 ")+std::to_wstring(clip.imageWidth)+L" × "+std::to_wstring(clip.imageHeight);
    std::wstring names;
    for(const auto& path:clip.files){if(!names.empty())names+=L"、";names+=std::filesystem::path(path).filename().wstring();if(names.size()>160)break;}
    return (clip.effect==DROPEFFECT_MOVE?(english?L"Cut · ":L"剪切 · "):(english?L"Files · ":L"文件 · "))+names;
}

struct IslandToolsData::Storage {
    std::filesystem::path file;
    std::mutex mutex;std::condition_variable wake,idle;
    struct Snapshot {std::deque<std::shared_ptr<const IslandClip>> history;std::vector<std::wstring> files;};
    Snapshot pending;bool dirty=false,busy=false,stop=false;
    std::thread worker;
    std::shared_ptr<ImageFiles> images;
    explicit Storage(std::filesystem::path value):file(std::move(value)),images(std::make_shared<ImageFiles>(file.wstring()+L".images")){}
    // Valid history fits the queue after removed entries have been discarded.
    // Retain the embedded format if the bytes cannot enter the pending queue.
    void Externalize(IslandClip& clip){
        if(!images->Put(clip.id,clip.image))return;
        clip.image=std::vector<unsigned char>{};
        clip.loadImage=[files=images,id=clip.id]{return files->Get(id);};
    }
    ~Storage(){if(worker.joinable()){{std::lock_guard<std::mutex> lock(mutex);stop=true;}wake.notify_one();worker.join();}}
    void Queue(Snapshot next,IslandClip* image){
        std::unordered_set<std::uint64_t> keep;
        for(const auto& clip:next.history)if(policy::Storage(*clip).image)keep.insert(clip->id);
        images->DiscardRemoved(keep);
        // The new entry is still private to the UI thread at this point.
        if(image)Externalize(*image);
        std::lock_guard<std::mutex> lock(mutex);pending=std::move(next);dirty=true;
        if(!worker.joinable())worker=std::thread([this]{Run();});wake.notify_one();
    }
    void Flush(){std::unique_lock<std::mutex> lock(mutex);idle.wait(lock,[this]{return !dirty&&!busy;});}
    void Run(){
        for(;;){Snapshot snapshot;
            {std::unique_lock<std::mutex> lock(mutex);wake.wait(lock,[this]{return stop||dirty;});if(!dirty&&stop)return;
             snapshot=pending;dirty=false;busy=true;}
            try{
                std::unordered_set<std::uint64_t> keep;for(const auto& clip:snapshot.history)if(policy::Storage(*clip).stored)keep.insert(clip->id);
                images->Collect(keep);
                for(const auto& clip:snapshot.history)if(policy::Storage(*clip).stored)images->Write(clip->id);
                Save(snapshot);
            }catch(...){}
            {std::lock_guard<std::mutex> lock(mutex);busy=false;}idle.notify_all();
        }
    }
    void Save(const Snapshot& snapshot){
        using json=nlohmann::json;json value={{"schema",policy::lens_clip_schema},{"history",json::array()},{"files",json::array()}};
        for(const auto& clip:snapshot.history){json row={{"id",clip->id},{"kind",static_cast<int>(clip->kind)},{"text",text::Utf8(clip->text)},
            {"effect",clip->effect},{"imageType",static_cast<int>(clip->imageType)},{"files",json::array()},{"image",json::binary(clip->image)}};
            if(policy::Storage(*clip).metadata){
                // The image itself is in its own file; keep what a restart needs to list it.
                const auto& thumb=*clip->thumbnail;const auto* pixels=reinterpret_cast<const std::uint8_t*>(thumb.pixels.data());
                row["imageBytes"]=clip->imageBytes;row["imageHash"]=clip->imageHash;row["imageWidth"]=clip->imageWidth;row["imageHeight"]=clip->imageHeight;
                row["thumbWidth"]=thumb.width;row["thumbHeight"]=thumb.height;row["thumb"]=json::binary(std::vector<std::uint8_t>(pixels,pixels+thumb.pixels.size()*4));
            }
            for(const auto& path:clip->files)row["files"].push_back(text::Utf8(path));value["history"].push_back(std::move(row));}
        for(const auto& path:snapshot.files)value["files"].push_back(text::Utf8(path));
        const auto bytes=json::to_cbor(value);if(bytes.size()>DiskLimit)return;
        WriteProtected(file,bytes.data(),bytes.size());
    }
    // nlohmann remains the schema-1 binary CBOR codec. Rust decides which
    // rows to restore, how to interpret images and when to stop admission.
    void Load(IslandToolsData& tools){
        try{
            nlohmann::json value;
            if(!ReadProtected(file,DiskLimit,[&](const BYTE* data,std::size_t size){value=nlohmann::json::from_cbor(data,data+size);}))return;
            if(value.at("schema")!=policy::lens_clip_schema||!value.at("history").is_array()||!value.at("files").is_array())return;
            std::size_t budget=0;
            for(const auto& row:value["history"]){
                if(tools.history.size()>=policy::lens_clip_max_rows)break;
                const auto kind=row.at("kind").get<unsigned>();
                if(kind>static_cast<unsigned>(IslandClip::Kind::Image))continue;
                IslandClip clip;
                if(const auto id=row.find("id");id!=row.end()&&id->is_number_unsigned())clip.id=id->get<std::uint64_t>();
                clip.text=text::Wide(row.at("text").get<std::string>());
                if(clip.text.size()>IslandTextLimit)continue;
                clip.effect=row.value("effect",DWORD(DROPEFFECT_COPY));
                for(const auto& path:row.at("files")){
                    if(clip.files.size()>=policy::lens_clip_max_files)break;
                    clip.files.push_back(text::Wide(path.get<std::string>()));
                }
                const auto imageType=row.at("imageType").get<unsigned>();
                if(imageType>static_cast<unsigned>(IslandClip::ImageType::Png))continue;
                const auto& image=row.at("image");
                const auto thumb=row.find("thumb");
                auto view=policy::View(clip);
                view.kind=kind;
                view.imageType=imageType;
                if(image.is_binary())view.image={image.get_binary().data(),image.get_binary().size()};
                policy::Metadata m{};
                if(view.kind==static_cast<unsigned>(IslandClip::Kind::Image)&&!view.image.size){
                    if(!clip.id||!images->Has(clip.id))continue;
                    view.storedSize=row.value("imageBytes",std::size_t(0));
                    m={row.value("imageWidth",0u),row.value("imageHeight",0u),row.value("thumbWidth",0u),row.value("thumbHeight",0u),
                        thumb!=row.end()&&thumb->is_binary()?thumb->get_binary().size():0};
                }
                const auto plan=policy::lens_clip_restore(&view,&m,tools.history.size(),budget);
                if(plan.action==policy::Restore::Skip)continue;
                if(plan.action==policy::Restore::Stop)break;
                clip.kind=static_cast<IslandClip::Kind>(view.kind);
                clip.imageType=static_cast<IslandClip::ImageType>(view.imageType);
                clip.effect=plan.effect;
                if(view.image.size)clip.image=image.get_binary();
                if(plan.action==policy::Restore::Decode&&!Thumbnail(clip))continue;
                if(plan.action==policy::Restore::Sidecar){
                    clip.imageBytes=view.storedSize;clip.imageHash=row.value("imageHash",std::uint64_t(0));
                    clip.imageWidth=m.width;clip.imageHeight=m.height;
                    auto bitmap=std::make_shared<WidgetBitmap>();bitmap->width=m.thumbWidth;bitmap->height=m.thumbHeight;
                    bitmap->pixels.resize(m.thumbBytes/4);
                    std::memcpy(bitmap->pixels.data(),thumb->get_binary().data(),m.thumbBytes);
                    clip.thumbnail=std::move(bitmap);
                    clip.loadImage=[files=images,id=clip.id]{return files->Get(id);};
                }
                if(!plan.fits)break;
                budget=plan.bytes;
                tools.history.push_back(std::make_shared<const IslandClip>(std::move(clip)));
            }
            for(const auto& path:value["files"]){
                if(tools.files.size()>=policy::lens_clip_stash_limit)break;
                const auto wide=text::Wide(path.get<std::string>());
                if(policy::lens_clip_stash(policy::View(tools.files),policy::View(wide))&&GetFileAttributesW(wide.c_str())!=INVALID_FILE_ATTRIBUTES)
                    tools.files.push_back(wide);
            }
        }catch(...){tools.history.clear();tools.files.clear();}
    }
};
IslandToolsData::IslandToolsData(std::filesystem::path file){
    if(!file.empty()){storage_=std::make_unique<Storage>(std::move(file));storage_->Load(*this);}
    const auto rows=policy::View(history);
    std::vector<std::uint64_t> ids(rows.size);
    nextClipId_=policy::lens_clip_migrate(&rows,ids.data());
    bool migrated=false;
    for(std::size_t index=0;index<history.size();++index){
        auto& entry=history[index];
        if(ids[index]==entry->id)continue;
        auto clip=std::make_shared<IslandClip>(*entry);
        // Resolve all old sidecars before publishing any new bytes. A legacy
        // embedded image may share its ID with a later, external image.
        if(policy::Storage(*entry).stored){
            clip->image=clip->loadImage();clip->loadImage=nullptr;
            if(clip->image.empty()){entry.reset();migrated=true;continue;}
        }
        clip->id=ids[index];
        entry=std::move(clip);migrated=true;
    }
    if(storage_)for(auto& entry:history){
        if(!entry||!policy::Storage(*entry).migrate)continue;
        auto clip=std::make_shared<IslandClip>(*entry);
        SealImage(*clip);
        storage_->Externalize(*clip);
        entry=std::move(clip);migrated=true;
    }
    if(migrated){history.erase(std::remove(history.begin(),history.end(),nullptr),history.end());Changed();}
}
IslandToolsData::~IslandToolsData()=default;
void IslandToolsData::ApplyPreferences(bool clipboard,bool stash,std::size_t limit){
    const auto rows=policy::View(history);
    const auto plan=policy::lens_clip_preferences(&rows,clipboardEnabled,clipboard,clipboardLimit,limit);
    clipboardEnabled=clipboard;stashEnabled=stash;clipboardLimit=plan.limit;
    if(plan.keep!=history.size()){history.resize(plan.keep);Changed();}
}
std::shared_ptr<const IslandClip> IslandToolsData::FindClip(std::uint64_t id) const {
    const auto rows=policy::View(history);
    const auto index=policy::lens_clip_find(&rows,id);
    return index==rows.size?nullptr:history[index];
}
bool IslandToolsData::RemoveClip(std::uint64_t id){
    const auto rows=policy::View(history);
    const auto index=policy::lens_clip_find(&rows,id);
    if(index==rows.size)return false;
    history.erase(history.begin()+static_cast<std::ptrdiff_t>(index));Changed();return true;
}
bool IslandToolsData::Remember(IslandClip clip){
    if(!clipboardEnabled)return false;
    SealImage(clip);
    const auto rows=policy::View(history);
    const auto incoming=policy::View(clip);
    std::vector<std::size_t> keep(rows.size);
    const auto plan=policy::lens_clip_remember(&rows,&incoming,clipboardEnabled,clipboardLimit,&nextClipId_,keep.data());
    if(!plan.capture)return false;
    clip.id=plan.id;
    auto entry=std::make_shared<IslandClip>(std::move(clip));
    for(std::size_t j=0;j<plan.keep;++j)if(j!=keep[j])history[j]=std::move(history[keep[j]]);
    history.resize(plan.keep);
    if(plan.admitted)history.push_front(entry);
    Changed(plan.externalize?entry.get():nullptr);
    return true;
}
void IslandToolsData::Changed(){Changed(nullptr);}
void IslandToolsData::Changed(IslandClip* image){
    if(storage_)storage_->Queue({history,files},image);
    if(onChanged)onChanged();
}
void IslandToolsData::Flush(){if(storage_)storage_->Flush();}
}

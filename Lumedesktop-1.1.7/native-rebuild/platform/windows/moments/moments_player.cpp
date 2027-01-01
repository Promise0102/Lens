#include "platform/windows/moments/moments_player.h"
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <mferror.h>
#include <objbase.h>
#include <wincodec.h>
#include <wrl/client.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include "platform/windows/widget_ui/widget_paint.h"
#include <condition_variable>
#include <cstring>
#include <mutex>
#include <system_error>
#include <thread>
namespace lume::platform::windows {
namespace {
using Microsoft::WRL::ComPtr;
using Clock=std::chrono::steady_clock;
extern "C" {
int lens_moments_kind(widget_paint::Wide);
bool lens_moments_photo(unsigned,unsigned,unsigned*,unsigned*);
void lens_moments_crop(unsigned,unsigned,unsigned,unsigned,WICRect*);
bool lens_moments_cover(const std::uint8_t*,unsigned,unsigned,long,int,unsigned,unsigned,std::uint32_t*);
void lens_moments_round(std::uint32_t*,std::size_t,std::size_t,std::size_t,float);
LONGLONG lens_moments_delay(LONGLONG,LONGLONG,LONGLONG,LONGLONG,LONGLONG*);
}
// The largest video frame that is decoded at all.
constexpr unsigned kVideoLimit=4096;
// EXIF orientation (1..8) as the flip and turn that set the picture upright.
WICBitmapTransformOptions Upright(unsigned orientation){
    switch(orientation){
        case 2:return WICBitmapTransformFlipHorizontal;
        case 3:return WICBitmapTransformRotate180;
        case 4:return WICBitmapTransformFlipVertical;
        case 5:return static_cast<WICBitmapTransformOptions>(WICBitmapTransformRotate270|WICBitmapTransformFlipHorizontal);
        case 6:return WICBitmapTransformRotate90;
        case 7:return static_cast<WICBitmapTransformOptions>(WICBitmapTransformRotate90|WICBitmapTransformFlipHorizontal);
        case 8:return WICBitmapTransformRotate270;
        default:return WICBitmapTransformRotate0;
    }
}
unsigned Orientation(IWICBitmapFrameDecode* frame){
    ComPtr<IWICMetadataQueryReader> metadata;
    if(FAILED(frame->GetMetadataQueryReader(metadata.GetAddressOf())))return 1;
    for(const wchar_t* name:{L"/app1/ifd/{ushort=274}",L"/ifd/{ushort=274}"}){
        PROPVARIANT value;PropVariantInit(&value);
        const bool found=SUCCEEDED(metadata->GetMetadataByName(name,&value))&&value.vt==VT_UI2;
        const unsigned orientation=found?value.uiVal:0;
        PropVariantClear(&value);
        if(orientation>=1&&orientation<=8)return orientation;
    }
    return 1;
}
// The file as an upright premultiplied bitmap held in memory, or nothing.
ComPtr<IWICBitmap> DecodePhoto(IWICImagingFactory* factory,const std::wstring& path){
    ComPtr<IWICBitmapDecoder> decoder;ComPtr<IWICBitmapFrameDecode> frame;
    if(FAILED(factory->CreateDecoderFromFilename(path.c_str(),nullptr,GENERIC_READ,WICDecodeMetadataCacheOnDemand,decoder.GetAddressOf()))||
       FAILED(decoder->GetFrame(0,frame.GetAddressOf())))return {};
    UINT width=0,height=0;
    if(FAILED(frame->GetSize(&width,&height))||!width||!height)return {};
    ComPtr<IWICBitmapSource> source=frame;
    UINT scaledWidth=0,scaledHeight=0;
    if(lens_moments_photo(width,height,&scaledWidth,&scaledHeight)){
        ComPtr<IWICBitmapScaler> scaler;
        if(FAILED(factory->CreateBitmapScaler(scaler.GetAddressOf()))||
           FAILED(scaler->Initialize(source.Get(),scaledWidth,scaledHeight,WICBitmapInterpolationModeFant)))return {};
        source=scaler;
    }
    ComPtr<IWICFormatConverter> converter;ComPtr<IWICBitmap> held;
    if(FAILED(factory->CreateFormatConverter(converter.GetAddressOf()))||
       FAILED(converter->Initialize(source.Get(),GUID_WICPixelFormat32bppPBGRA,WICBitmapDitherTypeNone,nullptr,0,WICBitmapPaletteTypeCustom))||
       FAILED(factory->CreateBitmapFromSource(converter.Get(),WICBitmapCacheOnLoad,held.GetAddressOf())))return {};
    const auto transform=Upright(Orientation(frame.Get()));
    if(transform==WICBitmapTransformRotate0)return held;
    // The rotator reads its source out of order, so it gets the copy in memory.
    ComPtr<IWICBitmapFlipRotator> rotator;ComPtr<IWICBitmap> upright;
    if(FAILED(factory->CreateBitmapFlipRotator(rotator.GetAddressOf()))||FAILED(rotator->Initialize(held.Get(),transform))||
       FAILED(factory->CreateBitmapFromSource(rotator.Get(),WICBitmapCacheOnLoad,upright.GetAddressOf())))return held;
    return upright;
}
// The photo cut and scaled so that it covers width x height.
std::shared_ptr<WidgetBitmap> CoverPhoto(IWICImagingFactory* factory,IWICBitmap* photo,unsigned width,unsigned height){
    UINT photoWidth=0,photoHeight=0;
    if(!width||!height||FAILED(photo->GetSize(&photoWidth,&photoHeight))||!photoWidth||!photoHeight)return {};
    WICRect cut{};
    lens_moments_crop(photoWidth,photoHeight,width,height,&cut);
    ComPtr<IWICBitmapClipper> clipper;ComPtr<IWICBitmapScaler> scaler;
    auto bitmap=std::make_shared<WidgetBitmap>();
    bitmap->width=width;bitmap->height=height;bitmap->pixels.resize(static_cast<std::size_t>(width)*height);
    if(FAILED(factory->CreateBitmapClipper(clipper.GetAddressOf()))||FAILED(clipper->Initialize(photo,&cut))||
       FAILED(factory->CreateBitmapScaler(scaler.GetAddressOf()))||
       FAILED(scaler->Initialize(clipper.Get(),width,height,WICBitmapInterpolationModeFant))||
       FAILED(scaler->CopyPixels(nullptr,width*4,static_cast<UINT>(bitmap->pixels.size()*4),reinterpret_cast<BYTE*>(bitmap->pixels.data()))))return {};
    return bitmap;
}
// Media Foundation is loaded when a video is first shown, never at start-up:
// Windows editions without the media features do not have these libraries.
struct MediaFoundation {
    HMODULE platform=LoadLibraryExW(L"mfplat.dll",nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);
    HMODULE reader=LoadLibraryExW(L"mfreadwrite.dll",nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);
    template<class T> static T Function(HMODULE module,const char* name){
        T result=nullptr;
        const auto address=module?GetProcAddress(module,name):nullptr;
        static_assert(sizeof(result)==sizeof(address));
        std::memcpy(&result,&address,sizeof(result));return result;
    }
    decltype(&MFStartup) startup=Function<decltype(&MFStartup)>(platform,"MFStartup");
    decltype(&MFShutdown) shutdown=Function<decltype(&MFShutdown)>(platform,"MFShutdown");
    decltype(&MFCreateAttributes) attributes=Function<decltype(&MFCreateAttributes)>(platform,"MFCreateAttributes");
    decltype(&MFCreateMediaType) mediaType=Function<decltype(&MFCreateMediaType)>(platform,"MFCreateMediaType");
    decltype(&MFCreateSourceReaderFromURL) sourceReader=Function<decltype(&MFCreateSourceReaderFromURL)>(reader,"MFCreateSourceReaderFromURL");
    bool started=false;
    ~MediaFoundation(){
        if(started)shutdown();
        if(reader)FreeLibrary(reader);
        if(platform)FreeLibrary(platform);
    }
    bool Start(){
        if(started)return true;
        return startup&&shutdown&&attributes&&mediaType&&sourceReader&&(started=SUCCEEDED(startup(MF_VERSION,MFSTARTUP_LITE)));
    }
};
constexpr DWORD kVideoStream=static_cast<DWORD>(MF_SOURCE_READER_FIRST_VIDEO_STREAM);
}
bool MomentsIsVideo(const std::wstring& path){return lens_moments_kind(widget_paint::Borrow(path))==2;}
bool MomentsIsPhoto(const std::wstring& path){return lens_moments_kind(widget_paint::Borrow(path))==1;}
WidgetBitmap MomentsCover(const std::uint8_t* source,unsigned sourceWidth,unsigned sourceHeight,long stride,int rotation,
                          unsigned width,unsigned height){
    WidgetBitmap out;
    if(!source||!sourceWidth||!sourceHeight||!width||!height)return out;
    out.width=width;out.height=height;out.pixels.resize(static_cast<std::size_t>(width)*height);
    if(!lens_moments_cover(source,sourceWidth,sourceHeight,stride,rotation,width,height,out.pixels.data()))return {};
    return out;
}
void MomentsRoundCorners(WidgetBitmap& b,float radius){
    lens_moments_round(b.pixels.data(),b.pixels.size(),b.width,b.height,radius);
}
struct MomentsPlayer::Impl {
    struct Request { std::wstring path; unsigned width=0,height=0; float radius=0; };
    explicit Impl(std::function<void()> callback):ready(std::move(callback)){}
    ~Impl(){
        {std::lock_guard<std::mutex> lock(mutex);quit=true;++generation;}
        wake.notify_all();
        if(worker.joinable())worker.join();
    }
    void Show(Request next){
        {
            std::lock_guard<std::mutex> lock(mutex);
            if(next.path==request.path&&next.width==request.width&&next.height==request.height&&next.radius==request.radius)return;
            if (!worker.joinable() && !next.path.empty() && next.width && next.height) {
                try {
                    worker = std::thread([this] { Run(); });
                } catch (const std::system_error&) {
                    failed = true;
                    return;
                }
            }
            if(next.path.empty())frame.reset();
            request=std::move(next);++generation;
        }
        wake.notify_all();
    }
    // The request as it stands; false once the player is closing.
    bool Latest(Request& out,std::uint64_t& seen){
        std::lock_guard<std::mutex> lock(mutex);
        out=request;seen=generation;return !quit;
    }
    // Until there is a newer request than `seen`, or `until` has come.
    void Wait(std::uint64_t seen,Clock::time_point until=Clock::time_point::max()){
        std::unique_lock<std::mutex> lock(mutex);
        const auto newer=[&]{return quit||generation!=seen;};
        if(until==Clock::time_point::max())wake.wait(lock,newer);else wake.wait_until(lock,until,newer);
    }
    // A frame of `path`, unless something else is wanted by now.
    void Publish(const std::wstring& path,std::shared_ptr<const WidgetBitmap> next){
        {
            std::lock_guard<std::mutex> lock(mutex);
            if(quit||request.path!=path)return;
            frame=std::move(next);
        }
        if(ready)ready();
    }
    // The file cannot be shown: say so, and wait for another request.
    void Fail(const std::wstring& path,std::uint64_t seen){
        failed=true;Publish(path,nullptr);Wait(seen);
    }
    void Photo(const std::wstring& path){
        Request wanted;std::uint64_t seen=0;
        if(!Latest(wanted,seen))return;
        if(!wic&&FAILED(CoCreateInstance(CLSID_WICImagingFactory,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(wic.GetAddressOf())))){Fail(path,seen);return;}
        const auto photo=DecodePhoto(wic.Get(),path);
        if(!photo){Fail(path,seen);return;}
        while(Latest(wanted,seen)&&wanted.path==path){
            auto bitmap=CoverPhoto(wic.Get(),photo.Get(),wanted.width,wanted.height);
            if(!bitmap){Fail(path,seen);return;}
            MomentsRoundCorners(*bitmap,wanted.radius);
            Publish(path,std::move(bitmap));
            Wait(seen);
        }
    }
    void Video(const std::wstring& path){
        Request wanted;std::uint64_t seen=0;
        if(!Latest(wanted,seen))return;
        if(!media)media=std::make_unique<MediaFoundation>();
        ComPtr<IMFAttributes> options;ComPtr<IMFSourceReader> reader;ComPtr<IMFMediaType> native,output;
        UINT64 size=0;
        if(!media->Start()||FAILED(media->attributes(options.GetAddressOf(),1))||
           FAILED(options->SetUINT32(MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,TRUE))||
           FAILED(media->sourceReader(path.c_str(),options.Get(),reader.GetAddressOf()))||
           FAILED(reader->SetStreamSelection(static_cast<DWORD>(MF_SOURCE_READER_ALL_STREAMS),FALSE))||
           FAILED(reader->SetStreamSelection(kVideoStream,TRUE))||
           FAILED(reader->GetNativeMediaType(kVideoStream,0,native.GetAddressOf()))||
           FAILED(native->GetUINT64(MF_MT_FRAME_SIZE,&size))){Fail(path,seen);return;}
        // The picture inside the coded frame (1080 rows inside 1088), and how
        // far it is to be turned: this reader converts the colours only.
        const unsigned shownWidth=static_cast<unsigned>(size>>32),shownHeight=static_cast<unsigned>(size);
        UINT32 turn=0;
        if(FAILED(native->GetUINT32(MF_MT_VIDEO_ROTATION,&turn)))turn=0;
        if(!shownWidth||!shownHeight||shownWidth>kVideoLimit||shownHeight>kVideoLimit||
           FAILED(media->mediaType(output.GetAddressOf()))||FAILED(output->SetGUID(MF_MT_MAJOR_TYPE,MFMediaType_Video))||
           FAILED(output->SetGUID(MF_MT_SUBTYPE,MFVideoFormat_RGB32))||
           FAILED(reader->SetCurrentMediaType(kVideoStream,nullptr,output.Get()))){Fail(path,seen);return;}
        unsigned frameWidth=0,frameHeight=0;long defaultStride=0;
        const auto describe=[&]{
            ComPtr<IMFMediaType> current;UINT64 frameSize=0;UINT32 stride=0;
            if(FAILED(reader->GetCurrentMediaType(kVideoStream,current.GetAddressOf()))||FAILED(current->GetUINT64(MF_MT_FRAME_SIZE,&frameSize)))return false;
            frameWidth=static_cast<unsigned>(frameSize>>32);frameHeight=static_cast<unsigned>(frameSize);
            defaultStride=SUCCEEDED(current->GetUINT32(MF_MT_DEFAULT_STRIDE,&stride))?static_cast<long>(static_cast<INT32>(stride)):static_cast<long>(frameWidth)*4;
            return frameWidth&&frameHeight&&frameWidth<=kVideoLimit+64&&frameHeight<=kVideoLimit+64;
        };
        if(!describe()){Fail(path,seen);return;}
        auto origin=Clock::now();
        LONGLONG first=-1,shown=-1;
        bool any=false;
        while(Latest(wanted,seen)&&wanted.path==path){
            ComPtr<IMFSample> sample;DWORD flags=0;LONGLONG time=0;
            if(FAILED(reader->ReadSample(kVideoStream,0,nullptr,&flags,&time,sample.GetAddressOf()))||(flags&MF_SOURCE_READERF_ERROR)){Fail(path,seen);return;}
            if(flags&MF_SOURCE_READERF_ENDOFSTREAM){
                // From the top again. A file without a single frame is not a video.
                PROPVARIANT start;PropVariantInit(&start);start.vt=VT_I8;start.hVal.QuadPart=0;
                if(!any||FAILED(reader->SetCurrentPosition(GUID_NULL,start))){Fail(path,seen);return;}
                ++plays;any=false;first=shown=-1;
                if(ready)ready();
                continue;
            }
            if((flags&MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED)&&!describe()){Fail(path,seen);return;}
            if(!sample)continue;
            any=true;
            if(first<0){first=time;origin=Clock::now();}
            const auto now=Clock::now();
            const auto elapsed=std::chrono::duration_cast<std::chrono::nanoseconds>(now-origin).count();
            LONGLONG shift=0;
            const auto wait=lens_moments_delay(first,shown,time,elapsed,&shift);
            if(wait<0)continue;
            if(wait>0){
                Wait(seen,now+std::chrono::nanoseconds(wait));
                if(!Latest(wanted,seen)||wanted.path!=path)break;
            }else origin+=std::chrono::nanoseconds(shift);
            ComPtr<IMFMediaBuffer> buffer;
            if(FAILED(sample->ConvertToContiguousBuffer(buffer.GetAddressOf()))){Fail(path,seen);return;}
            const unsigned width=std::min(shownWidth,frameWidth),height=std::min(shownHeight,frameHeight);
            auto bitmap=std::make_shared<WidgetBitmap>();
            ComPtr<IMF2DBuffer> planar;
            BYTE* scan=nullptr;LONG pitch=0;
            if(SUCCEEDED(buffer.As(&planar))&&SUCCEEDED(planar->Lock2D(&scan,&pitch))){
                *bitmap=MomentsCover(scan,width,height,pitch,static_cast<int>(turn),wanted.width,wanted.height);
                planar->Unlock2D();
            }else{
                BYTE* data=nullptr;DWORD bytes=0;
                if(FAILED(buffer->Lock(&data,nullptr,&bytes))){Fail(path,seen);return;}
                const long stride=defaultStride;
                const std::size_t needed=static_cast<std::size_t>(std::abs(stride))*frameHeight;
                // Rows that run upwards start at the last row in memory.
                if(bytes>=needed)*bitmap=MomentsCover(stride<0?data+static_cast<std::size_t>(-stride)*(frameHeight-1):data,width,height,stride,
                    static_cast<int>(turn),wanted.width,wanted.height);
                buffer->Unlock();
            }
            if(bitmap->pixels.empty()){Fail(path,seen);return;}
            MomentsRoundCorners(*bitmap,wanted.radius);
            Publish(path,std::move(bitmap));
            shown=time;
        }
    }
    void Run(){
        const bool apartment=SUCCEEDED(CoInitializeEx(nullptr,COINIT_MULTITHREADED));
        std::uint64_t seen=0;
        for(;;){
            Request wanted;
            {
                std::unique_lock<std::mutex> lock(mutex);
                wake.wait(lock,[&]{return quit||generation!=seen;});
                if(quit)break;
                wanted=request;seen=generation;
            }
            failed=false;plays=0;
            if(wanted.path.empty()||!wanted.width||!wanted.height)continue;
            // Each returns once another file is wanted; the request that made
            // it return is newer than `seen`, so the wait above passes at once.
            if(MomentsIsVideo(wanted.path))Video(wanted.path);else Photo(wanted.path);
        }
        wic.Reset();media.reset();
        if(apartment)CoUninitialize();
    }
    std::function<void()> ready;
    mutable std::mutex mutex;std::condition_variable wake;
    Request request;std::uint64_t generation=0;bool quit=false;
    std::shared_ptr<const WidgetBitmap> frame;
    std::atomic<bool> failed{false};std::atomic<unsigned> plays{0};
    ComPtr<IWICImagingFactory> wic;std::unique_ptr<MediaFoundation> media;
    std::thread worker;  // Started by the first display request.
};
MomentsPlayer::MomentsPlayer(std::function<void()> ready):impl_(std::make_unique<Impl>(std::move(ready))){}
MomentsPlayer::~MomentsPlayer()=default;
void MomentsPlayer::Show(std::wstring path,unsigned width,unsigned height,float radius){impl_->Show({std::move(path),width,height,radius});}
void MomentsPlayer::Stop(){impl_->Show({});}
std::shared_ptr<const WidgetBitmap> MomentsPlayer::Frame()const{std::lock_guard<std::mutex> lock(impl_->mutex);return impl_->frame;}
bool MomentsPlayer::Failed()const{return impl_->failed;}
unsigned MomentsPlayer::Plays()const{return impl_->plays;}
}

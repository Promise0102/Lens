#include "platform/windows/wallpaper/engine_frame.h"
#include "platform/windows/text_util.h"
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <objbase.h>
#include <wincodec.h>
#include <wrl/client.h>
#include <algorithm>
#include <array>
#include <cstdint>
#include <cstring>
#include <memory>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>

namespace lume::platform::windows {
namespace {
using Microsoft::WRL::ComPtr;
using Bytes = std::vector<unsigned char>;
using Path = std::filesystem::path;
using Size = std::uint64_t;
constexpr DWORD maxImageBytes = 32u << 20;
constexpr DWORD maxResultBytes = 2u << 20;
constexpr DWORD maxIndexBytes = 4u << 20;

bool ValidSize(UINT w, UINT h) {
    return w && h && w <= 16384 && h <= 16384 && Size{w} * h <= (40ull << 20);
}
std::wstring Extension(const Path& name) {
    auto extension = name.extension().wstring();
    for (auto& c : extension) if (c >= L'A' && c <= L'Z') c = static_cast<wchar_t>(c + 32);
    return extension;
}
bool IsPicture(const std::wstring& ext) {
    return ext == L".jpg" || ext == L".jpeg" || ext == L".png" || ext == L".gif" || ext == L".bmp";
}
bool IsVideo(const std::wstring& ext) {
    return ext == L".mp4" || ext == L".m4v" || ext == L".mov" || ext == L".avi" ||
           ext == L".wmv" || ext == L".webm" || ext == L".mkv";
}
struct CloseFile {
    void operator()(HANDLE handle) const { CloseHandle(handle); }
};
using FileHandle = std::unique_ptr<void, CloseFile>;

// Open each path component without following links. Keep the directory handles
// without delete sharing until the media reader has also opened the local file.
struct LocalFile {
    Path path;
    std::vector<FileHandle> held;
    Size length = 0;
    bool Open(const Path& input) {
        path = input;
        path.make_preferred();
        const auto& s = path.native();
        if (s.size() < 4 || s.size() >= 32760 || s[1] != L':' || s[2] != L'\\' ||
            !((s[0] >= L'A' && s[0] <= L'Z') || (s[0] >= L'a' && s[0] <= L'z')) ||
            s.find(L':', 2) != std::wstring::npos || s.find(L'\0') != std::wstring::npos ||
            s.find(L"\\\\") != std::wstring::npos || !path.has_filename()) return false;
        Path current = path.root_path();
        const UINT drive = GetDriveTypeW(current.c_str());
        if (drive != DRIVE_FIXED && drive != DRIVE_REMOVABLE) return false;
        for (const auto& component : path.relative_path()) {
            const auto& part = component.native();
            if (part.empty() || part.back() == L'.' || part.back() == L' ' ||
                part.find_first_of(L"*?<>|\"") != std::wstring::npos || held.size() >= 128) return false;
            current /= component;
            const bool folder = current != path;
            HANDLE h = CreateFileW(current.c_str(), folder ? FILE_READ_ATTRIBUTES : GENERIC_READ,
                folder ? FILE_SHARE_READ | FILE_SHARE_WRITE : FILE_SHARE_READ, nullptr, OPEN_EXISTING,
                FILE_FLAG_OPEN_REPARSE_POINT | (folder ? FILE_FLAG_BACKUP_SEMANTICS : 0), nullptr);
            if (h == INVALID_HANDLE_VALUE) return false;
            FileHandle guard(h);
            BY_HANDLE_FILE_INFORMATION info{};
            if (GetFileType(h) != FILE_TYPE_DISK || !GetFileInformationByHandle(h, &info) ||
                (info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE)) ||
                static_cast<bool>(info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != folder) return false;
            held.push_back(std::move(guard));
            if (!folder) length = (Size{info.nFileSizeHigh} << 32) | info.nFileSizeLow;
        }
        return length && length <= (32ull << 30);
    }
    Bytes Read(Size at, DWORD count) const {
        if (!count || count > maxImageBytes || at > length || count > length - at || held.empty()) return {};
        LARGE_INTEGER pos{};
        pos.QuadPart = static_cast<LONGLONG>(at);
        Bytes data(count);
        DWORD n = 0;
        const auto file = held.back().get();
        if (!SetFilePointerEx(file, pos, nullptr, FILE_BEGIN) ||
            !ReadFile(file, data.data(), count, &n, nullptr) || n != count) return {};
        return data;
    }
};

Bytes Encode(IWICImagingFactory* wic, IWICBitmapSource* source, UINT edge, float quality,
             WICBitmapTransformOptions turn) {
    UINT w = 0, h = 0;
    if (FAILED(source->GetSize(&w, &h)) || !ValidSize(w, h)) return {};
    const UINT longest = std::max(w, h);
    ComPtr<IWICBitmapScaler> scaler;
    if (longest > edge) {
        w = std::max(1u, (w * edge + longest / 2) / longest);
        h = std::max(1u, (h * edge + longest / 2) / longest);
        if (FAILED(wic->CreateBitmapScaler(&scaler)) ||
            FAILED(scaler->Initialize(source, w, h, WICBitmapInterpolationModeFant))) return {};
        source = scaler.Get();
    }
    // Rotate only after reducing to the output size, so a portrait video
    // never needs a full-resolution transposed frame.
    ComPtr<IWICBitmapFlipRotator> rotated;
    if (turn != WICBitmapTransformRotate0) {
        if (FAILED(wic->CreateBitmapFlipRotator(&rotated)) ||
            FAILED(rotated->Initialize(source, turn)) || FAILED(rotated->GetSize(&w, &h))) return {};
        source = rotated.Get();
    }
    ComPtr<IWICFormatConverter> convert;
    ComPtr<IStream> stream;
    ComPtr<IWICBitmapEncoder> encoder;
    ComPtr<IWICBitmapFrameEncode> frame;
    ComPtr<IPropertyBag2> settings;
    if (FAILED(wic->CreateFormatConverter(&convert)) ||
        FAILED(convert->Initialize(source, GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone,
                                   nullptr, 0.0, WICBitmapPaletteTypeCustom)) ||
        FAILED(CreateStreamOnHGlobal(nullptr, TRUE, &stream)) ||
        FAILED(wic->CreateEncoder(GUID_ContainerFormatJpeg, nullptr, &encoder)) ||
        FAILED(encoder->Initialize(stream.Get(), WICBitmapEncoderNoCache)) ||
        FAILED(encoder->CreateNewFrame(&frame, &settings))) return {};
    PROPBAG2 option{};
    option.pstrName = const_cast<wchar_t*>(L"ImageQuality");
    VARIANT value{};
    value.vt = VT_R4;
    value.fltVal = quality;
    if (settings) settings->Write(1, &option, &value);
    auto format = GUID_WICPixelFormat24bppBGR;
    STATSTG stat{};
    if (FAILED(frame->Initialize(settings.Get())) || FAILED(frame->SetSize(w, h)) ||
        FAILED(frame->SetPixelFormat(&format)) || format != GUID_WICPixelFormat24bppBGR ||
        FAILED(frame->WriteSource(convert.Get(), nullptr)) || FAILED(frame->Commit()) ||
        FAILED(encoder->Commit()) || FAILED(stream->Stat(&stat, STATFLAG_NONAME)) ||
        !stat.cbSize.QuadPart || stat.cbSize.QuadPart > maxResultBytes ||
        FAILED(stream->Seek({}, STREAM_SEEK_SET, nullptr))) return {};
    Bytes encoded(stat.cbSize.LowPart);
    ULONG read = 0;
    if (FAILED(stream->Read(encoded.data(), stat.cbSize.LowPart, &read)) || read != encoded.size()) return {};
    return encoded;
}

Bytes Export(IWICImagingFactory* wic, IWICBitmapSource* image,
             WICBitmapTransformOptions turn = WICBitmapTransformRotate0) {
    auto result = Encode(wic, image, 1920, .87f, turn);
    if (result.empty()) result = Encode(wic, image, 1280, .73f, turn);
    return result;
}

Bytes Picture(IWICImagingFactory* wic, const LocalFile& file, Size offset, Size length,
              UINT expectedWidth = 0, UINT expectedHeight = 0) {
    if (length < 8 || length > maxImageBytes || offset > file.length || length > file.length - offset) return {};
    const auto signature = file.Read(offset, 8);
    if (signature.size() != 8) return {};
    const auto* p = signature.data();
    const GUID* format = nullptr;
    if (!std::memcmp(p, "\xff\xd8\xff", 3)) format = &GUID_ContainerFormatJpeg;
    else if (!std::memcmp(p, "\x89PNG\r\n\x1a\n", 8)) format = &GUID_ContainerFormatPng;
    else if (!std::memcmp(p, "GIF87a", 6) || !std::memcmp(p, "GIF89a", 6)) format = &GUID_ContainerFormatGif;
    else if (!std::memcmp(p, "BM", 2)) format = &GUID_ContainerFormatBmp;
    if (!format) return {};
    // WIC pulls compressed bytes on demand. Confine each embedded texture to
    // its validated range, and keep the decoder directly upstream of the
    // scaler so the JPEG codec can downsample before color conversion.
    ComPtr<IWICStream> stream, region;
    ComPtr<IWICBitmapDecoder> decoder;
    ComPtr<IWICBitmapFrameDecode> image;
    UINT w = 0, h = 0;
    if (FAILED(wic->CreateStream(&stream)) ||
        FAILED(stream->InitializeFromFilename(file.path.c_str(), GENERIC_READ))) return {};
    if (offset || length != file.length) {
        ULARGE_INTEGER start{}, count{};
        start.QuadPart = offset;
        count.QuadPart = length;
        if (FAILED(wic->CreateStream(&region)) ||
            FAILED(region->InitializeFromIStreamRegion(stream.Get(), start, count))) return {};
    }
    if (FAILED(wic->CreateDecoder(*format, nullptr, &decoder)) ||
        FAILED(decoder->Initialize(region ? region.Get() : stream.Get(), WICDecodeMetadataCacheOnDemand)) ||
        FAILED(decoder->GetFrame(0, &image)) || FAILED(image->GetSize(&w, &h)) || !ValidSize(w, h) ||
        (expectedWidth && (w != expectedWidth || h != expectedHeight))) return {};
    return Export(wic, image.Get());
}

// Windows is little-endian; memcpy also handles unaligned PKG/TEX fields.
DWORD Number(const unsigned char* p) {
    DWORD n;
    std::memcpy(&n, p, sizeof(n));
    return n;
}
struct Entry {
    DWORD offset, bytes;
};
Bytes Scene(IWICImagingFactory* wic, const LocalFile& file) {
    // A 16 KiB sliding window holds even the longest permitted record.
    // Most projects need only one read, not the entire 4 MiB index limit.
    constexpr DWORD windowBytes = 16u << 10;
    const auto limit = std::min<Size>(file.length, maxIndexBytes);
    Size base = 0;
    auto index = file.Read(0, static_cast<DWORD>(std::min<Size>(limit, windowBytes)));
    if (index.size() < 16 || Number(index.data()) != 8 || std::memcmp(index.data() + 4, "PKGV", 4)) return {};
    for (unsigned i = 8; i < 12; ++i) if (index[i] < '0' || index[i] > '9') return {};
    const DWORD count = Number(index.data() + 12);
    if (!count || count > 65536) return {};
    std::size_t cursor = 16;
    std::vector<Entry> candidates;
    Size required = 0;
    for (DWORD i = 0; i < count; ++i) {
        if (index.size() - cursor < 4096 + 12 && base + index.size() < limit) {
            base += cursor;
            cursor = 0;
            index = file.Read(base, static_cast<DWORD>(std::min<Size>(limit - base, windowBytes)));
        }
        if (index.size() - cursor < 12) return {};
        const DWORD length = Number(index.data() + cursor);
        if (!length || length > 4096 || length > index.size() - cursor - 12) return {};
        cursor += 4;
        std::string name(reinterpret_cast<const char*>(index.data() + cursor), length);
        cursor += length;
        const Entry e{Number(index.data() + cursor), Number(index.data() + cursor + 4)};
        cursor += 8;
        required = std::max(required, Size{e.offset} + e.bytes);
        for (auto& ch : name) {
            if (ch == '\\') ch = '/';
            else if (ch >= 'A' && ch <= 'Z') ch = static_cast<char>(ch + 32);
        }
        // Entry names are filters only. Nothing in the archive is extracted.
        if (e.bytes >= 94 && name.size() > 14 && name.compare(0, 10, "materials/") == 0 &&
            name.compare(name.size() - 4, 4, ".tex") == 0 && name.find("mask") == std::string::npos)
            candidates.push_back(e);
    }
    const Size dataOffset = base + cursor;
    if (required > file.length - dataOffset) return {};
    std::stable_sort(candidates.begin(), candidates.end(), [](const Entry& a, const Entry& b) {
        return a.bytes > b.bytes;
    });
    struct Texture { Size jpeg; DWORD bytes, w, h; };
    std::vector<Texture> textures;
    for (std::size_t i = 0; i < candidates.size() && i < 128; ++i) {
        const Entry entry = candidates[i];
        const Size start = dataOffset + entry.offset;
        const auto head = file.Read(start, 94);
        if (head.size() != 94 || std::memcmp(head.data(), "TEXV0005\0TEXI0001", 18)) continue;
        const auto* block = head.data() + 46;
        const DWORD first = !std::memcmp(block, "TEXB0004", 9) ? 91u :
                            !std::memcmp(block, "TEXB0003", 9) ? 87u : 0u;
        if (!first || !Number(block + 9) || Number(block + 13) != 2 ||
            std::memcmp(head.data() + first, "\xff\xd8\xff", 3)) continue;
        const auto* jpeg = head.data() + first;
        const auto bytes = Number(jpeg - 4), w = Number(jpeg - 20), h = Number(jpeg - 16);
        if (!ValidSize(w, h) || bytes < 8 || bytes > maxImageBytes || bytes > entry.bytes - first) continue;
        textures.push_back({start + first, bytes, w, h});
    }
    std::stable_sort(textures.begin(), textures.end(), [](const Texture& a, const Texture& b) {
        return Size{a.w} * a.h > Size{b.w} * b.h;
    });
    for (std::size_t i = 0; i < textures.size() && i < 4; ++i) {
        const auto& t = textures[i];
        auto result = Picture(wic, file, t.jpeg, t.bytes, t.w, t.h);
        if (!result.empty()) return result;
    }
    return {};
}

Bytes Preview(IWICImagingFactory* wic, const Path& folder) {
    LocalFile project;
    if (!project.Open(folder / L"project.json") || project.length > (1u << 20)) return {};
    const auto bytes = project.Read(0, static_cast<DWORD>(project.length));
    const auto meta = nlohmann::json::parse(bytes.begin(), bytes.end(),
        [](int depth, nlohmann::json::parse_event_t, nlohmann::json&) {
            if (depth > 32) throw std::invalid_argument("Depth limit");
            return true;
        }, false);
    const auto entry = meta.find("preview");
    if (entry == meta.end() || !entry->is_string()) return {};
    const auto name = text::Wide(entry->get_ref<const std::string&>());
    if (name.empty() || name.size() > 255 || name.find_first_of(L":/\\") != std::wstring::npos ||
        name.find(L'\0') != std::wstring::npos || !IsPicture(Extension(name))) return {};
    LocalFile preview;
    if (!preview.Open(folder / name) || preview.length > maxImageBytes) return {};
    return Picture(wic, preview, 0, preview.length);
}

// Keep the scene/preview paths usable on Windows N without the Media Feature Pack.
struct Media {
    template<class T> static T Function(HMODULE module, const char* symbol) {
        const auto raw = module ? GetProcAddress(module, symbol) : nullptr;
        T fn = nullptr;
        static_assert(sizeof(raw) == sizeof(fn));
        std::memcpy(&fn, &raw, sizeof(fn));
        return fn;
    }
    HMODULE platform = LoadLibraryExW(L"mfplat.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    HMODULE readers = LoadLibraryExW(L"mfreadwrite.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    decltype(&MFStartup) start = Function<decltype(&MFStartup)>(platform, "MFStartup");
    decltype(&MFShutdown) stop = Function<decltype(&MFShutdown)>(platform, "MFShutdown");
    decltype(&MFCreateFile) file = Function<decltype(&MFCreateFile)>(platform, "MFCreateFile");
    decltype(&MFCreateAttributes) attributes = Function<decltype(&MFCreateAttributes)>(platform, "MFCreateAttributes");
    decltype(&MFCreateMediaType) type = Function<decltype(&MFCreateMediaType)>(platform, "MFCreateMediaType");
    decltype(&MFCreateSourceReaderFromByteStream) reader =
        Function<decltype(&MFCreateSourceReaderFromByteStream)>(readers, "MFCreateSourceReaderFromByteStream");
    bool ready = start && stop && file && attributes && type && reader && SUCCEEDED(start(MF_VERSION, MFSTARTUP_LITE));
    ~Media() {
        if (ready) stop();
        if (readers) FreeLibrary(readers);
        if (platform) FreeLibrary(platform);
    }
};

bool VideoHeader(const LocalFile& file, const std::wstring& ext) {
    const auto data = file.Read(0, 16);
    if (data.size() != 16) return false;
    const auto* head = data.data();
    if (ext == L".avi") return !std::memcmp(head, "RIFF", 4) && !std::memcmp(head + 8, "AVI ", 4);
    if (ext == L".mkv" || ext == L".webm") return !std::memcmp(head, "\x1a\x45\xdf\xa3", 4);
    if (ext == L".wmv") return !std::memcmp(head, "\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\0\xaa\0\x62\xce\x6c", 16);
    return !std::memcmp(head + 4, "ftyp", 4) || !std::memcmp(head + 4, "moov", 4) ||
           !std::memcmp(head + 4, "mdat", 4) || !std::memcmp(head + 4, "wide", 4);
}

// Expose the locked MF sample as a read-only WIC source. The scaler requests
// just the rows it needs; no second full-sized RGB allocation is necessary.
class FrameSource final : public IWICBitmapSource {
    LONG refs_ = 1;
    ComPtr<IMFMediaBuffer> buffer_;
    ComPtr<IMF2DBuffer2> surface_;
    const BYTE* first_ = nullptr;
    LONG pitch_ = 0;
    UINT width_ = 0, height_ = 0;
    ~FrameSource() {
        if (surface_) surface_->Unlock2D();
        else if (buffer_) buffer_->Unlock();
    }
public:
    bool Lock(IMFMediaBuffer* buffer, LONG stride, UINT codedHeight, UINT w, UINT h) {
        if (!buffer || buffer_ || surface_ || !ValidSize(w, h) || codedHeight < h) return false;
        ComPtr<IMF2DBuffer2> surface;
        BYTE* row = nullptr;
        BYTE* data = nullptr;
        DWORD bytes = 0;
        pitch_ = stride;
        if (SUCCEEDED(buffer->QueryInterface(IID_PPV_ARGS(&surface))) &&
            SUCCEEDED(surface->Lock2DSize(MF2DBuffer_LockFlags_Read, &row, &pitch_, &data, &bytes))) {
            surface_ = std::move(surface);
        } else {
            pitch_ = stride;
            if (FAILED(buffer->Lock(&data, nullptr, &bytes))) return false;
            buffer_ = buffer;
        }
        // Verify the entire rectangle, including negative pitch, before
        // exposing any row. Unlock on every exit through COM lifetime.
        const Size step = static_cast<Size>(pitch_ < 0 ? -static_cast<LONGLONG>(pitch_) : pitch_);
        const Size span = step * (h - 1);
        const Size first = surface_ ? reinterpret_cast<std::uintptr_t>(row) - reinterpret_cast<std::uintptr_t>(data)
                                    : pitch_ < 0 ? step * (codedHeight - 1) : 0;
        const UINT rowBytes = w * 4;
        if (!data || first >= bytes || step < rowBytes ||
            (pitch_ < 0 ? first < span || first + rowBytes > bytes : first + span + rowBytes > bytes)) return false;
        first_ = data + first;
        width_ = w;
        height_ = h;
        return true;
    }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid != IID_IUnknown && iid != IID_IWICBitmapSource) return E_NOINTERFACE;
        *out = static_cast<IWICBitmapSource*>(this);
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return static_cast<ULONG>(InterlockedIncrement(&refs_)); }
    ULONG STDMETHODCALLTYPE Release() override {
        const LONG left = InterlockedDecrement(&refs_);
        if (!left) delete this;
        return static_cast<ULONG>(left);
    }
    HRESULT STDMETHODCALLTYPE GetSize(UINT* w, UINT* h) override {
        if (!w || !h) return E_POINTER;
        *w = width_; *h = height_; return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetPixelFormat(WICPixelFormatGUID* format) override {
        if (!format) return E_POINTER;
        *format = GUID_WICPixelFormat32bppBGR; return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetResolution(double* x, double* y) override {
        if (!x || !y) return E_POINTER;
        *x = *y = 96.0; return S_OK;
    }
    HRESULT STDMETHODCALLTYPE CopyPalette(IWICPalette*) override { return WINCODEC_ERR_PALETTEUNAVAILABLE; }
    HRESULT STDMETHODCALLTYPE CopyPixels(const WICRect* area, UINT stride, UINT bytes, BYTE* dst) override {
        if (!dst) return E_POINTER;
        const auto rect = area ? *area : WICRect{0, 0, static_cast<INT>(width_), static_cast<INT>(height_)};
        if (!first_ || rect.X < 0 || rect.Y < 0 || rect.Width < 1 || rect.Height < 1 ||
            static_cast<Size>(rect.X) + rect.Width > width_ || static_cast<Size>(rect.Y) + rect.Height > height_)
            return E_INVALIDARG;
        const auto rowBytes = static_cast<UINT>(rect.Width) * 4;
        if (stride < rowBytes || Size{stride} * (rect.Height - 1) + rowBytes > bytes)
            return WINCODEC_ERR_INSUFFICIENTBUFFER;
        for (int i = 0; i < rect.Height; ++i) {
            const auto* src = first_ + static_cast<std::ptrdiff_t>(pitch_) * (rect.Y + i) + rect.X * 4;
            std::memcpy(dst + static_cast<UINT>(i) * stride, src, rowBytes);
        }
        return S_OK;
    }
};

Bytes Video(IWICImagingFactory* wic, const LocalFile& file, const std::wstring& ext) {
    if (!VideoHeader(file, ext)) return {};
    Media media;
    ComPtr<IMFByteStream> stream;
    ComPtr<IMFAttributes> options;
    ComPtr<IMFSourceReader> reader;
    ComPtr<IMFMediaType> native, output;
    constexpr DWORD video = static_cast<DWORD>(MF_SOURCE_READER_FIRST_VIDEO_STREAM);
    UINT64 size = 0;
    // No URL resolver, playback session, audio decoder or audio renderer.
    if (!media.ready ||
        FAILED(media.file(MF_ACCESSMODE_READ, MF_OPENMODE_FAIL_IF_NOT_EXIST, MF_FILEFLAGS_NONE,
                          file.path.c_str(), &stream)) ||
        FAILED(media.attributes(&options, 2)) ||
        FAILED(options->SetUINT32(MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, TRUE)) ||
        FAILED(options->SetUINT32(MF_SOURCE_READER_DISABLE_DXVA, TRUE)) ||
        FAILED(media.reader(stream.Get(), options.Get(), &reader)) ||
        FAILED(reader->SetStreamSelection(static_cast<DWORD>(MF_SOURCE_READER_ALL_STREAMS), FALSE)) ||
        FAILED(reader->SetStreamSelection(video, TRUE)) ||
        FAILED(reader->GetNativeMediaType(video, 0, &native)) ||
        FAILED(native->GetUINT64(MF_MT_FRAME_SIZE, &size))) return {};
    const auto visibleW = static_cast<UINT>(size >> 32), visibleH = static_cast<UINT>(size);
    if (!ValidSize(visibleW, visibleH) || FAILED(media.type(&output)) ||
        FAILED(output->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video)) ||
        FAILED(output->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_RGB32)) ||
        FAILED(reader->SetCurrentMediaType(video, nullptr, output.Get()))) return {};
    // A reader can deliver stream ticks or a format change before its first sample.
    ComPtr<IMFSample> sample;
    for (unsigned i = 0; i < 16 && !sample; ++i) {
        DWORD flags = 0;
        if (FAILED(reader->ReadSample(video, 0, nullptr, &flags, nullptr, &sample)) ||
            (flags & MF_SOURCE_READERF_ERROR) || (!sample && (flags & MF_SOURCE_READERF_ENDOFSTREAM))) return {};
    }
    ComPtr<IMFMediaType> current;
    ComPtr<IMFMediaBuffer> buffer;
    GUID format{};
    if (!sample || FAILED(reader->GetCurrentMediaType(video, &current)) ||
        FAILED(current->GetGUID(MF_MT_SUBTYPE, &format)) || format != MFVideoFormat_RGB32 ||
        FAILED(current->GetUINT64(MF_MT_FRAME_SIZE, &size))) return {};
    const auto codedW = static_cast<UINT>(size >> 32), codedH = static_cast<UINT>(size);
    if (!ValidSize(codedW, codedH) || FAILED(sample->ConvertToContiguousBuffer(&buffer))) return {};
    const auto w = std::min(visibleW, codedW), h = std::min(visibleH, codedH);
    UINT32 stride = 0, rotation = 0;
    if (FAILED(current->GetUINT32(MF_MT_DEFAULT_STRIDE, &stride))) stride = codedW * 4;
    native->GetUINT32(MF_MT_VIDEO_ROTATION, &rotation);
    sample.Reset();
    reader.Reset();
    ComPtr<FrameSource> source;
    source.Attach(new FrameSource());
    if (!source->Lock(buffer.Get(), static_cast<LONG>(stride), codedH, w, h)) return {};
    const auto turn = rotation == 90 ? WICBitmapTransformRotate90 :
                      rotation == 180 ? WICBitmapTransformRotate180 :
                      rotation == 270 ? WICBitmapTransformRotate270 : WICBitmapTransformRotate0;
    return Export(wic, source.Get(), turn);
}
} // namespace

std::vector<unsigned char> ReadEngineFrameJpeg(const std::filesystem::path& file) {
    try {
        const auto ext = Extension(file);
        if (ext != L".pkg" && !IsVideo(ext) && !IsPicture(ext)) return {};
        LocalFile local;
        if (!local.Open(file)) return {};
        ComPtr<IWICImagingFactory> factory;
        if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                                    IID_PPV_ARGS(&factory)))) return {};
        if (IsPicture(ext)) {
            if (local.length > maxImageBytes) return {};
            return Picture(factory.Get(), local, 0, local.length);
        }
        auto result = ext == L".pkg" ? Scene(factory.Get(), local) : Video(factory.Get(), local, ext);
        if (result.empty()) return Preview(factory.Get(), local.path.parent_path());
        return result;
    } catch (...) { return {}; }
}
} // namespace lume::platform::windows

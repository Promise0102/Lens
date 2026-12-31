#include "platform/windows/dynamic_island/notification_icon.h"
#include <windows.h>
#include <shlobj.h>
#include <tlhelp32.h>
#include <cwchar>
#include <wincodec.h>
#include <wrl/client.h>
#include <algorithm>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <string>
#include <vector>

namespace lume::platform::windows {
namespace {
using Microsoft::WRL::ComPtr;
constexpr std::array<std::string_view, NotificationIconCache::Capacity> Keys{
    "qq", "wechat", "water", "stand", "sleep", "severe", "rain", "temperature", "preview", "off-work", "lume",
    "ai-codex", "ai-chatgpt", "ai-claude", "ai-cursor", "ai-gemini", "battery"};
// Only the canonical identity supplied by the receiver or Codex task reader
// selects a mark. Titles, message text and client-provided paths never do.
constexpr std::string_view AgentIcon(std::wstring_view app) {
    if (app==L"Codex") return "ai-codex";
    if (app==L"ChatGPT") return "ai-chatgpt";
    if (app==L"Claude") return "ai-claude";
    if (app==L"Cursor") return "ai-cursor";
    if (app==L"Gemini") return "ai-gemini";
    return {};
}
constexpr std::size_t MaxFileBytes = 512 * 1024;
constexpr UINT MaxDimension = 256;

std::shared_ptr<const WidgetBitmap> Convert(IWICImagingFactory* factory, IWICBitmapSource* input, std::string_view key) {
    ComPtr<IWICFormatConverter> converter;
    UINT width = 0, height = 0;
    if (FAILED(input->GetSize(&width, &height)) ||
        !width || !height || ((width > MaxDimension || height > MaxDimension) &&
            (key.substr(0,3)!="ai-" || width!=640 || height!=640)) ||
        FAILED(factory->CreateFormatConverter(&converter)) ||
        FAILED(converter->Initialize(input, GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone,
            nullptr, 0, WICBitmapPaletteTypeCustom))) return {};
    // Lobe ships 640-pixel PNGs. Apply the same cache and draw bounds as
    // the other notification marks, once per app, in premultiplied color.
    ComPtr<IWICBitmapScaler> scaler;
    IWICBitmapSource* source = converter.Get();
    if (width > MaxDimension) {
        width = height = 128;
        if (FAILED(factory->CreateBitmapScaler(&scaler)) ||
            FAILED(scaler->Initialize(source,width,height,WICBitmapInterpolationModeFant))) return {};
        source = scaler.Get();
    }
    auto bitmap = std::make_shared<WidgetBitmap>();
    bitmap->width = width; bitmap->height = height;
    bitmap->pixels.resize(static_cast<std::size_t>(width) * height);
    if (FAILED(source->CopyPixels(nullptr, width * 4, width * height * 4,
        reinterpret_cast<BYTE*>(bitmap->pixels.data())))) return {};
    return bitmap;
}

// Read the icon resource only from a matching local process in this session.
// Never launch an application, follow a notification path or save its icon.
std::shared_ptr<const WidgetBitmap> ChatIcon(IWICImagingFactory* factory, std::string_view key) {
    DWORD session = 0;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &session)) return {};
    const auto processes = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (processes == INVALID_HANDLE_VALUE) return {};
    PROCESSENTRY32W item{};
    item.dwSize = sizeof(item);
    HICON icon = nullptr;
    for (BOOL more = Process32FirstW(processes, &item); more; more = Process32NextW(processes, &item)) {
        if (key == "qq" ? _wcsicmp(item.szExeFile, L"QQ.exe") != 0 :
            (_wcsicmp(item.szExeFile, L"WeChat.exe") && _wcsicmp(item.szExeFile, L"Weixin.exe"))) continue;
        DWORD other = 0;
        if (!ProcessIdToSessionId(item.th32ProcessID, &other) || other != session) continue;
        const auto process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, item.th32ProcessID);
        if (!process) continue;
        wchar_t path[32768]{};
        DWORD length = static_cast<DWORD>(std::size(path));
        const auto read = QueryFullProcessImageNameW(process, 0, path, &length);
        CloseHandle(process);
        if (!read || length < 4 || path[1] != L':' || path[2] != L'\\' ||
            _wcsicmp(std::wcsrchr(path, L'\\') + 1, item.szExeFile)) continue;
        const wchar_t root[] = {path[0], L':', L'\\', 0};
        if (GetDriveTypeW(root) != DRIVE_FIXED) continue;
        SHDefExtractIconW(path, 0, 0, &icon, nullptr, 128);
        if (icon) break;
    }
    CloseHandle(processes);
    if (!icon) return {};
    ComPtr<IWICBitmap> source;
    const auto result = factory->CreateBitmapFromHICON(icon, &source);
    DestroyIcon(icon);
    return SUCCEEDED(result) ? Convert(factory, source.Get(), key) : nullptr;
}

std::shared_ptr<const WidgetBitmap> Decode(std::string_view key) {
    if (key == "battery") {
        WidgetCanvas canvas;
        if (!canvas.Begin(32, 32, 384)) return {};
        constexpr auto red = 0xe94a41;
        canvas.Rounded({0, 0, 32, 32}, 8, red);
        canvas.Rounded({4, 10, 22, 12}, 3, 0xffffff);
        canvas.Rounded({6, 12, 18, 8}, 1.5f, red);
        canvas.Rounded({7, 13, 4, 6}, 1, 0xffffff);
        canvas.Rounded({27, 14, 2, 4}, 1, 0xffffff);
        auto icon = std::make_shared<WidgetBitmap>();
        return canvas.Finish(*icon) ? icon : nullptr;
    }
    ComPtr<IWICImagingFactory> factory;
    if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&factory)))) return {};
    if (key == "qq" || key == "wechat") {
        if (auto icon = ChatIcon(factory.Get(), key)) return icon;
        key = key == "qq" ? "chat-blue" : "chat-green";
    }
    wchar_t executable[32768]{};
    const DWORD length = GetModuleFileNameW(nullptr, executable, static_cast<DWORD>(std::size(executable)));
    if (!length || length >= std::size(executable)) return {};
    const auto path = std::filesystem::path(executable).parent_path() / L"ui" / L"assets" / L"notifications" /
        (std::wstring(key.begin(), key.end()) + L".png");
    std::ifstream file(path, std::ios::binary | std::ios::ate);
    if (!file) return {};
    const auto lengthBytes = file.tellg();
    if (lengthBytes <= 0 || lengthBytes > static_cast<std::streamoff>(MaxFileBytes)) return {};
    std::vector<BYTE> bytes(static_cast<std::size_t>(lengthBytes));
    file.seekg(0, std::ios::beg);
    if (!file.read(reinterpret_cast<char*>(bytes.data()), static_cast<std::streamsize>(bytes.size()))) return {};
    // Reject other formats before allowing WIC to select a decoder.
    constexpr std::array<BYTE, 8> signature{0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a};
    if (bytes.size() < signature.size() || !std::equal(signature.begin(), signature.end(), bytes.begin())) return {};
    ComPtr<IWICStream> stream;
    ComPtr<IWICBitmapDecoder> decoder; ComPtr<IWICBitmapFrameDecode> frame;
    UINT frames = 0; GUID format{};
    if (FAILED(factory->CreateStream(&stream)) ||
        FAILED(stream->InitializeFromMemory(bytes.data(), static_cast<DWORD>(bytes.size()))) ||
        FAILED(factory->CreateDecoderFromStream(stream.Get(), nullptr, WICDecodeMetadataCacheOnDemand, &decoder)) ||
        FAILED(decoder->GetContainerFormat(&format)) || !IsEqualGUID(format, GUID_ContainerFormatPng) ||
        FAILED(decoder->GetFrameCount(&frames)) || frames != 1 ||
        FAILED(decoder->GetFrame(0, &frame))) return {};
    return Convert(factory.Get(), frame.Get(), key);
}
} // namespace

std::shared_ptr<const WidgetBitmap> NotificationIconCache::Load(std::string_view key,std::wstring_view app) {
    if(key=="ai")key=AgentIcon(app);
    const auto found = std::find(Keys.begin(), Keys.end(), key);
    if (found == Keys.end()) return {};
    const auto index = static_cast<std::size_t>(found - Keys.begin());
    if (!attempted_[index]) {
        attempted_[index] = true;
        bitmaps_[index] = Decode(*found);
    }
    return bitmaps_[index];
}
void NotificationIconCache::Clear() {
    bitmaps_ = {}; attempted_ = {};
}
} // namespace lume::platform::windows

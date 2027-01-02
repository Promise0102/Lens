#include "tray_icon_source.h"
#include "../material/capture_access.h"
#include "../widget_ui/widget_canvas.h"

#include <d3d11.h>
#include <dwmapi.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <cstring>
#include <cwchar>
#include <utility>

namespace lume::platform::windows::control_center {
namespace {
namespace Capture = winrt::Windows::Graphics::Capture;
using FrameSize = winrt::Windows::Graphics::SizeInt32;
using WinDevice = winrt::Windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
constexpr auto PixelFormat = winrt::Windows::Graphics::DirectX::DirectXPixelFormat::B8G8R8A8UIntNormalized;
constexpr int BufferCount = 2;

constexpr bool BoundedSize(std::int64_t width, std::int64_t height) noexcept {
    return width >= 0 && height >= 0 && width <= 2048 && height <= 2048 && width * height <= 2 * 1024 * 1024;
}

constexpr bool PanelSize(std::int64_t width, std::int64_t height) noexcept {
    return width >= 8 && height >= 8 && BoundedSize(width, height);
}

DWORD TrayProcess(HWND window) noexcept {
    if (!window || GetAncestor(window, GA_ROOT) != window || !IsWindowVisible(window) || IsIconic(window)) return 0;
    wchar_t name[80]{};
    if (!GetClassNameW(window, name, ARRAYSIZE(name)) ||
        (std::wcscmp(name, L"TopLevelWindowForOverflowXamlIsland") && std::wcscmp(name, L"NotifyIconOverflowWindow"))) return 0;
    DWORD owner = 0, taskbar = 0, shell = 0;
    if (!GetWindowThreadProcessId(window, &owner) || !owner ||
        !GetWindowThreadProcessId(FindWindowW(L"Shell_TrayWnd", nullptr), &taskbar) || taskbar != owner ||
        !GetWindowThreadProcessId(GetShellWindow(), &shell) || shell != owner) return 0;

    DWORD cloaked = 0;
    if (FAILED(DwmGetWindowAttribute(window, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) || cloaked) return 0;
    if (GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_LAYERED) {
        BYTE alpha = 255;
        DWORD flags = 0;
        if (GetLayeredWindowAttributes(window, nullptr, &alpha, &flags) && (flags & LWA_ALPHA) && !alpha) return 0;
    }
    RECT bounds{}, visible{};
    MONITORINFO monitor{sizeof(monitor)};
    if (!GetWindowRect(window, &bounds) ||
        !PanelSize(std::int64_t(bounds.right) - bounds.left, std::int64_t(bounds.bottom) - bounds.top) ||
        !GetMonitorInfoW(MonitorFromRect(&bounds, MONITOR_DEFAULTTONULL), &monitor) ||
        !IntersectRect(&visible, &bounds, &monitor.rcMonitor) ||
        visible.right - visible.left < 8 || visible.bottom - visible.top < 8) return 0;
    return owner;
}

struct Apartment {
    Apartment() { winrt::init_apartment(winrt::apartment_type::multi_threaded); }
    ~Apartment() { winrt::uninit_apartment(); }
};
}  // namespace

struct TrayIconSource::State {
    Apartment apartment;  // Released after the final WinRT reference.
    HWND window = nullptr;
    DWORD owner = 0;
    winrt::com_ptr<ID3D11Device> device;
    winrt::com_ptr<ID3D11DeviceContext> context;
    WinDevice winDevice{nullptr};
    Capture::GraphicsCaptureItem item{nullptr};
    Capture::Direct3D11CaptureFramePool pool{nullptr};
    Capture::GraphicsCaptureSession session{nullptr};
    FrameSize poolSize{}, stagedSize{};
    winrt::com_ptr<ID3D11Texture2D> staging;
    bool pending = false;

    ~State() {
        try { if (session) session.Close(); } catch (...) {}
        try { if (pool) pool.Close(); } catch (...) {}
    }

    bool Open() {
        // Only CheckAccess is allowed here. The tray never initiates a prompt.
        lume_glass::RequireMaterialCaptureAccess(true);
        if (!Capture::GraphicsCaptureSession::IsSupported()) return false;
        auto interop = winrt::get_activation_factory<Capture::GraphicsCaptureItem, IGraphicsCaptureItemInterop>();
        if (TrayProcess(window) != owner) return false;
        winrt::check_hresult(interop->CreateForWindow(window, winrt::guid_of<Capture::GraphicsCaptureItem>(),
                                                      winrt::put_abi(item)));
        poolSize = item.Size();
        if (!PanelSize(poolSize.Width, poolSize.Height)) return false;

        winrt::check_hresult(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION, device.put(), nullptr, context.put()));
        winrt::com_ptr<IInspectable> inspectable;
        winrt::check_hresult(CreateDirect3D11DeviceFromDXGIDevice(device.as<IDXGIDevice>().get(), inspectable.put()));
        winDevice = inspectable.as<WinDevice>();
        pool = Capture::Direct3D11CaptureFramePool::CreateFreeThreaded(winDevice, PixelFormat, BufferCount, poolSize);
        session = pool.CreateCaptureSession(item);
        session.IsCursorCaptureEnabled(false);
        lume_glass::StartMaterialCapture(session, [this] {
            const auto status = lume_glass::MaterialCaptureAccessStatus(true);
            return TrayProcess(window) == owner ? status : -1;
        }, [] { return static_cast<HRESULT>(winrt::to_hresult()); });
        return true;
    }

    // A shrinking flyout can deliver its only complete, settled frame in a
    // larger pool texture. Copy the content rectangle before returning it.
    bool CopyFrame(const Capture::Direct3D11CaptureFrame& frame, FrameSize content) {
        auto access = frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
        winrt::com_ptr<ID3D11Texture2D> source;
        winrt::check_hresult(access->GetInterface(IID_PPV_ARGS(source.put())));
        D3D11_TEXTURE2D_DESC desc{};
        source->GetDesc(&desc);
        if (desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM || desc.SampleDesc.Count != 1)
            winrt::throw_hresult(E_INVALIDARG);
        const auto width = static_cast<UINT>(content.Width), height = static_cast<UINT>(content.Height);
        if (desc.Width < width || desc.Height < height) return false;
        if (!staging || stagedSize.Width != content.Width || stagedSize.Height != content.Height) {
            staging = nullptr;
            const D3D11_TEXTURE2D_DESC target{width, height, 1, 1, desc.Format, {1, 0},
                D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ, 0};
            winrt::check_hresult(device->CreateTexture2D(&target, nullptr, staging.put()));
            stagedSize = content;
        }
        const D3D11_BOX region{0, 0, 0, width, height, 1};
        context->CopySubresourceRegion(staging.get(), 0, 0, 0, 0, source.get(), 0, &region);
        context->Flush();  // No swap chain to submit the copy for us.
        return true;
    }

    bool QueueCopy() {
        auto frame = pool.TryGetNextFrame();
        if (!frame) return false;
        auto content = frame.ContentSize();
        if (auto newer = pool.TryGetNextFrame()) {
            const auto latest = newer.ContentSize();
            // A zero-sized animation sample must not displace a useful frame.
            if (BoundedSize(latest.Width, latest.Height) && !PanelSize(latest.Width, latest.Height)) {
                newer.Close();
            } else {
                frame.Close();
                frame = std::move(newer);
                content = latest;
            }
        }
        if (!PanelSize(content.Width, content.Height)) {
            frame.Close();
            if (BoundedSize(content.Width, content.Height)) return false;
            winrt::throw_hresult(E_INVALIDARG);
        }
        pending = CopyFrame(frame, content);
        frame.Close();
        if (!pending && (content.Width > poolSize.Width || content.Height > poolSize.Height)) {
            // Only clipped frames need a larger pool. Release all borrowed
            // surfaces first, and keep the new allocation within PanelSize.
            frame = nullptr;
            staging = nullptr;
            pool.Recreate(winDevice, PixelFormat, BufferCount, content);
            poolSize = content;
        }
        return pending;
    }

    bool Read(WidgetBitmap& pixels) {
        lume_glass::RequireMaterialCaptureAccess();
        // Keep a pending copy across polls, even if the panel is now static
        // and WGC will not send another frame.
        if (!pending && !QueueCopy()) return false;
        D3D11_MAPPED_SUBRESOURCE mapped{};
        const auto hr = context->Map(staging.get(), 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, &mapped);
        if (hr == DXGI_ERROR_WAS_STILL_DRAWING) return false;
        winrt::check_hresult(hr);
        struct Unmap {
            State& state;
            ~Unmap() { state.context->Unmap(state.staging.get(), 0); }
        } unmap{*this};
        pending = false;
        const auto width = static_cast<unsigned>(stagedSize.Width), height = static_cast<unsigned>(stagedSize.Height);
        const auto bytes = width * sizeof(std::uint32_t);
        if (!mapped.pData || mapped.RowPitch < bytes) winrt::throw_hresult(E_UNEXPECTED);
        pixels.pixels.resize(static_cast<std::size_t>(width) * height);
        for (unsigned y = 0; y < height; ++y) {
            const auto* row = static_cast<const BYTE*>(mapped.pData) + static_cast<std::size_t>(y) * mapped.RowPitch;
            std::memcpy(pixels.pixels.data() + y * width, row, bytes);
        }
        pixels.width = width;
        pixels.height = height;
        return true;
    }
};

TrayIconSource::TrayIconSource() noexcept = default;
TrayIconSource::~TrayIconSource() = default;

bool TrayIconSource::Start(HWND overflow) noexcept {
    state_.reset();
    const auto owner = TrayProcess(overflow);
    if (!owner) return false;
    try {
        auto state = std::make_unique<State>();
        state->window = overflow;
        state->owner = owner;
        if (!state->Open()) return false;
        state_ = std::move(state);
        return true;
    } catch (...) { return false; }
}

bool TrayIconSource::Next(WidgetBitmap& pixels) noexcept {
    if (!state_) return false;
    try {
        if (TrayProcess(state_->window) == state_->owner) return state_->Read(pixels);
    } catch (...) {}
    state_.reset();
    return false;
}
}  // namespace lume::platform::windows::control_center

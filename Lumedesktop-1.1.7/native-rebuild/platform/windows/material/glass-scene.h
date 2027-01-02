#pragma once

#include "desktop-window.h"
#include "../lume_window_ids.h"
#include "../tray_window_ids.h"

// Window capture supplies pixels before glass composition, including the area
// beneath a stationary lens. Monitor capture of that area contains glass itself.
class GlassScene {
  using Capture = GlassCaptureRegistry::Capture;
  using Graphics = GlassCaptureRegistry::Graphics;
  struct Layer {
    std::shared_ptr<Capture> capture;
    std::shared_ptr<lume_glass::FrameNotifications::Subscription> subscription;
    ULONGLONG lastUsed = 0;
    ULONGLONG openedAt = 0;
    ULONGLONG revision = 0;
  };
  struct Source {
    HWND window;
    RECT bounds;
    bool needed;
    bool desktopHost;
    bool desktopIconView;
    bool nativeSurface;
    std::shared_ptr<GlassCaptureRegistry::SurfaceFeed> surface;
    // The redraw of `surface` this source was collected at. It has to be a
    // copy: the feed object is shared with the previous scene's sources, so
    // comparing through the pointer compares a number with itself, and a
    // glass kept what the one below it had drawn before (its shadow carries
    // the desktop behind it, e.g. icons that have since been hidden).
    ULONGLONG surfaceRevision = 0;
  };
  std::shared_ptr<Graphics> graphics;
  std::shared_ptr<lume_glass::WakeSignal> wake;
  ComPtr<ID3D11Texture2D> texture;
  ComPtr<ID3D11ShaderResourceView> view;
  ComPtr<ID3D11RenderTargetView> target;
  // Optional reduced-resolution copy of the composed scene, used as the
  // material's backdrop so a wide lens shows a softer field (see Render).
  ComPtr<ID3D11Texture2D> backdrop;
  ComPtr<ID3D11ShaderResourceView> backdropView;
  ComPtr<ID3D11RenderTargetView> backdropTarget;
  int backdropWidth = 0, backdropHeight = 0;
  int backdropScale = 1;
  ComPtr<ID3D11PixelShader> blit, clear;
  ComPtr<ID3D11BlendState> blend;
  std::unordered_map<HWND, std::unique_ptr<Layer>> layers;
  std::unordered_map<HWND, ULONGLONG> retryAfter;
  // Wakes this scene when a glass below it redraws.
  std::unordered_map<std::shared_ptr<GlassCaptureRegistry::SurfaceFeed>,
      std::shared_ptr<lume_glass::FrameNotifications::Subscription>> feedSubscriptions;
  int left = 0, top = 0, width = 1, height = 1;
  std::vector<Source> previousSources;
  RECT previousLens{};
  bool pendingScene = false;
  bool presentable = false;
  HWND trayPanel = nullptr;

  static bool ShellOverflow(HWND window) {
    wchar_t name[64]{};
    DWORD shell = 0, pid = 0;
    return GetClassNameW(window, name, ARRAYSIZE(name)) &&
        (!wcscmp(name, L"TopLevelWindowForOverflowXamlIsland") || !wcscmp(name, L"NotifyIconOverflowWindow")) &&
        GetAncestor(window, GA_ROOT) == window && GetWindowThreadProcessId(GetShellWindow(), &shell) && shell &&
        GetWindowThreadProcessId(window, &pid) && pid == shell;
  }

  static bool Bounds(HWND hwnd, RECT* bounds) {
    if (FAILED(DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, bounds, sizeof(*bounds))))
      return GetWindowRect(hwnd, bounds) != FALSE;
    return true;
  }

  std::vector<Source> SourcesBelow(HWND owner, HWND surface, const RECT& lens) {
    std::vector<Source> sources;
    std::vector<HWND> lowerGlassOwners;
    const HWND desktopHost = FindDesktopHost();
    const HWND desktopIconView = FindDesktopIconView(desktopHost);
    // Keep the normal scene anchor and all intervening windows. Omit only
    // this panel's own Explorer flyout, before it can occlude the background.
    const HWND overflow = trayPanel && owner == trayPanel
        ? static_cast<HWND>(GetPropW(trayPanel, lume::window_ids::TrayOverflowSourceProp)) : nullptr;
    // Opening a nearby stream allocates full-window WGC buffers, even if none
    // of its pixels are sampled. Only capture the lens and its optical margin.
    std::vector<RECT> uncovered = {lens};
    for (HWND hwnd = GetWindow(owner, GW_HWNDNEXT); hwnd; hwnd = GetWindow(hwnd, GW_HWNDNEXT)) {
      if (hwnd == overflow && ShellOverflow(hwnd)) continue;
      const bool isDesktopHost = hwnd == desktopHost;
      // Add Explorer's desktop layers explicitly below. Their child view is
      // not part of the top-level Z-order walk, and treating the parent as a
      // normal opaque window can hide the icon layer from the lens.
      if (isDesktopHost) continue;
      if (hwnd == surface || !IsWindow(hwnd) || IsIconic(hwnd) ||
          (!IsWindowVisible(hwnd) && !isDesktopHost)) continue;
      const bool glassOwner = GetPropW(hwnd, lume::window_ids::GlassOwnerProp) != nullptr;
      const HWND surfaceOwner = reinterpret_cast<HWND>(GetPropW(hwnd, lume::window_ids::GlassSurfaceOwnerProp));
      // A surface is eligible only after its owner was seen below this lens.
      // This excludes our own surface and stale surfaces during Z-order changes.
      if (surfaceOwner && std::find(lowerGlassOwners.begin(), lowerGlassOwners.end(), surfaceOwner) == lowerGlassOwners.end()) continue;
      if (glassOwner) lowerGlassOwners.push_back(hwnd);
      const LONG extended = GetWindowLongW(hwnd, GWL_EXSTYLE);
      if (!isDesktopHost && !surfaceOwner && !glassOwner &&
          (extended & (WS_EX_TRANSPARENT | WS_EX_NOACTIVATE)) == (WS_EX_TRANSPARENT | WS_EX_NOACTIVATE)) continue;
      if (extended & WS_EX_LAYERED) {
        COLORREF key = 0; BYTE alpha = 255; DWORD flags = 0;
        if (GetLayeredWindowAttributes(hwnd, &key, &alpha, &flags) && (flags & LWA_ALPHA) && alpha == 0) continue;
      }
      DWORD cloaked = 0;
      if (SUCCEEDED(DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) && cloaked) continue;
      wchar_t name[128]{};
      GetClassNameW(hwnd, name, ARRAYSIZE(name));
      if (wcscmp(name, L"LumeNativeGlassSurfaceV3") == 0 && !surfaceOwner) continue;
      const bool nativeSurface = surfaceOwner != nullptr;
      const auto surface = nativeSurface ? g_glassCaptureRegistry.Surface(hwnd) : nullptr;
      // Native surfaces are composited from their shared output, not captured
      // through WGC. Until published, use the transparent owner temporarily.
      if (nativeSurface && (!surface || !surface->view)) continue;
      RECT bounds{};
      if (nativeSurface) bounds = surface->bounds;
      else if (!Bounds(hwnd, &bounds) || IsRectEmpty(&bounds)) continue;
      if (IsRectEmpty(&bounds)) continue;
      RECT coverage = bounds;
      if (surfaceOwner && !Bounds(surfaceOwner, &coverage)) continue;
      const auto plan = lume_glass::glass_coverage(lens, coverage, nativeSurface, glassOwner,
          extended & WS_EX_LAYERED, uncovered.data(), uncovered.size());
      if (!plan.visible) continue;
      sources.push_back({hwnd, bounds, plan.needed != 0, false, false, nativeSurface, surface,
          surface ? surface->revision.load() : 0});
      if (plan.subtract) {
        std::vector<RECT> remaining;
        remaining.reserve(uncovered.size());
        for (const auto& region : uncovered) {
          const auto pieces = lume_glass::glass_subtract(region, plan.interior);
          remaining.insert(remaining.end(), pieces.rects, pieces.rects + pieces.count);
        }
        uncovered = std::move(remaining);
      }
      if (uncovered.empty()) break;
    }
    // Graphics Capture accepts the top-level Explorer host reliably. A direct
    // capture of SHELLDLL_DefView is not guaranteed to produce frames because
    // it is a child window, so use it as an icon-presence anchor while the
    // parent supplies the already-composed wallpaper + icon pixels.
    auto appendDesktopLayer = [&](HWND window, bool isHost, bool containsIcons) {
      if (!window || std::any_of(sources.begin(), sources.end(), [window](const Source& source) {
            return source.window == window;
          })) return;
      RECT bounds{};
      if (!Bounds(window, &bounds) || IsRectEmpty(&bounds)) {
        const HMONITOR monitor = MonitorFromRect(&lens, MONITOR_DEFAULTTONEAREST);
        MONITORINFO info = {sizeof(MONITORINFO)};
        if (!monitor || !GetMonitorInfoW(monitor, &info)) bounds = lens;
        else bounds = info.rcMonitor;
      }
      RECT overlap{};
      if (IntersectRect(&overlap, &bounds, &lens))
        sources.push_back({window, bounds, true, isHost, containsIcons, false, nullptr, 0});
    };
    // A fully opaque app already covering the optical margin makes Explorer
    // irrelevant. Capturing it anyway keeps a static lens awake when wallpaper
    // animates (and needlessly allocates another full-desktop capture stream).
    if (!uncovered.empty()) appendDesktopLayer(desktopHost, true, desktopIconView != nullptr);
    return sources;
  }

  Layer* OpenLayer(HWND hwnd) {
    auto found = layers.find(hwnd);
    if (found != layers.end()) return found->second.get();
    if (retryAfter[hwnd] > GetTickCount64() || !graphics) return nullptr;
    auto capture = g_glassCaptureRegistry.AcquireCapture(hwnd, graphics);
    if (!capture) {
      retryAfter[hwnd] = lume_glass::glass_capture_retry(GetTickCount64());
      return nullptr;
    }
    auto layer = std::make_unique<Layer>();
    layer->openedAt = GetTickCount64();
    layer->capture = std::move(capture);
    layer->subscription = layer->capture->notifications->Subscribe(wake);
    auto* result = layer.get();
    layers.emplace(hwnd, std::move(layer));
    retryAfter.erase(hwnd);
    return result;
  }

  bool UpdateLayer(Layer* layer) {
    if (!layer || !layer->capture || !graphics) return false;
    // Another scene may have dequeued the new frame. Each consumer must still
    // invalidate its own scene texture when it observes that revision.
    if (layer->revision != layer->capture->revision) ++captureFrames;
    layer->revision = layer->capture->revision;
    return !layer->capture->failed;
  }

public:
  explicit GlassScene(HWND owner) {
    DWORD pid = 0;
    if (lume::window_ids::IsClass(owner, lume::window_ids::TrayPanelClass) &&
        GetWindowThreadProcessId(owner, &pid) && pid == GetCurrentProcessId()) trayPanel = owner;
  }

  unsigned sourceCount = 0, readyCount = 0, captureFrames = 0, deferredScenes = 0;
  unsigned desktopIconSources = 0, desktopIconReady = 0;
  ~GlassScene() {
    layers.clear();
    if (graphics) {
      g_glassCaptureRegistry.ReleaseGraphics();
      graphics.reset();
    }
  }

  bool Initialize(const std::shared_ptr<Graphics>& sharedGraphics, const std::shared_ptr<lume_glass::WakeSignal>& wakeSignal,
      int x, int y, int w, int h) {
    left = x; top = y; width = w; height = h;
    graphics = sharedGraphics;
    wake = wakeSignal;
    auto* device = graphics ? graphics->device.Get() : nullptr;
    auto* context = graphics ? graphics->context.Get() : nullptr;
    try {
      if (!device || !context) return false;
      namespace shaders = lume_material_bytecode;
      winrt::check_hresult(graphics->PixelProgram(Graphics::SceneBlit, shaders::sceneBlit, blit.GetAddressOf()));
      winrt::check_hresult(graphics->PixelProgram(Graphics::SceneClear, shaders::sceneClear, clear.GetAddressOf()));
      D3D11_BLEND_DESC blendDesc{};
      auto& b = blendDesc.RenderTarget[0];
      b.BlendEnable = TRUE; b.SrcBlend = b.SrcBlendAlpha = D3D11_BLEND_ONE;
      b.DestBlend = b.DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
      b.BlendOp = b.BlendOpAlpha = D3D11_BLEND_OP_ADD;
      b.RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL;
      winrt::check_hresult(device->CreateBlendState(&blendDesc, blend.GetAddressOf()));
      return true;
    } catch (const winrt::hresult_error& error) { LogNative("SceneInit", error.code()); return false; }
  }

  template<class BindPipeline>
  bool Render(HWND owner, HWND surface, const RECT& lens, ID3D11Device* device, ID3D11DeviceContext* context,
      std::unique_lock<lume::material::ContextMutex>& contextLock,BindPipeline&& bindPipeline) {
    const auto visible = SourcesBelow(owner, surface, lens);
    const unsigned beforeFrames = captureFrames;
    bool changed = pendingScene || !texture || !EqualRect(&lens, &previousLens) || visible.size() != previousSources.size();
    if (!changed) {
      for (size_t i = 0; i < visible.size(); ++i) {
        if (visible[i].window != previousSources[i].window ||
            !EqualRect(&visible[i].bounds, &previousSources[i].bounds) ||
            visible[i].surface != previousSources[i].surface ||
            visible[i].surfaceRevision != previousSources[i].surfaceRevision) { changed = true; break; }
      }
    }
    for (auto it = feedSubscriptions.begin(); it != feedSubscriptions.end();) {
      if (std::none_of(visible.begin(), visible.end(), [&](const Source& source) { return source.surface == it->first; }))
        it = feedSubscriptions.erase(it);
      else ++it;
    }
    for (const auto& source : visible) {
      if (!source.surface || !wake) continue;
      auto& subscription = feedSubscriptions[source.surface];
      if (!subscription) subscription = source.surface->notifications->Subscribe(wake);
    }
    // WGC dequeue/Close/Recreate and first-session startup can enter the OS.
    // Keep these out of the shared immediate-context lock so a slow capture
    // does not stall every other material worker.
    context->ClearState();contextLock.unlock();
    try {
      for(const auto& source:visible) {
        if(source.nativeSurface)continue;
        if(auto* layer=OpenLayer(source.window)) {
          layer->lastUsed=GetTickCount64();
          g_glassCaptureRegistry.Update(layer->capture,graphics);
        }
      }
    }catch(...){contextLock.lock();bindPipeline();throw;}
    contextLock.lock();bindPipeline();
    const unsigned beforeReady = readyCount;
    lume_glass::Counts counts{};
    for (const auto& source : visible) {
      if (source.nativeSurface) {
        lume_glass::glass_feed(&counts, source.needed, source.desktopIconView,
            source.surface && source.surface->view, false, 0);
        continue;
      }
      const auto found = layers.find(source.window);
      auto* layer = found == layers.end() ? nullptr : found->second.get();
      if (layer) {
        layer->lastUsed = GetTickCount64();
        if (!UpdateLayer(layer)) {
          layers.erase(found);
          layer = nullptr;
        }
      }
      lume_glass::glass_feed(&counts, source.needed, source.desktopIconView,
          layer && layer->capture->view, layer != nullptr, layer ? GetTickCount64() - layer->openedAt : 0);
    }
    sourceCount = counts.sources;
    readyCount = counts.ready;
    desktopIconSources = counts.icons;
    desktopIconReady = counts.readyIcons;
    for (auto it = layers.begin(); it != layers.end();) {
      if (!IsWindow(it->first) || GetTickCount64() - it->second->lastUsed > 500) it = layers.erase(it);
      else ++it;
    }
    for (auto it = retryAfter.begin(); it != retryAfter.end();) {
      if (!IsWindow(it->first)) it = retryAfter.erase(it);
      else ++it;
    }
    // Retirement only enqueues the unused captures. The cleanup worker closes
    // them and flushes/trims after their COM resources have actually released.
    g_glassCaptureRegistry.Prune();
    // A new WGC session has no pixels until its first asynchronous frame.
    // Keep the committed scene intact during that handoff; clearing it or
    // hiding the surface makes the entire material flash at contact. A broken
    // source must not indefinitely freeze otherwise healthy background feeds.
    const auto step = lume_glass::glass_scene_step(&counts, changed, captureFrames, beforeFrames, beforeReady);
    pendingScene = step == lume_glass::SceneStep::Defer;
    if (pendingScene) ++deferredScenes;
    if (step != lume_glass::SceneStep::Redraw) return false;
    previousSources = visible;
    previousLens = lens;
    left = lens.left; top = lens.top;
    const auto plan = lume_glass::glass_texture(lens);
    const int nextWidth = plan.size.cx, nextHeight = plan.size.cy;
    if (!texture || nextWidth != width || nextHeight != height) {
      view.Reset(); target.Reset(); texture.Reset();
      backdrop.Reset(); backdropView.Reset(); backdropTarget.Reset();
      backdropWidth = backdropHeight = 0;
      width = nextWidth; height = nextHeight;
      D3D11_TEXTURE2D_DESC desc{};
      // Mipmapped: a wide frost (the Dock's) reads a downsampled level, so fine
      // wallpaper detail averages out instead of aliasing into grain. All other
      // consumers sample level 0 explicitly.
      desc.Width = width; desc.Height = height; desc.ArraySize = 1; desc.MipLevels = 0;
      desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM; desc.SampleDesc.Count = 1;
      desc.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
      desc.MiscFlags = D3D11_RESOURCE_MISC_GENERATE_MIPS;
      winrt::check_hresult(device->CreateTexture2D(&desc, nullptr, texture.GetAddressOf()));
      winrt::check_hresult(device->CreateShaderResourceView(texture.Get(), nullptr, view.GetAddressOf()));
      winrt::check_hresult(device->CreateRenderTargetView(texture.Get(), nullptr, target.GetAddressOf()));
    }
    // The scene needs only the sampled region, not a virtual-desktop-sized
    // allocation for every widget. Source viewports retain screen coordinates.
    context->OMSetRenderTargets(1, target.GetAddressOf(), nullptr);
    context->OMSetBlendState(nullptr, nullptr, 0xffffffff);
    context->RSSetScissorRects(1, &plan.scissor);
    D3D11_VIEWPORT full = {0, 0, static_cast<float>(width), static_cast<float>(height), 0, 1};
    context->RSSetViewports(1, &full);
    context->PSSetShader(clear.Get(), nullptr, 0);
    context->Draw(3, 0);
    context->OMSetBlendState(blend.Get(), nullptr, 0xffffffff);
    context->PSSetShader(blit.Get(), nullptr, 0);
    for (auto it = visible.rbegin(); it != visible.rend(); ++it) {
      if (!it->needed) continue;
      ID3D11ShaderResourceView* sourceView = nullptr;
      if (it->nativeSurface) {
        if (it->surface) sourceView = it->surface->view.Get();
      } else {
        const auto found = layers.find(it->window);
        if (found != layers.end() && found->second->capture) sourceView = found->second->capture->view.Get();
      }
      if (!sourceView) continue;
      const auto v = lume_glass::glass_viewport(it->bounds, {left, top});
      D3D11_VIEWPORT viewport = {v.x, v.y, v.width, v.height, 0, 1};
      context->RSSetViewports(1, &viewport);
      context->PSSetShaderResources(0, 1, &sourceView);
      context->Draw(3, 0);
      ID3D11ShaderResourceView* empty = nullptr;
      context->PSSetShaderResources(0, 1, &empty);
    }
    // A reduced-resolution backdrop widens the blur for large frosted panels.
    const auto background = lume_glass::glass_backdrop(width, height, backdropScale,
        backdropWidth, backdropHeight, backdropView.Get() != nullptr);
    if (view && background.allocate) {
      backdrop.Reset(); backdropView.Reset(); backdropTarget.Reset();
      backdropWidth = background.width;
      backdropHeight = background.height;
      D3D11_TEXTURE2D_DESC desc{};
      desc.Width = backdropWidth; desc.Height = backdropHeight;
      desc.ArraySize = desc.MipLevels = 1;
      desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM; desc.SampleDesc.Count = 1;
      desc.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
      if (FAILED(device->CreateTexture2D(&desc, nullptr, backdrop.GetAddressOf())) ||
          FAILED(device->CreateShaderResourceView(backdrop.Get(), nullptr, backdropView.GetAddressOf())) ||
          FAILED(device->CreateRenderTargetView(backdrop.Get(), nullptr, backdropTarget.GetAddressOf()))) {
        backdrop.Reset(); backdropView.Reset(); backdropTarget.Reset();
        backdropWidth = backdropHeight = 0;
      }
    }
    if (backdropView) {
      context->OMSetRenderTargets(1, backdropTarget.GetAddressOf(), nullptr);
      context->OMSetBlendState(nullptr, nullptr, 0xffffffff);
      RECT all = {0, 0, backdropWidth, backdropHeight};
      context->RSSetScissorRects(1, &all);
      D3D11_VIEWPORT down = {0, 0, static_cast<float>(backdropWidth),
          static_cast<float>(backdropHeight), 0, 1};
      context->RSSetViewports(1, &down);
      context->PSSetShader(blit.Get(), nullptr, 0);
      context->PSSetShaderResources(0, 1, view.GetAddressOf());
      context->Draw(3, 0);
      ID3D11ShaderResourceView* empty = nullptr;
      context->PSSetShaderResources(0, 1, &empty);
    }
    context->OMSetRenderTargets(0, nullptr, nullptr);
    if (view) context->GenerateMips(view.Get());
    context->OMSetBlendState(nullptr, nullptr, 0xffffffff);
    presentable = readyCount > 0;
    return true;
  }

  static bool HasDesktopView(HWND hwnd) {
    return hwnd && FindWindowExW(hwnd, nullptr, L"SHELLDLL_DefView", nullptr) != nullptr;
  }

  static HWND FindDesktopIconView(HWND host) {
    if (!host) return nullptr;
    HWND view = FindWindowExW(host, nullptr, L"SHELLDLL_DefView", nullptr);
    if (view) return view;
    HWND result = nullptr;
    EnumChildWindows(host, [](HWND hwnd, LPARAM data) -> BOOL {
      wchar_t name[64]{};
      GetClassNameW(hwnd, name, ARRAYSIZE(name));
      if (wcscmp(name, L"SHELLDLL_DefView") == 0) {
        *reinterpret_cast<HWND*>(data) = hwnd;
        return FALSE;
      }
      return TRUE;
    }, reinterpret_cast<LPARAM>(&result));
    return result;
  }

  // Explorer can host the desktop icon list in Progman or in a WorkerW
  // sibling. The host is sometimes hidden from the normal visible-window
  // walk, so keep an explicit lookup instead of relying on its Z-order.
  static HWND FindDesktopHost() {
    // GetShellWindow is more reliable than FindWindowW while Explorer is
    // rebuilding the desktop (and also works with alternate shell layouts).
    const HWND shell = GetShellWindow();
    const HWND progman = shell && lume::IsDesktopHost(shell) ? shell : FindWindowW(L"Progman", nullptr);
    if (progman && lume::IsDesktopHost(progman) && HasDesktopView(progman)) return progman;
    HWND result = nullptr;
    EnumWindows([](HWND hwnd, LPARAM data) -> BOOL {
      auto* found = reinterpret_cast<HWND*>(data);
      if (lume::IsDesktopHost(hwnd) && HasDesktopView(hwnd)) {
        *found = hwnd;
        return FALSE;
      }
      return TRUE;
    }, reinterpret_cast<LPARAM>(&result));
    if (result) return result;
    return progman && lume::IsDesktopHost(progman) ? progman : nullptr;
  }

  RECT Bounds() const { return {left, top, left + width, top + height}; }
  RECT PresentationBounds(const RECT& lens) const {
    return lume_glass::glass_presentation({left, top, width, height}, lens, previousLens, pendingScene && texture);
  }
  bool Presentable() const { return presentable; }
  unsigned Pixels() const { return texture ? width * height : 0; }
  ID3D11ShaderResourceView* View() const { return backdropView ? backdropView.Get() : view.Get(); }
  // 1 keeps the full-resolution scene; larger values blur the backdrop by the
  // same factor without growing the material kernel.
  void SetBackdropScale(int scale) {
    const int next = std::clamp(scale, 1, 8);
    if (next == backdropScale) return;
    backdropScale = next;
    if (next <= 1) {
      backdrop.Reset(); backdropView.Reset(); backdropTarget.Reset();
      backdropWidth = backdropHeight = 0;
    }
  }
  uint32_t Sample(ID3D11Device* device, ID3D11DeviceContext* context, int x, int y) {
    x -= left; y -= top;
    if (x < 0 || y < 0 || x >= width || y >= height) return 0;
    D3D11_TEXTURE2D_DESC desc{};
    desc.Width = desc.Height = desc.ArraySize = desc.MipLevels = 1;
    desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM; desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_STAGING; desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ComPtr<ID3D11Texture2D> sample;
    if (FAILED(device->CreateTexture2D(&desc, nullptr, sample.GetAddressOf()))) return 0;
    D3D11_BOX region = {static_cast<UINT>(x), static_cast<UINT>(y), 0,
        static_cast<UINT>(x + 1), static_cast<UINT>(y + 1), 1};
    context->CopySubresourceRegion(sample.Get(), 0, 0, 0, 0, texture.Get(), 0, &region);
    D3D11_MAPPED_SUBRESOURCE mapped{};
    if (FAILED(context->Map(sample.Get(), 0, D3D11_MAP_READ, 0, &mapped))) return 0;
    uint32_t color = *static_cast<uint32_t*>(mapped.pData);
    context->Unmap(sample.Get(), 0);
    return color;
  }
};

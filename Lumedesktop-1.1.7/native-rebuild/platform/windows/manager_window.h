#pragma once
#include "core/ui/page_bridge.h"
#include "core/ui/wallpaper_page_protocol.h"
#include <windows.h>
#include <atomic>
#include <cstdint>
#include <functional>
#include <memory>
#include <string>
#include <string_view>
#include <vector>

namespace lume::platform::windows {
// Production uses the Rust manager. The WebView harness is verification-only.
class ManagerWindow final {
public:
    using CommandHandler = std::function<std::wstring(ui::PageCommand)>;
    using WallpaperHandler = std::function<void(const ui::WallpaperPageCommand&)>;
    using WallpaperDropHandler = std::function<void(std::vector<std::wstring>)>;
    using MusicDropHandler = std::function<void(std::vector<std::wstring>)>;
    using ApplicationCommandHandler = std::function<void(std::wstring_view)>;
    using VisibilityHandler = std::function<void(bool)>;
    // UI-thread, non-reentrant manifest lookup: exact filename -> expected bytes.
    // Zero, missing callback or exception denies access. Never return a file path.
    using MusicFontAssetLookup = std::function<std::uint64_t(std::wstring_view)>;
    // The composition root owns the exact domain parsers. This window only
    // validates the page origin, bounds the envelope, and defers delivery.
    void ConfigureApplicationCommands(ApplicationCommandHandler handler);
    void ConfigureVisibility(VisibilityHandler handler);
    void ConfigureThreadWake(UINT message, std::function<void()> handler);
    // UI thread; callable before Run. Resizes around the current top-left.
    bool SetInterfaceScale(int percent);
    void SetBackgroundMaterial(std::string_view material);
    void ConfigureWallpaper(WallpaperHandler handler,std::wstring mediaDirectory,
        WallpaperDropHandler dropHandler = {});
    void ConfigureMusicBackground(std::wstring mediaDirectory);
    void ConfigureMusicFonts(std::wstring fontDirectory, MusicFontAssetLookup lookup = {});
    void ConfigureMusicDrop(MusicDropHandler handler);
    int Run(HINSTANCE instance, CommandHandler handler, bool verification = false,
        const std::wstring& verificationReadyScript = {},unsigned verificationRasterDpi = 0);
    void RequestClose();
    void SetGameCovered(bool covered);
    void Post(const std::wstring& message);
    void Present();
    bool PageReady() const;
    HWND Handle() const;
private:
    // Handle and RequestClose may be used off the UI thread.
    std::atomic<HWND> handle_{nullptr};
    // Only the opt-in verification target implements these entry points.
    // Keep the class layout identical for all consumers of the static library.
    struct Verification;
    int RunVerification(HINSTANCE,CommandHandler,const std::wstring&,unsigned,UINT,const MONITORINFO&);
    LRESULT VerificationProc(HWND,UINT,WPARAM,LPARAM);
    bool VerificationScale(int);
    void VerificationMaterial();
    void VerificationCovered(bool);
    bool VerificationReady() const;
    void VerificationPost(const std::wstring&);
    void VerificationPresent();
    std::shared_ptr<Verification> state_;
    WallpaperHandler wallpaperHandler_;
    WallpaperDropHandler wallpaperDropHandler_;
    MusicDropHandler musicDropHandler_;
    std::wstring wallpaperMediaDirectory_;
    std::wstring musicBackgroundMediaDirectory_;
    std::wstring musicFontDirectory_;
    MusicFontAssetLookup musicFontAssetLookup_;
    ApplicationCommandHandler applicationHandler_;
    VisibilityHandler visibilityHandler_;
    UINT wakeMessage_ = 0;
    int interfaceScale_ = 75;
    std::string backgroundMaterial_="none";
    std::function<void()> wakeHandler_;
    static LRESULT CALLBACK WindowProc(HWND, UINT, WPARAM, LPARAM);
};
}

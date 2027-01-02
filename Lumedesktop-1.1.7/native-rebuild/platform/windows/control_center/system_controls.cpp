#include <winsock2.h>
#include <ws2ipdef.h>
#include <iptypes.h>
#include "platform/windows/control_center/system_controls.h"
#include "platform/windows/control_center/brightness_devices.h"
#include "platform/windows/silent_privacy.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include <dwmapi.h>
#include <wlanapi.h>
#include <mmdeviceapi.h>
#include <endpointvolume.h>
#include <functiondiscoverykeys_devpkey.h>
#include <physicalmonitorenumerationapi.h>
#include <highlevelmonitorconfigurationapi.h>
#include <uiautomation.h>
#include <wbemidl.h>
#include <oleauto.h>
#include <iphlpapi.h>
#include <winrt/base.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Devices.Radios.h>
#include <algorithm>
#include <chrono>
#include <cmath>
#include <map>
#include <mutex>
#include <set>

namespace lume::platform::windows::control_center {
namespace {
using winrt::com_ptr;

struct TrayPort {
    void* context;
    bool (*visible)(void*) noexcept;
    bool (*invoke)(void*) noexcept;
    ULONGLONG (*clock)() noexcept;
    void (*sleep)(unsigned) noexcept;
};
enum class TrayResult { Ready,Unavailable,Unconfirmed };
extern "C" {
bool lens_tray_visible(RECT,RECT) noexcept;
POINT lens_tray_position(POINT,TrayPlacement,RECT,int,int) noexcept;
TrayResult lens_tray_request(const TrayPort*) noexcept;
}
namespace Radios = winrt::Windows::Devices::Radios;

// --- radios ---------------------------------------------------------------
std::vector<Radios::Radio> AllRadios() {
    std::vector<Radios::Radio> out;
    try {
        const auto operation = Radios::Radio::GetRadiosAsync();
        const auto status = operation.wait_for(std::chrono::seconds(2));
        if (status == winrt::Windows::Foundation::AsyncStatus::Completed) {
            for (auto radio : operation.GetResults()) out.push_back(radio);
        } else if (status == winrt::Windows::Foundation::AsyncStatus::Started) {
            operation.Cancel();
        }
    } catch (...) {}
    return out;
}
bool Wireless(Radios::RadioKind kind) {
    return kind == Radios::RadioKind::WiFi || kind == Radios::RadioKind::Bluetooth || kind == Radios::RadioKind::MobileBroadband;
}
bool SetState(Radios::Radio& radio, bool on) {
    try {
        return radio.SetStateAsync(on ? Radios::RadioState::On : Radios::RadioState::Off).get() == Radios::RadioAccessStatus::Allowed;
    } catch (...) { return false; }
}
// Radios turned off by Lume's airplane mode, restored when it is switched off.
std::set<std::wstring> airplaneRestore;

// --- Wi-Fi network ----------------------------------------------------------
void ReadWifi(State& state) {
    if (!HasExistingCapabilityAccess(L"wiFiControl")) return;
    HANDLE handle = nullptr;
    DWORD version = 0;
    if (WlanOpenHandle(2, nullptr, &version, &handle) != ERROR_SUCCESS) return;
    PWLAN_INTERFACE_INFO_LIST list = nullptr;
    if (WlanEnumInterfaces(handle, nullptr, &list) == ERROR_SUCCESS && list) {
        for (DWORD i = 0; i < list->dwNumberOfItems && state.ssid.empty(); ++i) {
            if (list->InterfaceInfo[i].isState != wlan_interface_state_connected) continue;
            DWORD size = 0;
            PWLAN_CONNECTION_ATTRIBUTES attributes = nullptr;
            if (WlanQueryInterface(handle, &list->InterfaceInfo[i].InterfaceGuid, wlan_intf_opcode_current_connection, nullptr,
                                   &size, reinterpret_cast<void**>(&attributes), nullptr) != ERROR_SUCCESS || !attributes) continue;
            const auto& ssid = attributes->wlanAssociationAttributes.dot11Ssid;
            const std::string bytes(reinterpret_cast<const char*>(ssid.ucSSID), std::min<ULONG>(ssid.uSSIDLength, 32));
            const int length = MultiByteToWideChar(CP_UTF8, 0, bytes.data(), static_cast<int>(bytes.size()), nullptr, 0);
            std::wstring name(static_cast<std::size_t>(std::max(length, 0)), L'\0');
            if (length > 0) MultiByteToWideChar(CP_UTF8, 0, bytes.data(), static_cast<int>(bytes.size()), name.data(), length);
            state.ssid = name;
            state.signal = static_cast<int>(attributes->wlanAssociationAttributes.wlanSignalQuality);
            WlanFreeMemory(attributes);
        }
        WlanFreeMemory(list);
    }
    WlanCloseHandle(handle, nullptr);
}
void ReadAdapters(State& state) {
    ULONG bytes = 16 * 1024;
    std::vector<unsigned char> buffer(bytes);
    for (int attempt = 0; attempt < 2; ++attempt) {
        const auto result = GetAdaptersAddresses(AF_UNSPEC, GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
                                                 nullptr, reinterpret_cast<PIP_ADAPTER_ADDRESSES>(buffer.data()), &bytes);
        if (result == ERROR_BUFFER_OVERFLOW) { buffer.resize(bytes); continue; }
        if (result != NO_ERROR) return;
        state.wifiAdapter=false;
        for (auto* adapter = reinterpret_cast<PIP_ADAPTER_ADDRESSES>(buffer.data()); adapter; adapter = adapter->Next) {
            if(adapter->IfType==IF_TYPE_IEEE80211) state.wifiAdapter=true;
            if (adapter->OperStatus == IfOperStatusUp && adapter->IfType == IF_TYPE_ETHERNET_CSMACD && adapter->FirstUnicastAddress)
                state.ethernet=true;
        }
        return;
    }
}

// --- audio ------------------------------------------------------------------
// Undocumented but stable since Windows 7; the only way to change the
// default output device. Used only for SetDefaultEndpoint.
struct __declspec(uuid("f8679f50-850a-41cf-9c72-430f290290c8")) IPolicyConfig : IUnknown {
    virtual HRESULT STDMETHODCALLTYPE GetMixFormat(PCWSTR, void**) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetDeviceFormat(PCWSTR, INT, void**) = 0;
    virtual HRESULT STDMETHODCALLTYPE ResetDeviceFormat(PCWSTR) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetDeviceFormat(PCWSTR, void*, void*) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetProcessingPeriod(PCWSTR, INT, PINT64, PINT64) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetProcessingPeriod(PCWSTR, PINT64) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetShareMode(PCWSTR, void*) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetShareMode(PCWSTR, void*) = 0;
    virtual HRESULT STDMETHODCALLTYPE GetPropertyValue(PCWSTR, const PROPERTYKEY&, PROPVARIANT*) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetPropertyValue(PCWSTR, const PROPERTYKEY&, PROPVARIANT*) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetDefaultEndpoint(PCWSTR, ERole) = 0;
    virtual HRESULT STDMETHODCALLTYPE SetEndpointVisibility(PCWSTR, INT) = 0;
};
constexpr CLSID PolicyConfigClient{0x870af99c, 0x171d, 0x4f9e, {0xaf, 0x0d, 0xe6, 0x3d, 0xf4, 0x0c, 0x2b, 0xc9}};
com_ptr<IMMDeviceEnumerator> Devices() {
    com_ptr<IMMDeviceEnumerator> devices;
    CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(devices.put()));
    return devices;
}
com_ptr<IAudioEndpointVolume> Endpoint() {
    com_ptr<IAudioEndpointVolume> endpoint;
    com_ptr<IMMDevice> device;
    if (const auto devices = Devices(); devices && SUCCEEDED(devices->GetDefaultAudioEndpoint(eRender, eMultimedia, device.put())))
        device->Activate(__uuidof(IAudioEndpointVolume), CLSCTX_ALL, nullptr, endpoint.put_void());
    return endpoint;
}
std::wstring DeviceId(IMMDevice* device) {
    LPWSTR id = nullptr;
    std::wstring out;
    if (SUCCEEDED(device->GetId(&id)) && id) out = id;
    CoTaskMemFree(id);
    return out;
}
void ReadAudio(State& state) {
    const auto devices = Devices();
    if (!devices) return;
    com_ptr<IMMDevice> current;
    if (SUCCEEDED(devices->GetDefaultAudioEndpoint(eRender, eMultimedia, current.put()))) state.output = DeviceId(current.get());
    com_ptr<IMMDeviceCollection> all;
    UINT count = 0;
    if (SUCCEEDED(devices->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, all.put())) && SUCCEEDED(all->GetCount(&count)))
        for (UINT i = 0; i < count && i < 32; ++i) {
            com_ptr<IMMDevice> device;
            com_ptr<IPropertyStore> properties;
            if (FAILED(all->Item(i, device.put())) || FAILED(device->OpenPropertyStore(STGM_READ, properties.put()))) continue;
            PROPVARIANT name;
            PropVariantInit(&name);
            if (SUCCEEDED(properties->GetValue(PKEY_Device_FriendlyName, &name)) && name.vt == VT_LPWSTR && name.pwszVal)
                state.outputs.push_back({DeviceId(device.get()), name.pwszVal});
            PropVariantClear(&name);
        }
    if (const auto endpoint = Endpoint()) {
        float level = 0;
        BOOL muted = FALSE;
        if (SUCCEEDED(endpoint->GetMasterVolumeLevelScalar(&level)) && SUCCEEDED(endpoint->GetMute(&muted))) {
            state.audioAvailable = true;
            state.volume = static_cast<int>(std::lround(level * 100));
            state.muted = muted != FALSE;
        }
    }
}

// --- brightness -------------------------------------------------------------
thread_local brightness::Snapshot screens;
// WMI: laptop and tablet panels.
com_ptr<IWbemServices> Wmi() {
    com_ptr<IWbemLocator> locator;
    com_ptr<IWbemServices> services;
    if (FAILED(CoCreateInstance(CLSID_WbemLocator, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(locator.put())))) return nullptr;
    BSTR space = SysAllocString(L"ROOT\\WMI");
    const HRESULT connected = locator->ConnectServer(space, nullptr, nullptr, nullptr, 0, nullptr, nullptr, services.put());
    SysFreeString(space);
    if (FAILED(connected)) return nullptr;
    CoSetProxyBlanket(services.get(), RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, nullptr, RPC_C_AUTHN_LEVEL_CALL,
                      RPC_C_IMP_LEVEL_IMPERSONATE, nullptr, EOAC_NONE);
    return services;
}
struct Property {
    VARIANT data;
    Property() { VariantInit(&data); }
    ~Property() { VariantClear(&data); }
    Property(const Property&)=delete;
    Property& operator=(const Property&)=delete;
    bool Read(IWbemClassObject* row,const wchar_t* key) {
        return row && SUCCEEDED(row->Get(key,0,&data,nullptr,nullptr));
    }
    std::wstring String() const {
        return data.vt==VT_BSTR && data.bstrVal ? data.bstrVal : L"";
    }
    std::optional<int> Percent() const {
        if(data.vt==VT_UI1&&data.bVal<=100)return data.bVal;
        if(data.vt==VT_I4&&data.lVal>=0&&data.lVal<=100)return static_cast<int>(data.lVal);
        if(data.vt==VT_UI4&&data.ulVal<=100)return static_cast<int>(data.ulVal);
        return {};
    }
};
com_ptr<IEnumWbemClassObject> WmiRows(IWbemServices* services,const wchar_t* command) {
    com_ptr<IEnumWbemClassObject> rows;
    BSTR language=SysAllocString(L"WQL"),query=SysAllocString(command);
    const HRESULT hr=language && query ? services->ExecQuery(language,query,
        WBEM_FLAG_FORWARD_ONLY|WBEM_FLAG_RETURN_IMMEDIATELY,nullptr,rows.put()):E_OUTOFMEMORY;
    SysFreeString(language);
    SysFreeString(query);
    return SUCCEEDED(hr)?rows:nullptr;
}
std::vector<brightness::Panel> ReadPanels() {
    std::vector<brightness::Panel> result;
    const auto services=Wmi();
    if (!services)return result;
    const auto rows=WmiRows(services.get(),
        L"SELECT CurrentBrightness,InstanceName,Level FROM WmiMonitorBrightness WHERE Active=TRUE");
    if(!rows)return result;
    for(int i=0;i<16;++i){
        com_ptr<IWbemClassObject> row;
        ULONG count=0;
        if(FAILED(rows->Next(800,1,row.put(),&count))||!count)break;
        Property instance,level,steps;
        if(!instance.Read(row.get(),L"InstanceName")||!level.Read(row.get(),L"CurrentBrightness"))continue;
        const auto current=level.Percent();
        if(!current || instance.String().empty())continue;
        brightness::Panel panel{instance.String(),*current,{}};
        if(steps.Read(row.get(),L"Level")&&steps.data.vt==(VT_ARRAY|VT_UI1)&&steps.data.parray){
            auto* array=steps.data.parray;
            LONG first=0,last=0;
            if(SafeArrayGetDim(array)==1 && SUCCEEDED(SafeArrayGetLBound(array,1,&first)) &&
                SUCCEEDED(SafeArrayGetUBound(array,1,&last)) && first>=0 && last<256){
                for(LONG j=first;j<=last;++j){
                    BYTE n=0;
                    if(SUCCEEDED(SafeArrayGetElement(array,&j,&n))&&n<=100)panel.steps.push_back(n);
                }
                if(panel.steps.size()<2)panel.steps.clear();
            }
        }
        result.push_back(std::move(panel));
    }
    return result;
}
bool WmiWrite(const std::wstring& wanted,int percent) {
    const auto services=Wmi();
    if(!services||wanted.empty())return false;
    const auto rows=WmiRows(services.get(),L"SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE");
    if(!rows)return false;
    // A method instance belongs to exactly one panel. Matching by row order
    // would redirect a stale slider to the first available laptop screen.
    Property path;
    for(int i=0;i<16;++i){
        com_ptr<IWbemClassObject> row;
        ULONG count=0;
        if(FAILED(rows->Next(800,1,row.put(),&count))||!count)return false;
        Property name;
        if(!name.Read(row.get(),L"InstanceName")||brightness::Normalized(name.String())!=brightness::Normalized(wanted))continue;
        if(!path.Read(row.get(),L"__PATH"))return false;
        break;
    }
    if(path.String().empty())return false;
    com_ptr<IWbemClassObject> type,signature,input,output;
    BSTR className=SysAllocString(L"WmiMonitorBrightnessMethods"),method=SysAllocString(L"WmiSetBrightness");
    bool ok=className && method && SUCCEEDED(services->GetObject(className,0,nullptr,type.put(),nullptr)) && type &&
            SUCCEEDED(type->GetMethod(method,0,signature.put(),nullptr)) && signature &&
            SUCCEEDED(signature->SpawnInstance(0,input.put())) && input;
    if(ok){
        VARIANT timeout{},level{};
        timeout.vt=VT_I4;timeout.lVal=0;
        level.vt=VT_UI1;level.bVal=static_cast<BYTE>(percent);
        ok=SUCCEEDED(input->Put(L"Timeout",0,&timeout,0)) && SUCCEEDED(input->Put(L"Brightness",0,&level,0)) &&
           SUCCEEDED(services->ExecMethod(path.data.bstrVal,method,0,nullptr,input.get(),output.put(),nullptr));
        Property status;
        if(ok&&output&&status.Read(output.get(),L"ReturnValue")){
            const auto code=status.Percent();
            ok=code&&*code==0;
        }
    }
    SysFreeString(className);
    SysFreeString(method);
    return ok;
}
void ReadBrightness() {
    const auto routes=brightness::Routes();
    const bool panel=std::any_of(routes.begin(),routes.end(),[](const auto& route){
        return std::any_of(route.targets.begin(),route.targets.end(),[](const auto& t){return t.internal;});
    });
    // Retire the old handles before querying a new generation. A few drivers
    // do not permit two simultaneous open handles to a given physical panel.
    screens={};
    screens=brightness::Discover(routes,panel?ReadPanels():std::vector<brightness::Panel>{});
}

// --- notification area -----------------------------------------------------
HWND Win10Chevron() {
    const HWND notify = FindWindowExW(FindWindowW(L"Shell_TrayWnd", nullptr), nullptr, L"TrayNotifyWnd", nullptr);
    const HWND button = notify ? FindWindowExW(notify, nullptr, L"Button", nullptr) : nullptr;
    // IsWindowVisible also tests the parent, which Lume may have hidden.
    return button && (GetWindowLongPtrW(button,GWL_STYLE)&WS_VISIBLE) ? button : nullptr;
}
// Windows 11: the chevron is the leftmost SystemTray.NormalButton and, unlike
// app icons, has no Image child. Language independent.
com_ptr<IUIAutomationInvokePattern> Win11Chevron(HWND tray) {
    // Explorer creates the overflow lazily. Its absence before the first click
    // says nothing about whether the chevron exists.
    com_ptr<IUIAutomation> automation;
    if (FAILED(CoCreateInstance(__uuidof(CUIAutomation8), nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(automation.put()))) &&
        FAILED(CoCreateInstance(CLSID_CUIAutomation, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(automation.put())))) return nullptr;
    if (const auto limits=automation.try_as<IUIAutomation2>()) {
        limits->put_ConnectionTimeout(500);
        limits->put_TransactionTimeout(700);
    }
    // Hidden taskbars expose no descendants through their root UIA provider.
    // Explorer's XAML child still exposes the chevron without revealing the bar.
    const HWND bridge=FindWindowExW(tray,nullptr,L"Windows.UI.Composition.DesktopWindowContentBridge",nullptr);
    VARIANT name;
    VariantInit(&name);
    name.vt = VT_BSTR;name.bstrVal = SysAllocString(L"SystemTray.NormalButton");
    com_ptr<IUIAutomationCondition> byClass, image;
    automation->CreatePropertyCondition(UIA_ClassNamePropertyId, name, byClass.put());
    VariantClear(&name);
    VARIANT type;
    VariantInit(&type);
    type.vt = VT_I4;type.lVal = UIA_ImageControlTypeId;
    automation->CreatePropertyCondition(UIA_ControlTypePropertyId, type, image.put());
    com_ptr<IUIAutomationCacheRequest> cache;
    if(!byClass||!image||FAILED(automation->CreateCacheRequest(cache.put()))||!cache||FAILED(cache->AddProperty(UIA_BoundingRectanglePropertyId)))return nullptr;
    const auto started=GetTickCount64();
    for(HWND host : {bridge,tray}) {
        if(!host)continue;
        if(GetTickCount64()-started>=700)break;
        com_ptr<IUIAutomationElement> root;
        com_ptr<IUIAutomationElementArray> buttons;
        int count=0;
        if(FAILED(automation->ElementFromHandle(host,root.put()))||!root||GetTickCount64()-started>=700||
           FAILED(root->FindAllBuildCache(TreeScope_Descendants,byClass.get(),cache.get(),buttons.put()))||!buttons||
           FAILED(buttons->get_Length(&count)))continue;
        std::vector<std::pair<LONG,com_ptr<IUIAutomationElement>>> candidates;
        for(int i=0;i<count;++i){
            com_ptr<IUIAutomationElement> button;
            RECT bounds{};
            if(SUCCEEDED(buttons->GetElement(i,button.put()))&&button&&SUCCEEDED(button->get_CachedBoundingRectangle(&bounds))&&!IsRectEmpty(&bounds))
                candidates.emplace_back(bounds.left,std::move(button));
        }
        std::stable_sort(candidates.begin(),candidates.end(),[](const auto& a,const auto& b){return a.first<b.first;});
        for(const auto& [left,button]:candidates){
            if(GetTickCount64()-started>=700)break;
            com_ptr<IUIAutomationElement> child;
            if(FAILED(button->FindFirst(TreeScope_Descendants,image.get(),child.put()))||child)continue;
            com_ptr<IUIAutomationInvokePattern> invoke;
            if(SUCCEEDED(button->GetCurrentPatternAs(UIA_InvokePatternId,IID_PPV_ARGS(invoke.put())))&&invoke)return invoke;
        }
    }
    return nullptr;
}
bool VisibleTrayWindow(HWND window) {
    if (!window || !IsWindowVisible(window) || IsIconic(window)) return false;
    DWORD cloaked=0;
    if (SUCCEEDED(DwmGetWindowAttribute(window,DWMWA_CLOAKED,&cloaked,sizeof(cloaked))) && cloaked) return false;
    if (GetWindowLongPtrW(window,GWL_EXSTYLE)&WS_EX_LAYERED) {
        COLORREF key=0;BYTE alpha=255;DWORD flags=0;
        if (GetLayeredWindowAttributes(window,&key,&alpha,&flags) && (flags&LWA_ALPHA) && !alpha) return false;
    }
    RECT bounds{};MONITORINFO monitor{sizeof(monitor)};
    return GetWindowRect(window,&bounds) && GetMonitorInfoW(MonitorFromWindow(window,MONITOR_DEFAULTTONEAREST),&monitor) &&
        lens_tray_visible(bounds,monitor.rcMonitor);
}
HWND VisibleOverflow() {
    for (const auto* name : {L"TopLevelWindowForOverflowXamlIsland",L"NotifyIconOverflowWindow"}) {
        const auto window=FindWindowW(name,nullptr);if(VisibleTrayWindow(window))return window;
    }
    return nullptr;
}
}  // namespace

State Read(const std::wstring& display, bool readBrightness) {
    State state;
    const auto radios = AllRadios();
    for (const auto& radio : radios) {
        const bool on = radio.State() == Radios::RadioState::On;
        if (radio.Kind() == Radios::RadioKind::WiFi && !state.wifi.available) state.wifi = {true, on};
        if (radio.Kind() == Radios::RadioKind::Bluetooth && !state.bluetooth.available) state.bluetooth = {true, on};
        if (Wireless(radio.Kind())) {
            state.airplaneAvailable = true;
            if (on) state.airplaneOn = false;
        }
    }
    // Airplane is on only when every wireless radio is off.
    if (state.airplaneAvailable) {
        state.airplaneOn = true;
        for (const auto& radio : radios)
            if (Wireless(radio.Kind()) && radio.State() == Radios::RadioState::On) state.airplaneOn = false;
    }
    ReadAdapters(state);
    if (state.wifi.on || (!state.wifi.available && state.wifiAdapter.value_or(false))) ReadWifi(state);
    ReadAudio(state);
    if (readBrightness) ReadBrightness();
    for(const auto& entry:screens.items)state.displays.push_back({entry.info.id,entry.info.name});
    if(!screens.items.empty()) {
        const auto selected=std::find_if(screens.items.begin(),screens.items.end(),
            [&](const auto& entry){return entry.info.id==display;});
        const auto& monitor=(selected==screens.items.end()?screens.items.front():*selected).info;
        state.brightnessAvailable=true;
        state.display=monitor.id;
        state.brightness=monitor.level;
    }
    SYSTEM_POWER_STATUS power{};
    if (GetSystemPowerStatus(&power) && power.BatteryLifePercent != 255 && !(power.BatteryFlag & 128)) {
        state.batteryAvailable = true;
        state.battery = power.BatteryLifePercent;
        state.charging = (power.BatteryFlag & BATTERY_FLAG_CHARGING) || power.ACLineStatus == 1;
    }
    // Checked on every read and cheaply: the taskbar exists. Finding the
    // overflow button (UI Automation, slow, and not ready while Explorer
    // starts) waits for the click, so the row never appears late.
    return state;
}

bool SetRadio(bool wifi, bool on) {
    bool ok = false;
    for (auto& radio : AllRadios())
        if (radio.Kind() == (wifi ? Radios::RadioKind::WiFi : Radios::RadioKind::Bluetooth)) ok = SetState(radio, on) || ok;
    if (on) airplaneRestore.clear();
    return ok;
}
bool SetAirplane(bool on) {
    bool ok = false;
    auto radios = AllRadios();
    if (on) {
        airplaneRestore.clear();
        for (auto& radio : radios) {
            if (!Wireless(radio.Kind())) continue;
            if (radio.State() == Radios::RadioState::On) airplaneRestore.insert(std::wstring(radio.Name()));
            ok = SetState(radio, false) || ok;
        }
    } else {
        // Restore what airplane mode switched off, or everything when unknown.
        for (auto& radio : radios)
            if (Wireless(radio.Kind()) && (airplaneRestore.empty() || airplaneRestore.count(std::wstring(radio.Name()))))
                ok = SetState(radio, true) || ok;
        airplaneRestore.clear();
    }
    return ok;
}
bool SetVolume(int percent) {
    const auto endpoint = Endpoint();
    return endpoint && SUCCEEDED(endpoint->SetMasterVolumeLevelScalar(std::clamp(percent, 0, 100) / 100.f, nullptr)) &&
           (percent == 0 || SUCCEEDED(endpoint->SetMute(FALSE, nullptr)));
}
bool SetMute(bool muted) {
    const auto endpoint = Endpoint();
    return endpoint && SUCCEEDED(endpoint->SetMute(muted, nullptr));
}
bool SetOutput(const std::wstring& id) {
    State known;
    ReadAudio(known);
    if (std::none_of(known.outputs.begin(), known.outputs.end(), [&](const auto& o) { return o.id == id; })) return false;
    com_ptr<IPolicyConfig> policy;
    if (FAILED(CoCreateInstance(PolicyConfigClient, nullptr, CLSCTX_ALL, __uuidof(IPolicyConfig), policy.put_void())) || !policy)
        return false;
    bool ok = true;
    for (const auto role : {eConsole, eMultimedia, eCommunications}) ok = SUCCEEDED(policy->SetDefaultEndpoint(id.c_str(), role)) && ok;
    return ok;
}
std::vector<BrightnessMonitor> BrightnessMonitors() { return screens.Public(); }
unsigned UnavailableBrightnessCount() { return screens.unavailable; }
unsigned UnavailableExternalBrightnessCount() { return screens.unavailableExternal; }
bool SetBrightness(const std::wstring& display,int percent) {
    if(display.empty())return false;
    for(auto& item:screens.items){
        if(item.info.id!=display)continue;
        return item.Apply(brightness::Routes(),percent,WmiWrite);
    }
    return false;
}
RECT TrayTarget(POINT anchor, TrayPlacement placement, SIZE size, int inset) {
    MONITORINFO monitor{sizeof(monitor)};
    if (size.cx <= 0 || size.cy <= 0 || size.cx > 4096 || size.cy > 4096 ||
        !GetMonitorInfoW(MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST), &monitor)) return {};
    const auto margin = std::clamp(inset, 0, 96);
    const auto point = lens_tray_position(anchor, placement, monitor.rcMonitor,
                                          size.cx + 2 * margin, size.cy + 2 * margin);
    return {point.x + margin, point.y + margin, point.x + margin + size.cx, point.y + margin + size.cy};
}

bool ShellOverflow(HWND window) noexcept {
    wchar_t name[80]{};
    if (!window || !GetClassNameW(window,name,ARRAYSIZE(name)) ||
        (wcscmp(name,L"TopLevelWindowForOverflowXamlIsland") && wcscmp(name,L"NotifyIconOverflowWindow"))) return false;
    DWORD shellPid=0, owner=0;
    return GetWindowThreadProcessId(GetShellWindow(), &shellPid) && shellPid &&
           GetWindowThreadProcessId(window, &owner) && owner == shellPid &&
           GetAncestor(window, GA_ROOT) == window;
}

bool OpenTrayOverflow(POINT anchor, TrayPlacement placement, HWND* opened, int inset, const TrayCover& cover,
                      const std::function<bool()>& awaitBacking) {
    if (opened) *opened = nullptr;
    const auto started=GetTickCount64();
    const auto finish=[started](bool ok,const char* stage){diag::Log("control-center-tray",std::string(stage)+(ok?" success":" failed")+" elapsed-ms="+std::to_string(GetTickCount64()-started));return ok;};
    const HWND tray=FindWindowW(L"Shell_TrayWnd",nullptr);
    if(!tray)return finish(false,"taskbar-missing");
    struct Request {
        HWND tray, overflow;
        const std::function<bool()>& ready;
        bool CanInvoke() const { return !ready || ready(); }
    } request{tray, nullptr, awaitBacking};
    const TrayPort port{&request,
        [](void* data) noexcept {
            auto& current=*static_cast<Request*>(data);
            current.overflow=VisibleOverflow();
            return current.overflow!=nullptr;
        },
        [](void* data) noexcept {
            const auto& current = *static_cast<Request*>(data);
            if(const HWND chevron=Win10Chevron())
                return current.CanInvoke() && SendMessageTimeoutW(chevron,BM_CLICK,0,0,SMTO_ABORTIFHUNG,500,nullptr)!=0;
            const HRESULT apartment=CoInitializeEx(nullptr,COINIT_MULTITHREADED);
            if(FAILED(apartment)&&apartment!=RPC_E_CHANGED_MODE)return false;
            bool invoked=false;
            try {
                // Resolve the button in parallel with the first glass frame.
                // Only the action that makes Explorer visible has to wait.
                const auto invoke=Win11Chevron(current.tray);
                invoked=invoke && current.CanInvoke() && SUCCEEDED(invoke->Invoke());
            } catch (...) {}
            if(SUCCEEDED(apartment))CoUninitialize();
            return invoked;
        },
        []() noexcept { return GetTickCount64(); },
        [](unsigned ms) noexcept { Sleep(ms); }};
    const auto result=lens_tray_request(&port);
    if(result!=TrayResult::Ready)
        return finish(false,result==TrayResult::Unconfirmed?"tray-open-unconfirmed":"overflow-button-unavailable");
    if (!request.CanInvoke()) return finish(false, "cover-cancelled");
    const HWND overflow=request.overflow;
    RECT bounds{};
    if(!GetWindowRect(overflow, &bounds))return finish(false,"overflow-bounds");
    DWORD taskbarOwner = 0, popupOwner = 0;
    if (!ShellOverflow(overflow) || !GetWindowThreadProcessId(tray, &taskbarOwner) ||
        !GetWindowThreadProcessId(overflow, &popupOwner) || taskbarOwner != popupOwner)
        return finish(false, "overflow-owner");
    // The regular command preserves Windows' positioning and activation.
    // In custom mode ask the Lens UI for its already painted backing first.
    const auto behind = cover ? cover(overflow) : nullptr;
    DWORD pid = 0;
    const bool covered = behind && GetWindowThreadProcessId(behind, &pid) &&
                         pid == GetCurrentProcessId() && IsWindowVisible(behind);
    if (!ShellOverflow(overflow) || !GetWindowRect(overflow, &bounds))
        return finish(false, "overflow-closed");
    const auto target = TrayTarget(anchor, placement,
        {bounds.right - bounds.left, bounds.bottom - bounds.top}, inset);
    if (IsRectEmpty(&target)) return finish(false, "overflow-monitor");
    constexpr UINT flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if (covered) {
        // Foreground activation can raise Explorer above its cover. Do this
        // before the final placement and never promote it to HWND_TOPMOST.
        if (GetForegroundWindow() != overflow) SetForegroundWindow(overflow);
        if (!SetWindowPos(overflow, behind, target.left, target.top, 0, 0, flags) &&
            !SetWindowPos(overflow, nullptr, target.left, target.top, 0, 0, flags | SWP_NOZORDER))
            return finish(false, "overflow-position");
    } else {
        if (!SetWindowPos(overflow, HWND_TOPMOST, target.left, target.top, 0, 0, flags))
            return finish(false, "overflow-position");
        SetForegroundWindow(overflow);
    }
    const bool visible = VisibleTrayWindow(overflow);
    if (visible && opened) *opened = overflow;
    return finish(visible,"overflow-visible");
}
}  // namespace lume::platform::windows::control_center

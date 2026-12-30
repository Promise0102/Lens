#pragma once

#include "platform/windows/control_center/system_controls.h"
#include <physicalmonitorenumerationapi.h>
#include <highlevelmonitorconfigurationapi.h>
#include <lowlevelmonitorconfigurationapi.h>
#include <algorithm>
#include <cmath>
#include <functional>
#include <memory>
#include <utility>

// The public panel only receives opaque monitor IDs, friendly names and
// percentages. PnP paths, driver handles and WMI instance names stay here.
namespace lume::platform::windows::control_center::brightness {
struct Target {
    std::wstring path, name;
    bool internal = false;
};
struct Route {
    std::wstring source;
    std::vector<Target> targets;
    bool HasExternal() const {
        return std::any_of(targets.begin(),targets.end(),[](const auto& t){return !t.internal;});
    }
    std::wstring Identity() const {
        std::wstring key;
        for (const auto& t:targets) {
            key+=t.internal?L"|I":L"|E";
            key+=t.path;
        }
        return key;
    }
};

inline std::wstring Normalized(std::wstring name) {
    for (auto& ch:name) if (ch>=L'a' && ch<=L'z') ch=static_cast<wchar_t>(ch-L'a'+L'A');
    return name;
}
inline bool IsPanel(DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY kind) {
    return kind==DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL || kind==DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS ||
           kind==DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED || kind==DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED;
}

inline std::vector<Route> Routes() {
    std::vector<Route> routes;
    for (int attempt=0;attempt<3;++attempt) {
        UINT32 pc=0,mc=0;
        if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS,&pc,&mc)!=ERROR_SUCCESS ||
            !pc || pc>512 || !mc || mc>4096) return {};
        std::vector<DISPLAYCONFIG_PATH_INFO> paths(pc);
        std::vector<DISPLAYCONFIG_MODE_INFO> modes(mc);
        const auto status=QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS,&pc,paths.data(),&mc,modes.data(),nullptr);
        if (status==ERROR_INSUFFICIENT_BUFFER) continue;
        if (status!=ERROR_SUCCESS || pc>paths.size()) return {};
        for (UINT32 index=0;index<pc;++index) {
            const auto& path=paths[index];
            DISPLAYCONFIG_SOURCE_DEVICE_NAME src{};
            src.header={DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,sizeof(src),path.sourceInfo.adapterId,path.sourceInfo.id};
            if (DisplayConfigGetDeviceInfo(&src.header)!=ERROR_SUCCESS || !src.viewGdiDeviceName[0]) return {};
            DISPLAYCONFIG_TARGET_DEVICE_NAME target{};
            target.header={DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,sizeof(target),path.targetInfo.adapterId,path.targetInfo.id};
            Target item;
            item.internal=IsPanel(path.targetInfo.outputTechnology);
            if (DisplayConfigGetDeviceInfo(&target.header)==ERROR_SUCCESS) {
                item.name=target.monitorFriendlyDeviceName;
                item.path=Normalized(target.monitorDevicePath);
            }
            if (item.path.empty()) {
                const auto& luid=path.targetInfo.adapterId;
                item.path=L"CONNECTOR/"+std::to_wstring(luid.HighPart)+L"/"+std::to_wstring(luid.LowPart)+L"/"+
                    std::to_wstring(path.targetInfo.id)+L"/"+std::to_wstring(target.edidManufactureId)+L"/"+
                    std::to_wstring(target.edidProductCodeId);
            }
            auto found=std::find_if(routes.begin(),routes.end(),[&](const Route& r){return r.source==src.viewGdiDeviceName;});
            if (found==routes.end()) routes.push_back({src.viewGdiDeviceName,{std::move(item)}});
            else found->targets.push_back(std::move(item));
        }
        for (auto& r:routes) std::sort(r.targets.begin(),r.targets.end(),[](const auto& a,const auto& b){return a.path<b.path;});
        break;
    }
    return routes;
}

inline HMONITOR Logical(const std::wstring& source) {
    struct Search { const std::wstring* source; HMONITOR monitor=nullptr; } search{&source};
    EnumDisplayMonitors(nullptr,nullptr,[](HMONITOR h,HDC,LPRECT,LPARAM param)->BOOL {
        auto& s=*reinterpret_cast<Search*>(param);
        MONITORINFOEXW info{};
        info.cbSize=sizeof(info);
        if (GetMonitorInfoW(h,&info) && *s.source==info.szDevice) { s.monitor=h; return FALSE; }
        return TRUE;
    },reinterpret_cast<LPARAM>(&search));
    return search.monitor;
}

// Keep each acquired handle bound to the same physical display until the next
// scan. Reopening an HMONITOR and assuming enumeration order can target another
// panel in duplicate-display mode. The worker releases all handles on exit.
struct PhysicalGroup {
    std::vector<PHYSICAL_MONITOR> devices;
    HMONITOR logical=nullptr;
    PhysicalGroup()=default;
    PhysicalGroup(const PhysicalGroup&)=delete;
    PhysicalGroup& operator=(const PhysicalGroup&)=delete;
    ~PhysicalGroup(){
        if (!devices.empty()) DestroyPhysicalMonitors(static_cast<DWORD>(devices.size()),devices.data());
    }
    bool Open(const std::wstring& source) {
        logical=Logical(source);
        DWORD count=0;
        if (!logical || !GetNumberOfPhysicalMonitorsFromHMONITOR(logical,&count) || !count || count>32) return false;
        devices.resize(count);
        if (!GetPhysicalMonitorsFromHMONITOR(logical,count,devices.data())) {devices.clear(); return false;}
        return true;
    }
};

struct Range {
    DWORD low=0,high=0;
    bool vcp=false;
    bool Valid(DWORD level) const { return high>low && high<=0xffffu && level>=low && level<=high; }
    int Percent(DWORD level) const {
        return static_cast<int>(std::lround(100.0*(level-low)/(high-low)));
    }
    DWORD Value(int level) const {
        return low+static_cast<DWORD>(std::lround((high-low)*std::clamp(level,0,100)/100.0));
    }
};

inline std::optional<int> ReadDdc(HANDLE handle,Range& range) {
    DWORD current=0;
    range={};
    if (GetMonitorBrightness(handle,&range.low,&current,&range.high) && range.Valid(current))
        return range.Percent(current);
    // Some monitors omit the high-level capability flags but implement the
    // continuous MCCS luminance control (0x10) correctly. No other VCP codes.
    MC_VCP_CODE_TYPE kind=MC_MOMENTARY;
    range={0,0,true};
    if (GetVCPFeatureAndVCPFeatureReply(handle,0x10,&kind,&current,&range.high) &&
        kind==MC_SET_PARAMETER && range.Valid(current)) return range.Percent(current);
    return {};
}
inline bool WriteDdc(HANDLE handle,const Range& range,int level) {
    if (!range.Valid(range.low))return false;
    const auto value=range.Value(level);
    if (range.vcp) return SetVCPFeature(handle,0x10,value)!=FALSE;
    return SetMonitorBrightness(handle,value)!=FALSE;
}

struct Panel {
    std::wstring instance;
    int level=0;
    std::vector<int> steps;
    int Nearest(int percent) const {
        percent=std::clamp(percent,0,100);
        if (steps.empty()) return percent;
        return *std::min_element(steps.begin(),steps.end(),[&](int a,int b){
            return std::abs(a-percent)<std::abs(b-percent);
        });
    }
};
inline bool PanelMatches(const std::wstring& path,const std::wstring& instance) {
    // DisplayConfig returns an interface symbolic link; WMI uses the matching
    // device-instance path followed by its numeric instance index.
    auto key=Normalized(path);
    if (key.rfind(L"\\\\?\\",0)==0)key.erase(0,4);
    const auto end=key.find(L"#{");
    if (end!=key.npos)key.resize(end);
    std::replace(key.begin(),key.end(),L'#',L'\\');
    const auto value=Normalized(instance);
    if (key.empty() || value.compare(0,key.size(),key)!=0)return false;
    if (value.size()==key.size())return true;
    return value.size()>key.size()+1 && value[key.size()]==L'_' &&
        value.find_first_not_of(L"0123456789",key.size()+1)==value.npos;
}
struct Item {
    BrightnessMonitor info;
    std::wstring source,route;
    std::shared_ptr<PhysicalGroup> group;
    HANDLE handle=nullptr;
    Range range;
    Panel panel;
    bool Present(const std::vector<Route>& routes) const {
        const auto it=std::find_if(routes.begin(),routes.end(),[&](const auto& r){return source==r.source;});
        return it!=routes.end() && route==it->Identity() && (!group || Logical(source)==group->logical);
    }
    template<class WritePanel>
    bool Apply(const std::vector<Route>& routes,int percent,WritePanel writePanel) {
        if(!Present(routes))return false;
        percent=std::clamp(percent,0,100);
        if(!panel.instance.empty()){
            const int step=panel.Nearest(percent);
            if(!writePanel(panel.instance,step))return false;
            info.level=step;
        } else {
            if(!WriteDdc(handle,range,percent))return false;
            info.level=range.Percent(range.Value(percent));
        }
        return true;
    }
};

struct Snapshot {
    std::vector<Item> items;
    unsigned unavailable=0,unavailableExternal=0;
    std::vector<BrightnessMonitor> Public() const {
        std::vector<BrightnessMonitor> out;
        out.reserve(items.size());
        for (const auto& item:items) out.push_back(item.info);
        return out;
    }
    void Add(Item&& item,const std::wstring& key) {
        item.info.id=L"monitor-"+std::to_wstring(std::hash<std::wstring>{}(key));
        if (std::none_of(items.begin(),items.end(),[&](const auto& old){return old.info.id==item.info.id;}))
            items.push_back(std::move(item));
    }
    void Finish() {
        std::stable_partition(items.begin(),items.end(),[](const auto& item){return !item.info.internal;});
        for(std::size_t i=items.size();i>0;--i){
            auto& info=items[i-1].info;
            int number=1;
            for(std::size_t j=0;j<i-1;++j)if(items[j].info.name==info.name)++number;
            if(number>1)info.name+=L" ("+std::to_wstring(number)+L")";
        }
    }
};

inline Snapshot Discover(const std::vector<Route>& routes,const std::vector<Panel>& panels) {
    Snapshot result;
    std::size_t internals=0;
    for (const auto& route:routes)for (const auto& target:route.targets)if(target.internal)++internals;
    for (const auto& route:routes) {
        if (route.targets.empty())continue;
        const auto start=result.items.size();
        const auto signature=route.Identity();
        std::size_t expected=0,expectedExternal=0;
        for (const auto& t:route.targets) {
            if (!t.internal){++expected;++expectedExternal;continue;}
            ++expected;
            auto match=std::find_if(panels.begin(),panels.end(),[&](const Panel& p){return PanelMatches(t.path,p.instance);});
            if (match==panels.end() && internals==1 && panels.size()==1 && t.path.rfind(L"CONNECTOR/",0)==0)
                match=panels.begin();
            if(match==panels.end())continue;
            Item item;
            item.source=route.source; item.route=signature; item.panel=*match;
            item.info.name=t.name.empty()?L"内置显示器":t.name;
            item.info.internal=true;item.info.level=match->level;
            result.Add(std::move(item),L"WMI/"+match->instance);
        }
        const bool panelAdded=result.items.size()>start;
        if (panelAdded && !route.HasExternal() && result.items.size()-start==expected)continue;
        auto group=std::make_shared<PhysicalGroup>();
        if (group->Open(route.source)) {
            const auto count=group->devices.size();
            const bool single=route.targets.size()==1 && count==1;
            const bool mixed=route.HasExternal() && std::any_of(route.targets.begin(),route.targets.end(),[](const auto& t){return t.internal;});
            for(std::size_t i=0;i<count;++i){
                const auto& physical=group->devices[i];
                const std::wstring description(physical.szPhysicalMonitorDescription,
                    wcsnlen(physical.szPhysicalMonitorDescription,PHYSICAL_MONITOR_DESCRIPTION_SIZE));
                const auto title=std::find_if(route.targets.begin(),route.targets.end(),[&](const Target& t){
                    return !description.empty() && Normalized(t.name)==Normalized(description);
                });
                if (title!=route.targets.end() && title->internal && panelAdded)continue;
                Item item;
                item.group=group;item.handle=physical.hPhysicalMonitor;
                // DXVA2 may return zero as the first opaque physical monitor
                // handle even after successful enumeration. Never dereference
                // it. Verify the device by reading a valid brightness range.
                if(item.handle==INVALID_HANDLE_VALUE)continue;
                const auto level=ReadDdc(item.handle,item.range);
                if(!level)continue;
                item.source=route.source;item.route=signature;
                item.info.internal=!route.HasExternal() || (title!=route.targets.end() && title->internal);
                item.info.level=*level;
                item.info.name=single?route.targets.front().name:description;
                if(item.info.name.empty())item.info.name=description.empty()?route.source.substr(route.source.find_last_of(L'\\')+1):description;
                std::wstring key=L"DDC/"+signature;
                if(!single){
                    auto ordinal=0u;
                    for(std::size_t j=0;j<i;++j){
                        const auto* previous=group->devices[j].szPhysicalMonitorDescription;
                        if(description==std::wstring(previous,wcsnlen(previous,PHYSICAL_MONITOR_DESCRIPTION_SIZE)))++ordinal;
                    }
                    key+=L"/"+description+L"/"+std::to_wstring(ordinal);
                }
                result.Add(std::move(item),key);
            }
            if(!mixed) {
                expected=std::max(expected,count);
                if(route.HasExternal())expectedExternal=expected;
            }
        }
        const auto actual=result.items.size()-start;
        if(expected>actual)result.unavailable+=static_cast<unsigned>(expected-actual);
        for(auto i=start;i<result.items.size();++i)
            if(!result.items[i].info.internal && expectedExternal)--expectedExternal;
        result.unavailableExternal+=static_cast<unsigned>(expectedExternal);
    }
    result.Finish();
    return result;
}
}

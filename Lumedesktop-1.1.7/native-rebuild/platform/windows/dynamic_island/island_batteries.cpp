// Adapted from MoFeng2223/BrimDeck (Apache-2.0, 3c2494d),
// src/BrimDeck/Native/BluetoothBatteries.cs and src/BrimDeck.Core/Devices.cs.
// Lens uses on-demand C++/WinRT snapshots of Windows' cache and its existing
// receiver reader. No discovery, pairing, GATT connections or background timer.
#include "platform/windows/dynamic_island/island_batteries.h"
#include "platform/windows/control_center/peripheral_power.h"
#include <windows.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Devices.Bluetooth.h>
#include <winrt/Windows.Devices.Enumeration.h>
#include <algorithm>
#include <chrono>
#include <map>
#include <functional>
#include <memory>
#include <mutex>
#include <regex>
#include <thread>

namespace lume::platform::windows {
namespace {
using namespace winrt::Windows::Devices;
using namespace winrt::Windows::Foundation;
using Kind=IslandBattery::Kind;
constexpr auto connectedKey=L"System.Devices.Aep.IsConnected";
constexpr auto addressKey=L"System.Devices.Aep.DeviceAddress";
constexpr auto batteryKey=L"{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";

std::wstring AddressIn(const std::wstring& id) {
    // Endpoint ids can include the radio address first. A node id can also
    // contain GUIDs: require the separator preceding a 12-digit node address.
    static const std::wregex address(LR"(([0-9a-f]{2}(?::[0-9a-f]{2}){5})(?![0-9a-f:])|(?:^|[_&\\])([0-9a-f]{12})(?![0-9a-f]))",
                                    std::regex_constants::icase);
    std::wstring result;
    for(std::wsregex_iterator it(id.begin(),id.end(),address),end;it!=end;++it)
        result=(*it)[1].matched?(*it)[1].str():(*it)[2].str();
    result.erase(std::remove(result.begin(),result.end(),L':'),result.end());
    for(auto& c:result)if(c>=L'a'&&c<=L'f')c=static_cast<wchar_t>(c-L'a'+L'A');
    return result;
}

struct Device {
    std::wstring name;
    bool classic=false,le=false;
    int level=-1;
};

std::vector<IslandBattery> BluetoothLevels(){
    using namespace Enumeration;
    using Clock=std::chrono::steady_clock;
    const auto deadline=Clock::now()+std::chrono::seconds(3);
    const auto query=[&](const winrt::hstring& selector,bool nodes,const auto& collect){
        try{
            auto operation=nodes?
                DeviceInformation::FindAllAsync(selector,{batteryKey},DeviceInformationKind::Device):
                DeviceInformation::FindAllAsync(selector,{connectedKey,addressKey},DeviceInformationKind::AssociationEndpoint);
            const auto remaining=std::chrono::duration_cast<std::chrono::milliseconds>(deadline-Clock::now());
            if(remaining.count()<=0||operation.wait_for(remaining)!=AsyncStatus::Completed){
                operation.Cancel();
                return;
            }
            for(const auto& item:operation.GetResults())collect(item);
        }catch(...){ /* A missing or inaccessible Bluetooth stack is an empty result. */ }
    };
    std::map<std::wstring,Device> paired;
    const auto endpoints=[&](const winrt::hstring& selector,bool le){
        query(selector,false,[&](const DeviceInformation& item){
            const auto properties=item.Properties();
            if(!winrt::unbox_value_or<bool>(properties.TryLookup(connectedKey),false))return;
            auto address=AddressIn(std::wstring(winrt::unbox_value_or<winrt::hstring>(properties.TryLookup(addressKey),L"")));
            if(address.empty())address=AddressIn(std::wstring(item.Id()));
            if(address.empty())return;
            auto& device=paired[address];
            if(device.name.empty())device.name=std::wstring(item.Name());
            (le?device.le:device.classic)=true;
        });
    };
    endpoints(Bluetooth::BluetoothDevice::GetDeviceSelectorFromPairingState(true),false);
    endpoints(Bluetooth::BluetoothLEDevice::GetDeviceSelectorFromPairingState(true),true);
    if(paired.empty())return {};
    query(L"System.Devices.DeviceInstanceId:~<\"BTH\"",true,[&](const DeviceInformation& item){
        const std::wstring id(item.Id());
        const auto found=paired.find(AddressIn(id));
        if(found==paired.end())return;
        auto& device=found->second;
        // Windows retains levels after disconnection, even for a different
        // (classic or LE) link of a currently connected dual-mode device.
        if(device.level>=0||!(_wcsnicmp(id.c_str(),L"BTHLE",5)==0?device.le:device.classic))return;
        const auto value=item.Properties().TryLookup(batteryKey);
        if(!value)return;
        int level=winrt::unbox_value_or<std::uint8_t>(value,255);
        if(level>100)level=winrt::unbox_value_or<int>(value,-1);
        if(level>=0&&level<=100)device.level=level;
    });
    std::vector<IslandBattery> result;
    for(const auto& [address,device]:paired)
        if(device.level>=0&&!device.name.empty())
            result.push_back({Kind::Bluetooth,device.name,device.level,false,std::hash<std::wstring>{}(address)});
    return result;
}

struct Cache {
    std::mutex lock;
    std::vector<IslandBattery> devices;
    bool busy=false;
    ULONGLONG checkedAt=0;
};
void RefreshBluetooth(const std::shared_ptr<Cache>& cache){
    std::vector<IslandBattery> readings;
    try{
        winrt::init_apartment(winrt::apartment_type::multi_threaded);
        try{readings=BluetoothLevels();}catch(...){}
        winrt::uninit_apartment();
    }catch(...){}
    std::lock_guard guard(cache->lock);
    cache->devices=std::move(readings);
    cache->checkedAt=GetTickCount64();
    cache->busy=false;
}
}

IslandBatteries ReadIslandBatterySnapshot(){
    static const auto cache=std::make_shared<Cache>();
    IslandBatteries out;
    const auto power=control_center::ReadPower(true);
    const auto add=[&](Kind kind,const control_center::Accessory& row){
        using S=control_center::PeripheralState;
        if((row.state==S::Ready&&row.percent>=0&&row.percent<=100)||row.state==S::Charging)
            out.devices.push_back({kind,row.name,row.percent,row.state==S::Charging,row.sourceId});
    };
    add(Kind::Mouse,power.mouse);
    add(Kind::Keyboard,power.keyboard);
    {
        std::lock_guard guard(cache->lock);
        const auto now=GetTickCount64();
        if(!cache->busy&&(!cache->checkedAt||now-cache->checkedAt>=10000)){
            cache->busy=true;
            try{std::thread(RefreshBluetooth,cache).detach();}
            catch(...){cache->busy=false;cache->checkedAt=now;}
        }
        out.pending=cache->busy||power.loading;
        if(now-cache->checkedAt<15000)
            out.devices.insert(out.devices.end(),cache->devices.begin(),cache->devices.end());
    }
    return out;
}

IslandBatteries ReadIslandBatteries(){
    auto out=ReadIslandBatterySnapshot();
    const auto now=GetTickCount64();
    // Keep all connected accessories reachable within the fixed-height card.
    if(out.devices.size()>3){
        const auto pages=(out.devices.size()+2)/3;
        const auto first=out.devices.begin()+3*((now/6000)%pages);
        out.devices.erase(out.devices.begin(),first);
        if(out.devices.size()>3)out.devices.resize(3);
    }
    return out;
}
}

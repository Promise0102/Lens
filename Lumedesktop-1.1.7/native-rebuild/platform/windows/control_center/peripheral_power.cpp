#include "platform/windows/control_center/peripheral_power.h"
#include "vendor/wireless-battery/src/drivers/drivers.h"
#include <algorithm>
#include <functional>
#include <memory>
#include <mutex>
#include <thread>

namespace lume::platform::windows::control_center {
namespace {
using Stage=PeripheralState;
constexpr ULONGLONG cacheTime=60000, retryTime=5000, keepLast=30*60000;
struct Reader {
    std::mutex lock;
    PeripheralPower value;
    std::wstring mouseTransport,keyboardTransport;
};

void SetAbsent(Accessory& device,Stage status){
    device=Accessory{};
    device.state=status;
}
void ResetForRead(Accessory& device){
    device.state=Stage::NoReply;
    device.percent=device.receiverPercent=-1;
    if (!device.lastRead || GetTickCount64()-device.lastRead>keepLast) {
        device.lastLevel=-1;
        device.lastRead=0;
    }
}
void ApplyStatus(Accessory& device,const DeviceStatus& status){
    if(status.asleep || !status.connected){device.state=Stage::Sleeping;return;}
    if(status.percent>=0 && status.percent<=100) {
        device.percent=device.lastLevel=status.percent;
        device.lastRead=GetTickCount64();
    }
    device.receiverPercent=status.receiverPercent;
    if(status.charging)device.state=Stage::Charging;
    else if(device.percent>=0)device.state=Stage::Ready;
}
// The shared receiver IDs alone are insufficient. Require the correct
// vendor collection and report layout. Never open the ordinary input
// stream of a mouse/keyboard or call the upstream generic probe routine.
void Collect(Reader& cache,PeripheralPower& result) {
    auto inventory=EnumHidInventory();
    std::vector<HidColl> mice,vgn,keys;
    bool hasMouse=false,hasKeyboard=false;
    for (const auto& c:inventory.colls) {
        if(c.vid==0x3837 && c.pid==0x1001) {
            hasMouse=true;
            if(c.iface==2 && c.page()==0xff01 && c.usage()==1 && c.featLen()==65 &&
               HidProduct(c)==L"MCHOSE K7 Ultra")mice.push_back(c);
        } else if(c.vid==0x3554 && c.pid==0xfb49) {
            hasMouse=true;
            if(IsVgnF2Receiver(c))vgn.push_back(c);
        } else if(c.vid==0x3554 && c.pid==0xfa09) {
            hasKeyboard=true;
            if(c.iface==1 && c.page()==0xff02 && c.usage()==2 && c.inLen()==20 &&
               c.outLen()==20 && !c.featLen())keys.push_back(c);
        }
    }
    PollContext context;
    const auto prepare=[&](Accessory& row,const std::vector<HidColl>& devices,
                           bool present,std::wstring& previous,bool keyboard) {
        if(devices.size()!=1) {
            previous.clear();
            SetAbsent(row,devices.size()>1?Stage::Ambiguous:present?Stage::InUse:
                     inventory.complete?Stage::Missing:Stage::NoReply);
            return;
        }
        const auto& item=devices.front();
        if(previous!=item.path){row=Accessory{};previous=item.path;}
        ResetForRead(row);
        row.sourceId=std::hash<std::wstring>{}(item.path);
        row.name=keyboard?L"AULA F75":HidProduct(item);
        if(keyboard){
            HidDev descriptor;
            if(!descriptor.OpenFeatureOnly(item) || !descriptor.HasInputOutputReport(0x13)){
                row.state=Stage::InUse; return;
            }
        }
        context.colls.push_back(item);
    };
    // The panel has a single mouse slot. Do not mix readings across receivers.
    prepare(result.mouse,vgn.empty()?mice:vgn,hasMouse,cache.mouseTransport,false);
    prepare(result.keyboard,keys,hasKeyboard,cache.keyboardTransport,true);
    PollMchose(context);
    PollAula(context);
    PollVgnClient(context);
    for(const auto& item:context.out) {
        if(item.kind==DeviceKind::Mouse && ((item.vid==0x3837 && item.pid==0x1001)||
            (item.vid==0x3554 && item.pid==0xfb49)))
            ApplyStatus(result.mouse,item);
        if(item.kind==DeviceKind::Keyboard && item.vid==0x3554 && item.pid==0xfa09){
            if(!item.name.empty() && item.name!=L"AULA wireless keyboard")result.keyboard.name=item.name;
            ApplyStatus(result.keyboard,item);
        }
    }
}
}

PeripheralPower ReadPower(bool request,bool manual) {
    static const auto instance=std::make_shared<Reader>();
    const auto shared=instance;
    std::lock_guard<std::mutex> guard(shared->lock);
    auto& cached=shared->value;
    const auto now=GetTickCount64();
    if(!request || cached.loading || (cached.checkedAt && now-cached.checkedAt<(manual?retryTime:cacheTime)))
        return cached;
    PeripheralPower snapshot=cached;
    cached.loading=true;
    try {
        std::thread([shared,result=std::move(snapshot)]()mutable{
            try{Collect(*shared,result);}
            catch(...){SetAbsent(result.mouse,Stage::NoReply);SetAbsent(result.keyboard,Stage::NoReply);}
            result.checkedAt=GetTickCount64();
            result.loading=false;
            std::lock_guard<std::mutex> guard(shared->lock);
            shared->value=std::move(result);
        }).detach();
    } catch(...) {
        SetAbsent(cached.mouse,Stage::NoReply);SetAbsent(cached.keyboard,Stage::NoReply);
        cached.loading=false;cached.checkedAt=now;
    }
    return cached;
}
}

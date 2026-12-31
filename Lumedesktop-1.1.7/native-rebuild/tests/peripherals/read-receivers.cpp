#include "vendor/wireless-battery/src/drivers/drivers.h"
#include <cstdio>
#include <cstring>

// Tiny integration check, no UI, no device IDs, paths, serials or input streams printed.
// With no argument only the descriptors of supported vendor interfaces are shown.
int main(int argc,char** argv){
    const bool query=argc==2 && std::strcmp(argv[1],"--battery")==0;
    PollContext ctx;
    for(const auto& c: EnumHid()){
        const bool key=c.vid==0x3554 && c.pid==0xfa09 && c.iface==1 && c.page()==0xff02 && c.usage()==2;
        const bool mouse=c.vid==0x3837 && c.pid==0x1001 && c.iface==2 && c.page()==0xff01 && c.usage()==1;
        const bool vgn=IsVgnF2Receiver(c);
        if (!key && !mouse && !vgn)continue;
        std::printf("%s %04X:%04X usage %04X:%04X in=%u out=%u feature=%u\n",key?"keyboard":"mouse",
            c.vid,c.pid,c.page(),c.usage(),c.inLen(),c.outLen(),c.featLen());
        if (mouse && c.featLen()==65 && HidProduct(c)==L"MCHOSE K7 Ultra")ctx.colls.push_back(c);
        if (vgn)ctx.colls.push_back(c);
        if (key && c.inLen()==20 && c.outLen()==20 && !c.featLen()){
            HidDev hid;
            if(hid.OpenFeatureOnly(c) && hid.HasInputOutputReport(0x13)) ctx.colls.push_back(c);
        }
    }
    std::printf("Matched %zu exact vendor collections\n",ctx.colls.size());
    if(!query)return 0;
    PollMchose(ctx);
    PollAula(ctx);
    PollVgnClient(ctx);
    for(const auto& item:ctx.out)
        std::printf("%s level=%d charging=%d asleep=%d reported=%d\n",
            item.kind==DeviceKind::Mouse?"mouse":"keyboard",item.percent,item.charging,item.asleep,item.receiverPercent);
    return !ctx.colls.empty() && ctx.out.size()==ctx.colls.size()?0:1;
}

// Member functions of ControlCenterWindow::Impl. Kept independent of the HID
// worker so the same Direct2D code can be rendered offscreen with fixtures.
    void AccessoryGlyph(bool keyboard,float cx,float cy,float size,float alpha=1) {
        auto& c=*canvas;
        const auto stroke=[&](float x1,float y1,float x2,float y2,float thick=1.4f){
            c.Line(cx+x1*size,cy+y1*size,cx+x2*size,cy+y2*size,0xffffff,alpha,thick*size);
        };
        if(!keyboard) {
            c.AnnularSector(cx,cy-3*size,5.8f*size,7.3f*size,270,180,0xffffff,alpha);
            c.AnnularSector(cx,cy+3*size,5.8f*size,7.3f*size,90,180,0xffffff,alpha);
            stroke(-6.55f,-3,-6.55f,3);stroke(6.55f,-3,6.55f,3);
            stroke(0,-6,0,-2,2);
        } else {
            stroke(-11,-7,11,-7);stroke(11,-7,11,7);stroke(-11,7,11,7);stroke(-11,-7,-11,7);
            for(int j=0;j<2;++j)for(int k=-2;k<=2;++k){
                const float x=static_cast<float>(k)*3.7f;
                c.Rounded({cx+(x-.9f)*size,cy+(-4.5f+3.25f*static_cast<float>(j))*size,1.8f*size,1.8f*size},
                          .4f*size,0xffffff,alpha);
            }
            stroke(-5,3.5f,5,3.5f,1.5f);
        }
    }
    static std::wstring Pct(int value){return std::to_wstring(value)+L"%";}
    std::wstring PowerShort(const cc::Accessory& row)const{
        using S=cc::PeripheralState;
        if(row.percent>=0)return Pct(row.percent);
        if(row.state==S::Charging)return T(L"充电",L"Chg.");
        if(row.state==S::Sleeping)return T(L"休眠",L"Zzz");
        if(row.state==S::Pending)return L"…";
        return L"—";
    }
    static unsigned PowerTint(const cc::Accessory& row){
        if(row.state==cc::PeripheralState::Charging)return 0x6af1be;
        return row.percent<0?0xb2bac7:row.percent<=15?0xff8380:row.percent<=30?0xffc46c:0x71ebba;
    }
    void PowerTile(){
        const auto& mouse=power.mouse;
        const auto& key=power.keyboard;
        constexpr float x=16,y=142;
        Panel({x,y,165,72},18);
        const auto& lower=(key.percent>=0 && (mouse.percent<0 || key.percent<mouse.percent))?key:mouse;
        const bool charging=key.state==cc::PeripheralState::Charging || mouse.state==cc::PeripheralState::Charging;
        const auto color=charging?0x6af1be:PowerTint(lower);
        auto& c=*canvas;
        c.Ellipse({x+12,y+19,34,34},color,.15f);
        c.Rounded({x+18.5f,y+30,19,12},3,color,.90f);
        c.Rounded({x+20,y+31.5f,16,9},1.65f,0x172c2c);
        c.Rounded({x+38.5f,y+34,1.8f,4},.8f,color,.94f);
        if(charging) c.Polygon({x+29,y+31.9f,x+24.2f,y+36.5f,x+27.3f,y+36.5f,x+26.4f,y+40.2f,
                                 x+31.8f,y+35.1f,x+28.5f,y+35.1f},color,1,.35f);
        else if(lower.percent>=0) c.Rounded({x+21.4f,y+33,std::max(1.f,.13f*lower.percent),6},1,color);
        Text(T(L"设备电量",L"Batteries"),{x+54,y+12,86,23},13.5f,1,true);
        Glyph("right",x+138,y+14,.7f);
        AccessoryGlyph(false,x+59,y+49,.64f,.82f);
        AccessoryGlyph(true,x+110,y+49,.65f,.82f);
        Text(PowerShort(mouse),{x+68,y+39,33,20},11.5f,.95f);
        Text(PowerShort(key),{x+121,y+39,38,20},11.5f,.95f);
        Hit({x,y,165,72},"page","accessories");
    }
    void PowerDetails(float height){
        using S=cc::PeripheralState;
        Glyph("back",20,22);Hit({16,16,32,32},"back");
        Text(T(L"设备电量",L"Device batteries"),{60,16,208,32},16,1,true);
        const bool cooling=power.checkedAt && GetTickCount64()-power.checkedAt<5000;
        Button({277,17,79,30},power.loading?T(L"读取中…",L"Reading…"):cooling?T(L"已更新",L"Updated"):T(L"刷新",L"Refresh"),
               "battery-refresh",{},!power.loading&&!cooling);
        const float panelHeight=std::min(118.f,std::max(88.f,(height-126.f)/2));
        const auto entry=[&](bool keyboard,const cc::Accessory& row,float y){
            const auto color=PowerTint(row);
            Panel({16,y,340,panelHeight},16,.082f);
            canvas->Ellipse({30,y+15,38,38},0xffffff,.105f);
            AccessoryGlyph(keyboard,49,y+34,1.f);
            const auto kind=keyboard?T(L"键盘",L"Keyboard"):T(L"鼠标",L"Mouse");
            Text(row.name.empty()?kind:row.name,{80,y+11,180,23},14.5f,1,true);
            const bool cable=row.state==S::Charging;
            const auto primary=row.percent>=0?Pct(row.percent):cable?T(L"充电中",L"Charging"):row.state==S::Sleeping?T(L"休眠",L"Asleep"):L"—";
            canvas->Text(primary,{245,y+12,94,39},row.percent>=0?24.f:16.f,color,1,WidgetTextWeight::Bold,WidgetTextAlign::Right);
            std::wstring status;
            if(row.state==S::Pending)status=T(L"正在读取…",L"Reading…");
            else if(row.state==S::Missing)status=T(L"接收器未连接",L"No receiver");
            else if(row.state==S::InUse)status=T(L"接口不可用",L"Interface unavailable");
            else if(row.state==S::Ambiguous)status=T(L"多个同型号接收器",L"Multiple receivers");
            else if(row.state==S::NoReply)status=T(L"设备未响应",L"No response");
            else if(row.state==S::Sleeping)status=T(L"等待唤醒",L"Waiting for wake");
            else status=kind+(cable&&row.percent==100?T(L" · 已充满",L" · Full"):L" · 2.4 GHz");
            Text(status,{80,y+35,166,17},12,.72f);
            const bool estimated=cable && row.percent<0 && row.receiverPercent>=0;
            const int bar=estimated?row.receiverPercent:row.percent;
            const float barY=y+panelHeight-48;
            canvas->Rounded({32,barY,308,6},3,0xffffff,.16f);
            if(bar>0)canvas->Rounded({32,barY,3.08f*bar,6},3,color,estimated?.53f:1.f);
            std::wstring note;
            if(estimated)note=T(L"接收器报告 ",L"Reported ")+Pct(bar)+T(L"，充电时读数可能不更新",L" · may not update during charging");
            else if(cable)note=row.percent==100?T(L"电量已满",L"Fully charged"):T(L"充电时暂不提供实时百分比",L"No live reading while charging");
            else if(row.state==S::Ready)note=row.percent<=15?T(L"电量较低，建议充电",L"Low battery · charge soon"):T(L"正在使用电池",L"On battery");
            else if(row.lastLevel>=0)note=T(L"上次读数 ",L"Last reading ")+Pct(row.lastLevel)+T(L"，唤醒后刷新",L" · wake and refresh");
            else if(row.state==S::Pending)note=T(L"正在查询设备电量",L"Requesting battery level");
            else if(row.state==S::Missing)note=T(L"插入 2.4 GHz 接收器后刷新",L"Connect the receiver and refresh");
            else if(row.state==S::Ambiguous)note=T(L"请只接入一个同型号接收器",L"Use one receiver of this type");
            else note=T(L"请唤醒设备，或退出设备配置工具后刷新",L"Wake the device or close its configuration tool");
            Text(note,{32,y+panelHeight-33,308,21},11.8f,.78f);
        };
        entry(false,power.mouse,60);
        entry(true,power.keyboard,70+panelHeight);
        const auto elapsed=power.checkedAt?(GetTickCount64()-power.checkedAt)/1000:0;
        const auto updated=power.loading?T(L"正在刷新设备电量…",L"Updating batteries…"):
            elapsed<5?T(L"刚刚更新",L"Updated just now"):std::to_wstring(elapsed)+T(L" 秒前更新",L" seconds ago");
        Text(updated,{16,height-47,340,25},12,.65f,false,WidgetTextAlign::Center);
    }

// Direct2D controls. No separate window, bitmap cache, or polling thread.
// Rows are only created for panels whose backlight could actually be read.
    const Json& Screens()const {return List(Group("brightness"),"displays");}
    static bool BuiltIn(const Json& screen){return screen.value("internal",false);}
    static std::string ScreenId(const Json& screen){return screen.value("id",std::string{});}
    const Json* Screen(const std::string& id)const {
        if(!id.empty())for(const auto& m:Screens())if(ScreenId(m)==id)return &m;
        return nullptr;
    }
    const Json* QuickScreen(bool internal)const{
        const auto active=Group("brightness").value("display",std::string{});
        const Json* first=nullptr;
        for(const auto& m:Screens())if(BuiltIn(m)==internal&&!ScreenId(m).empty()){
            if(ScreenId(m)==active)return &m;
            if(!first)first=&m;
        }
        return first;
    }
    int ExternalScreens()const{
        return static_cast<int>(std::count_if(Screens().begin(),Screens().end(),
            [](const auto& m){return !BuiltIn(m);}));
    }
    bool Rejected(const Json& m)const{
        const auto& failures=List(Group("brightness"),"failed");
        return std::find(failures.begin(),failures.end(),ScreenId(m))!=failures.end();
    }
    int LampLevel(const Json& m){
        return std::clamp(Value("light:"+ScreenId(m),m.value("level",Group("brightness").value("level",0))).get<int>(),0,100);
    }
    int QuickRows()const{return (QuickScreen(true)?1:0)+(QuickScreen(false)?1:0);}
    int PanelHeight()const{
        if(!page.empty())return kHeight;
        const int rows=std::max(reservedRows,QuickRows());
        return kHeight+(rows-1)*52;
    }
    void MonitorGlyph(float x,float y,bool internal,float alpha=1.f){
        if(internal){Glyph("sun",x,y,alpha);return;}
        const auto line=[&](float x1,float y1,float x2,float y2){
            canvas->Line(x+x1,y+y1,x+x2,y+y2,0xffffff,alpha,1.55f);
        };
        line(1,3,19,3);line(19,3,19,15);line(19,15,1,15);line(1,15,1,3);
        line(10,15,10,18);line(6,18,14,18);
    }
    std::wstring ScreenName(const Json& m)const {
        if(BuiltIn(m))return T(L"内置屏",L"Built-in");
        auto name=Wide(m.value("name",std::string{}));
        return name.empty()?T(L"外接屏",L"External"):name;
    }
    void LampTrack(const Json& m,float left,float center){
        const int value=LampLevel(m);
        const float travel=289-left;
        const float fill=travel*value/100.f;
        canvas->Rounded({left,center-3,travel,6},3,0xffffff,.19f);
        if(fill>0)canvas->Rounded({left,center-3,fill,6},3,Accent());
        canvas->Ellipse({left+fill-9,center-9,18,18},0xffffff);
        const bool bad=Rejected(m);
        Text(bad?T(L"失败",L"Error"):Pct(value),{297,center-16,47,32},12,bad?1.f:.86f,false,WidgetTextAlign::Right);
        Hit({left-9,center-16,travel+18,32},"slider:light:"+ScreenId(m),left,fresh);
    }
    float MainBrightness(){
        float y=278;
        for(bool internal:{true,false})if(const auto* m=QuickScreen(internal)){
            Panel({16,y,340,40},14,.06f);
            MonitorGlyph(28,y+10,internal);
            Text(ScreenName(*m),{56,y,67,40},11.5f,.95f,true);
            Hit({16,y,110,40},"page","brightness");
            LampTrack(*m,137,y+20);y+=52;
        }
        return reservedRows?278.f+52.f*reservedRows:y;
    }
    void BrightnessDetails(float height){
        Glyph("back",20,22);Hit({16,16,32,32},"back");
        Text(T(L"屏幕亮度",L"Display brightness"),{56,16,194,32},16,1,true);
        Button({270,16,86,32},T(L"重新检测",L"Rescan"),"rescan-light");
        const auto& screens=Screens();
        const float footer=height-44;
        if(screens.empty()){
            Panel({16,64,340,footer-82},18);
            MonitorGlyph(176,115,false,.8f);
            Text(fresh?T(L"未检测到可调亮度的屏幕",L"No adjustable display found"):T(L"正在检测显示器…",L"Checking displays…"),
                {24,155,324,28},14,1,true,WidgetTextAlign::Center);
            Text(T(L"外接屏请确认电源、视频线与 DDC/CI 开关",L"Check power, cable and DDC/CI on the monitor."),
                {22,190,328,22},11.5f,.68f,false,WidgetTextAlign::Center);
        }else{
            const auto selected=Group("brightness").value("display",std::string{});
            const auto* active=Screen(selected);
            if(!active)active=&screens.front();
            const bool canLink=ExternalScreens()>1;
            if(canLink){
                Panel({16,60,120,32},10);
                Text(T(L"外屏联动",L"Link ext."),{26,60,68,32},12,.94f,true);
                canvas->Rounded({95,67,32,18},9,linkExternal?Accent():0xffffff,linkExternal?1.f:.22f);
                canvas->Ellipse({linkExternal?111.f:97.f,69,14,14},0xffffff);
                Hit({16,60,120,32},"link-light");
            }else Text(T(L"快捷亮度",L"Quick presets"),{22,60,112,32},12,.76f,true);
            const int level=LampLevel(*active);
            for(int i=0;i<3;++i){
                const int pct=(i+1)*25;
                const float x=146.f+i*71.f;
                if(pct==level)canvas->Rounded({x,60,65,32},10,Accent(),.92f);
                else Panel({x,60,65,32},10,.09f);
                Text(Pct(pct),{x,60,65,32},12,1,true,WidgetTextAlign::Center);
                Hit({x,60,65,32},"light-preset",{{"id",ScreenId(*active)},{"level",pct}},fresh);
            }
            const int visibleRows=std::clamp(static_cast<int>((footer-98.f)/76.f),1,3);
            scroll=std::clamp(scroll,0,std::max(0,static_cast<int>(screens.size())-visibleRows));
            for(int i=0;i<visibleRows&&i+scroll<static_cast<int>(screens.size());++i){
                const auto& m=screens[static_cast<std::size_t>(scroll+i)];
                const bool marked=ScreenId(m)==ScreenId(*active);
                const float y=104.f+i*76.f;
                Panel({16,y,340,69},15,.078f);
                if(marked)canvas->Rounded({16,y,340,69},15,Accent(),.15f);
                MonitorGlyph(28,y+10,BuiltIn(m));
                Text(ScreenName(m),{57,y+4,182,32},13,.99f,true);
                Text(marked?T(L"已选中",L"Selected"):T(L"选择",L"Select"),{244,y+4,99,32},11.5f,marked?.96f:.59f,false,WidgetTextAlign::Right);
                Hit({16,y,340,35},"display",ScreenId(m),fresh);
                Glyph("sun",28,y+41,.75f);
                LampTrack(m,64,y+51);
            }
            if(static_cast<int>(screens.size())>visibleRows){
                const float track=visibleRows*76.f-7;
                const float knob=track*visibleRows/static_cast<float>(screens.size());
                canvas->Rounded({361,104+track*scroll/static_cast<float>(screens.size()),3,knob},1.5f,0xffffff,.55f);
            }
        }
        const bool error=!List(Group("brightness"),"failed").empty();
        const bool limited=Group("brightness").value("externalUnavailable",0)>0;
        Text(settingsFailed?T(L"设置未能打开",L"Settings unavailable"):
             error?T(L"亮度设置失败，请重新检测",L"Write failed. Rescan displays."):
             limited?T(L"部分外屏不可调，请检查 DDC/CI",L"Check DDC/CI for missing displays"):
             screens.empty()?T(L"接通屏幕后可重新检测",L"Reconnect and rescan"):
             T(L"点击屏幕名称选择，滚轮微调",L"Pick a screen. Scroll to adjust."),
             {21,footer,222,30},11.4f,.7f);
        Button({254,footer,102,30},T(L"显示设置",L"Display settings"),"settings","display");
    }

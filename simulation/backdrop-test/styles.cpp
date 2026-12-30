// Offline test: CLI operations affect a private copy of the portable configuration.
// This executable never launches a Windhawk engine or opens a system panel.
#include "apps/shell/explorer_glass.cpp"
#include <iostream>
#include <stdexcept>
using namespace lume::shell;
int main(){
    const auto root=EngineRoot();
    const auto scope=root.parent_path().parent_path().filename().wstring();
    if(scope.find(L"style-check-")!=0||!OnlyBundledStyles(root))return 2;
    std::vector<Handle> locks;
    for(const auto& p:explorer_files::files){
        Handle file;
        if(!MatchFile(root/p.path,p.sha,file))return 3;
        locks.push_back(std::move(file));
    }
    const auto exercise=[&](unsigned mask,const char* mode,int alpha,const char* preset){
        if(!ConfigureStyles(root,mask,mode,alpha,preset))throw std::runtime_error("style update failed");
        for(const auto& style:explorer_files::modules){
            const auto file=ModFile(root,style);
            const bool enabled=Field(file,L"Mod",L"Disabled")==L"0";
            const auto off=L"|"+Field(file,L"Mod",L"ExcludeCustom")+L"|";
            const auto applies=[&](const wchar_t* app,unsigned bit){
                const bool hit=enabled&&off.find(std::wstring(L"|")+app+L"|")==off.npos;
                if(hit!=!!(mask&bit))throw std::runtime_error("sibling switch affected the wrong process");
            };
            switch(style.mask){
            case 1: applies(L"StartMenuExperienceHost.exe",1);applies(L"SearchHost.exe",16);applies(L"SearchApp.exe",16);break;
            case 4: applies(L"ShellExperienceHost.exe",4);applies(L"ShellHost.exe",32);break;
            case 2: applies(L"explorer.exe",2);break;
            case 8: applies(L"SystemSettings.exe",8);break;
            default: throw std::runtime_error("unknown surface");
            }
        }
    };
    try{
        exercise(63,"frost",72,"liquid");
        exercise(2,"lite",82,"liquid");
        exercise(13,"frost",57,"clear");
        exercise(56,"frost",61,"soft");
        exercise(48,"zen",77,"zen");
        exercise(63,"zen",77,"zen");
        for(unsigned i=0;i<64;++i)exercise(i^(i>>1),"zen",77,"zen");
        exercise(63,"zen",77,"zen");
        for(const auto& style:explorer_files::modules){
            const auto file=ModFile(root,style);
            const auto check=[&](const wchar_t* key,const wchar_t* expected){
                if(Field(file,L"Settings",key)!=expected)throw std::runtime_error("upstream preset mismatch");
            };
            check(L"theme",style.custom);
            if(style.mask==2){
                check(L"tintPreset",L"followSystem");check(L"tintOpacity",L"23");check(L"textColorMode",L"system");
                check(L"backgroundTranslucentEffect",L"");check(L"fieldOpacity",L"0");check(L"contextMenuEnable",L"0");
            }else{
                check(L"blurPreset",style.mask==1?L"5":style.mask==4?L"3":L"0");
                check(L"opacityPreset",L"0");check(L"luminosityPreset",style.mask==8?L"10":L"20");
            }
        }
        const auto target=ModFile(root,explorer_files::modules[2]);
        const auto stamp=fs::last_write_time(target);
        exercise(63,"zen",77,"zen");
        if(stamp!=fs::last_write_time(target))return 5;
        if(!WritePrivateProfileStringW(L"Mod",L"ExcludeCustom",L"SearchHost.exe",target.c_str())||OnlyBundledStyles(root))return 7;
        if(!WritePrivateProfileStringW(L"Mod",L"ExcludeCustom",nullptr,target.c_str())||!OnlyBundledStyles(root))return 8;
        if(!WritePrivateProfileStringW(L"Mod",L"IncludeCustom",L"not-an-app.invalid",target.c_str())||OnlyBundledStyles(root))return 6;
        std::cout<<"PASS: real portable CLI, all 64 six-switch masks, ZenDesktop deployment presets, unchanged settings, rejected unexpected scope.\n";
    }catch(const std::exception& e){std::cerr<<e.what()<<std::endl;return 4;}
}

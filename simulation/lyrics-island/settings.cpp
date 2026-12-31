#include "apps/shell/lyrics_overlay_session.h"
#include "apps/shell/netease_local_lyrics.h"
#include "apps/shell/caption_clock.h"
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <stdexcept>
using namespace lume;
namespace fs=std::filesystem;
using J=nlohmann::json;

void verify(bool ok,const char* what){if(!ok)throw std::runtime_error(what);}
J State(shell::IslandLyrics& prefs){auto body=prefs.State();return J::parse(body.begin(),body.end());}
bool Send(shell::IslandLyrics& prefs,std::string action,std::string key={},J value={}){
    J data={{"scope","lyricOverlay"},{"version",1},{"action",action}};
    if(!key.empty()){data["key"]=key;data["value"]=value;}
    auto line=data.dump();return prefs.HandleMessage({std::wstring(line.begin(),line.end())});
}
int main(){
  try{
    const auto temp=fs::current_path();
    if(temp.filename().wstring().rfind(L"prefs-",0)!=0)return 7;
    const auto file=temp/"island.json";
    const auto migration=temp/"legacy.json";
    for(int shape=0;shape<3;++shape)for(const bool enabled:{true,false}){
        J legacy={{"version",1},{"enabled",enabled},{"fontSize",13},{"offsetMs",0},{"fullscreen",true}};
        if(shape==1){legacy["position"]="top";legacy["fontSize"]=24;}
        if(shape==2)legacy["online"]=true;
        std::ofstream(migration)<<legacy.dump();
        shell::IslandLyrics old(migration.u8string());old.Restore();
        verify(old.LocalPlayer()==enabled&&old.Enabled()==enabled,"legacy local reader follows prior lyrics flag");
        verify(old.Online()==(shape==2&&enabled),"upgrade preserves online preference");
        verify(Send(old,"set","enabled",!enabled)&&old.LocalPlayer()==enabled,"turning lyrics on/off keeps reader setting");
        shell::IslandLyrics restored(migration.u8string());restored.Restore();
        verify(restored.LocalPlayer()==enabled&&restored.Enabled()!=enabled,"independent preferences after save");
        verify(Send(restored,"set","localPlayer",!enabled)&&restored.Enabled()!=enabled,"changing reader does not touch lyrics");
        verify(State(restored)["online"]==(shape==2),"reader does not affect online preference");
    }
    std::ofstream(file)<<R"({"enabled":true,"position":"bottom","fontSize":24,"fullscreen":true,"offsetMs":0,"version":1})";
    shell::IslandLyrics prefs(file.u8string());prefs.Restore();
    verify(State(prefs)["fontSize"]==13&&!State(prefs).contains("position"),"legacy settings");
    verify(!Send(prefs,"set","position","bottom")&&!Send(prefs,"set","online","false")&&!Send(prefs,"set","fontSize",18),"unsupported setting");
    verify(prefs.LocalPlayer()&&State(prefs)["localPlayer"]==true&&!Send(prefs,"set","localPlayer",1)&&
           !Send(prefs,"set","localPlayer","false"),"strict local reader boolean");
    verify(!prefs.Online()&&Send(prefs,"set","online",true)&&prefs.Online(),"explicit online preference");
    verify(Send(prefs,"set","fullscreen",false)&&Send(prefs,"set","fontSize",16)&&Send(prefs,"set","offsetMs",600),"save settings");
    shell::IslandLyrics next(file.u8string()); next.Restore();
    verify(next.Online()&&State(next)["offsetMs"]==600&&State(next)["fontSize"]==16&&!State(next)["fullscreen"].get<bool>(),"restore");
    verify(Send(next,"preview"),"preview");
    const auto tick=GetTickCount64();const auto demo=next.Preview(tick);
    verify(demo&&demo->lyrics&&demo->lyricOffsetMs==0&&demo->lyricFontSize==16&&!next.Preview(tick+7100),"preview duration");
    verify(demo->lyrics->size()==5&&dynamic_island::CurrentLyric(*demo,3.8).text==L"展开查看五行歌词","five-line preview display");
    fs::create_directories(temp/"Lyrics");
    {std::ofstream out(temp/"Lyrics"/L"模拟演示 - 测试时间轴.lrc",std::ios::binary);out<<"[00:00.00]第一行测试\n[00:02.00]第二行测试\n[00:04.00]第三行测试\n";}
    shell::NeteaseLocalLyrics local((temp/"Lyrics").u8string());
    dynamic_island::Media media;media.available=true;media.session=5;media.id="test";media.app="LumaDesk:caption";
    media.artist=L"模拟演示";media.title=L"测试时间轴";media.duration=8;media.playing=true;
    dynamic_island::LyricCues cues;
    for(int i=0;i<100&&!cues;++i){cues=local.Lookup(media);Sleep(10);}
    verify(cues&&cues->size()==3,"asynchronous cue loading without a clock");
    shell::CaptionClock clock;
    clock.Apply(media,cues,L"",1000);
    verify(!media.lyrics&&media.untimedPreview==cues&&!media.positionKnown,"untimed preview");
    clock.Apply(media,cues,L"第二行测试",1200);
    verify(media.positionKnown&&media.estimatedPosition&&media.position==2&&media.lyrics==cues,"visible line anchor");
    media.positionKnown=true;media.estimatedPosition=false;media.position=1.6;
    clock.Apply(media,cues,L"第三行测试",1450);
    verify(media.positionKnown&&!media.estimatedPosition&&media.position==1.6&&media.lyrics==cues&&!media.untimedPreview,"real timing wins");
    next.Style(media);
    const auto line=dynamic_island::CurrentLyric(media,1.6);
    verify(line.text==L"第二行测试"&&line.next==L"第三行测试","synchronized current/next and offset");
    verify(dynamic_island::CurrentLyric(media,1.3,line.start).text==line.text,"ignore coarse player rollback at a line boundary");
    verify(dynamic_island::CurrentLyric(media,0.,line.start).text==L"第一行测试","restart always releases hold even with a positive offset");
    verify(dynamic_island::CurrentLyric(media,1.9,4.).text==line.text,"1.5s backward seek releases lyric hold");
    verify(dynamic_island::CurrentLyric(media,1.3).text==L"第一行测试","scrubbing bypasses hold");
    media.playing=false;
    verify(dynamic_island::CurrentLyric(media,1.3,line.start).text==L"第一行测试","paused timeline remains exact");
    verify(dynamic_island::CurrentLyric(media,1.6).text==line.text,"pause");
    verify(dynamic_island::CurrentLyric(media,.2).text==L"第一行测试","seek");
    media.id="next";media.title=L"无匹配";media.lyrics=local.Lookup(media);
    verify(!media.lyrics,"stale lyrics after skip");
    media.liveLyric=L"当前可见行";media.positionKnown=false;
    verify(dynamic_island::CurrentLyric(media,0).text==media.liveLyric,"untimed live caption");
    verify(Send(next,"set","enabled",false)&&!next.Enabled()&&!next.Preview(tick+100),"disable");
    verify(next.LocalPlayer()&&!next.Online(),"local playback may remain enabled without lyrics");
    verify(Send(next,"set","localPlayer",false)&&!next.LocalPlayer()&&!next.Enabled(),"disable independent reader");
    verify(Send(next,"reset")&&next.Enabled()&&next.LocalPlayer()&&!next.Online(),"safe defaults");
    next.Shutdown();verify(!next.LocalPlayer()&&!Send(next,"reset"),"shutdown");
    shell::IslandLyrics unsaved("");unsaved.Restore();
    verify(Send(unsaved,"set","localPlayer",false)&&State(unsaved)["error"]=="save"&&unsaved.LocalPlayer(),"save failure keeps reader setting");
    std::cout<<"PASS: island-only settings, local timeline, live text, pause, seek, offset, preview, track switch, no network or music.\n";
  }catch(const std::exception& ex){std::cerr<<ex.what()<<"\n";return 2;}
}

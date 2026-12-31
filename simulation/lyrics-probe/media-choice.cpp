// Pure synthetic policy tests: no SMTC manager, application, window or network.
#include "platform/windows/dynamic_island/system_media_filter.h"
#include <iostream>
#include <stdexcept>
using namespace lume::platform::windows::system_media;
namespace {
unsigned checks=0;
void Expect(bool value,const char* name){++checks;if(!value)throw std::runtime_error(name);}
bool Reject(View app,View title=L"session",View artist={},View album={},View sub={},View owner={},Kind type=Kind::Unknown){
    return Filtered(app,title,artist,album,sub,owner,type);
}
}
int main(){
    try{
        for(const auto* app:{L"Douyin.EXE",L"DouYin",L"C:\\Tools\\Douyin.exe",L"ByteDance.Douyin_123abc!App",
            L"com.ss.android.ugc.aweme",L"com.ss.iphone.ugc.aweme",L"com.bytedance.douyin.pc",L"抖音",
            L"抖音电脑版.exe",L"字节跳动.抖音_abc!App",L"https://live.douyin.com/room"})
            Expect(Reject(app),"native Douyin app");
        for(const auto* app:{L"DouyinMusic.exe",L"NotDouyin.exe",L"抖音音乐.exe",L"C:\\Douyin\\Music.exe",
            L"QQMusic.exe",L"CloudMusic",L"Chrome",L"Microsoft.MicrosoftEdge_12345!App",L"Firefox.exe"})
            Expect(!Reject(app,L"我在抖音听到的歌",L"歌手"),"unrelated session or ordinary song");
        Expect(!Reject(L"cloudmusic.exe",L"抖音",L"抖音"),"title and artist are not app identities");
        Expect(!Reject(L"chrome.exe",L"抖音"),"single song title");
        Expect(!Reject(L"chrome.exe",L"曲名 - 抖音",{}, {}, {}, {}, Kind::Music),"music title with apparent brand");
        Expect(Reject(L"Chrome",L"演示视频 - 抖音",{}, {}, {}, {}, Kind::Video),"identified browser page");
        Expect(Reject(L"MSEdge",L"演示页面",L"www.DOUYIN.COM"),"browser domain");
        Expect(Reject(L"firefox.exe",L"演示页面",{},L"https://v.douyin.com/x"),"browser album URL");
        Expect(Reject(L"chrome.exe",L"演示页面",{}, {},L"抖音 - 记录美好生活"),"site subtitle");
        Expect(Reject(L"msedge.exe",L"演示页面",{}, {}, {},L"抖音"),"site label");
        Expect(!Reject(L"Firefox",L"演示",L"https://notdouyin.com",L"https://douyin.com.fake",
            L"https://unrelated.example/?redirect=https://douyin.com",L"https://douyin.com@unrelated.example"),"lookalikes");
        for(auto id:{L"QQMusic.exe",L"SpotifyAB.SpotifyMusic_abcd!Spotify",L"AppleMusic.exe",L"KuGou.exe",L"SodaMusic.exe"})
            Expect(LyricPlayer(id),"known music players may match lyrics");
        for(auto id:{L"QQ.exe",L"NotQQMusic.exe",L"Chrome",L"Douyin.QQMusic",L"Browser.Spotify",L"Video.exe"})
            Expect(!LyricPlayer(id),"unrelated session must not submit metadata");
        Expect(Rank(L"cloudmusic.exe",Kind::Unknown,true,false,false)>Rank(L"Chrome",Kind::Video,true,true,true),"active music beats foreground video");
        Expect(Rank(L"example",Kind::Music,true,false,false)>Rank(L"cloudmusic.exe",Kind::Music,false,true,true),"playing beats paused");
        Expect(Rank(L"example",Kind::Image,true,true,true)<0,"non-playable media");
        Capabilities flags{};flags.previous=flags.next=flags.pause=flags.play=flags.canRepeat=flags.canSeek=true;
        for(auto command:{Command::Play,Command::Pause,Command::Previous,Command::Next,Command::Seek,Command::Repeat}){
            Expect(CanIssue(8,"track",8,"track",flags,command,400,true,false),"identified session");
            Expect(!CanIssue(8,"track",3,"track",flags,command,400,true,false),"different browser tab");
            Expect(!CanIssue(8,"track",8,"next",flags,command,400,true,false),"track changed");
            Expect(!CanIssue(8,"track",8,"track",flags,command,400,false,false),"session gone");
            Expect(!CanIssue(8,"track",8,"track",flags,command,400,true,true),"same tab now Douyin");
            Expect(!CanIssue(8,"track",8,"track",flags,command,3001,true,false),"request expired");
            Expect(!CanIssue(8,"track",8,"track",{},command,400,true,false),"unsupported");
        }
        std::int64_t ticks=0;
        Expect(SeekTicks(2.5,5000000,125000000,0,0,ticks)&&ticks==30000000,"seek ticks plus timeline start");
        Expect(!SeekTicks(-2.5,0,125000000,0,0,ticks),"negative seek");
        Expect(!SeekTicks(3.0,0,125000000,0,25000000,ticks),"seek maximum");
        Expect(!SeekTicks(std::numeric_limits<double>::infinity(),0,125000000,0,0,ticks),"invalid seek");
        Expect(RepeatValue(0)&&RepeatValue(1)&&RepeatValue(2)&&!RepeatValue(-1)&&!RepeatValue(3),"repeat values");
        std::cout<<"PASS synthetic media source selection and command-routing policy: "<<checks<<" checks.\n";
    }catch(const std::exception& e){std::cerr<<"FAIL: "<<e.what()<<"\n";return 1;}
}

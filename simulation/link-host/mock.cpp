// Test-only stand-ins for the two executables. Uses synthetic text and
// local files. No network, clipboard, registry, Explorer or visible windows.
#include <windows.h>
#include <fstream>
#include <iostream>
#include <string>
#include <filesystem>
namespace fs=std::filesystem;
void mark(const char* path){std::ofstream(path)<<"fixture";}
int main(int argc,char** argv){
    if(fs::current_path().filename()!=L"Link"||!fs::exists("../fixture.marker"))return 4;
    if(argc==1){
        MSG msg{};
        PeekMessageW(&msg,nullptr,0,0,PM_NOREMOVE);
        if(fs::exists("create.config")&&!fs::exists("config.yaml"))mark("config.yaml");
        if(fs::exists("wind.started"))mark("started.again");
        mark("wind.started");
        while(!fs::exists("quit.flag")){
            if(PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)&&msg.message==WM_QUIT)break;
            Sleep(10);
        }
        mark("wind.exit");
        return 0;
    }
    if(argc!=2||std::string(argv[1])!="--stdio")return 5;
    if(GetFileType(GetStdHandle(STD_INPUT_HANDLE))!=FILE_TYPE_PIPE||
       GetFileType(GetStdHandle(STD_OUTPUT_HANDLE))!=FILE_TYPE_PIPE)return 6;
    mark("drop.started");
    if(fs::exists("hold.waiting")){
        std::cout<<R"({"type":"waiting"})"<<std::endl;
        mark("drop.waiting");
        for(int i=0;i<500&&!fs::exists("ready.now");++i)Sleep(10);
    }
    const bool firstEmpty=fs::exists("first.empty");
    if(firstEmpty){
        // A real channel cannot become ready until Rust creates its config.
        for(int i=0;i<500&&!fs::exists("config.yaml");++i)Sleep(10);
        if(!fs::exists("config.yaml"))return 8;
        fs::remove("first.empty");
        std::cout<<R"({"type":"devices","phones":[]})"<<std::endl;
    }
    const std::string line=u8R"({"type":"devices","phones":[{"id":"0123456789abcdef0123456789abcdef","name":"模拟设备","online":true},{"id":"ffffffffffffffffffffffffffffffff","name":"Offline","online":false}]})";
    if(!firstEmpty){
        if(!fs::exists("drop.waiting"))std::cout<<"\xef\xbb\xbf";
        std::cout<<line.substr(0,13)<<std::flush;
        Sleep(10);
        std::cout<<line.substr(13)<<std::endl;
    }
    std::string request;
    while(std::getline(std::cin,request)){
        if(fs::exists("drop.pause")){
            fs::remove("drop.pause");
            std::cout<<R"({"type":"waiting"})"<<std::endl;
            for(int i=0;i<500&&!fs::exists("drop.resume");++i)Sleep(10);
            std::cout<<line<<std::endl;
        }
        if(request==R"({"action":"stop"})"){
            mark("drop.exit");
            return 0;
        }
        if(request==R"({"action":"codex","enabled":true})"){if(fs::exists("codex.on"))mark("codex.again");mark("codex.on");continue;}
        if(request==R"({"action":"codex","enabled":false})"){mark("codex.off");continue;}
        if(request==R"({"action":"notify","app":"Codex","kind":"choice"})"){mark("choice.once");continue;}
        if(request==R"({"action":"notify","app":"fixture","kind":"progress"})"){
            mark(fs::exists("notify.once")?"notify.twice":"notify.once");continue;
        }
        if(request.find(R"("id":"0123456789abcdef0123456789abcdef")")!=std::string::npos&&
           request.find(u8"虚构测试.apk")!=std::string::npos&&request.find(R"("action":"send")")!=std::string::npos)mark("accepted");
        std::cout<<R"({"type":"devices","phones":[]})"<<std::endl;
    }
    return 7;
}

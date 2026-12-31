#include "apps/shell/link_receive.h"
#include <fstream>
#include <iostream>
#include <stdexcept>

namespace fs=std::filesystem;
namespace receive=lume::shell::link_receive;
void Check(bool ok,const char* message){if(!ok)throw std::runtime_error(message);}
void Save(const fs::path& path,const std::string& content){
    std::ofstream file(path,std::ios::binary|std::ios::trunc);
    file.write(content.data(),static_cast<std::streamsize>(content.size()));
    Check(!!file,"write fixture");
}
std::string Load(const fs::path& path){
    std::ifstream file(path,std::ios::binary);
    return {std::istreambuf_iterator<char>(file),{}};
}
void Verify(){
    const auto root=fs::current_path();
    Check(root.filename().wstring().rfind(L"Lens-Receive-",0)==0&&fs::is_regular_file(root/L"fixture.marker"),"simulation folder");
    const auto link=root/L"Link",dest=root/L"中文 #1 '收件'",profile=root/L"TestProfile",desktop=profile/L"Desktop";
    const auto config=link/L"config.yaml";
    fs::create_directory(link);fs::create_directory(dest);fs::create_directory(profile);
    Check(SetEnvironmentVariableW(L"USERPROFILE",profile.c_str())!=0,"mock user profile");
    Check(receive::Valid(dest.wstring())&&receive::Valid(link.wstring()),"writable folders");
    Check(receive::Read(link)==link.wstring(),"fallback link dir");
    fs::create_directory(desktop);
    Check(receive::Read(link)==desktop.wstring(),"default desktop");
    Check(!receive::Set(link,dest.native())&&!fs::exists(config),"never create missing config");
    const std::string head="\xef\xbb\xbf# retained comment\r\nserverPort: '6779'\r\nsecretKeyHex: synthetic-key-only\r\nshowToolbarIcon: true\r\nautoStart: false\r\nsavePath:  ";
    const std::string tail="   # retain this comment\r\nlanguage: zh-CN\r\nlogLevel: INFO\r\nallowToBeSearchedOnce: false\r\nexternalIPs: null\r\ntrustedRemoteHosts:\r\n- 127.0.0.1\r\n- localhost\r\n- ::1\r\nrelayServerAddress: ''\r\nrelaySecretKey: ''\r\nenableRelay: false\r\ntlsDomainMode: 0";
    Save(config,head+desktop.u8string()+tail);
    Check(receive::Read(link)==desktop.native(),"unquoted savePath");
    Check(receive::Set(link,dest.native()),"atomic update");
    Check(receive::Read(link)==dest.native(),"UTF-8 and quoted path");
    const auto expected=head+"'"+root.u8string()+"\\中文 #1 ''收件'''"+tail;
    Check(Load(config)==expected,"preserve all other bytes");
    Check(receive::Set(link,dest.native())&&Load(config)==expected,"idempotent change");
    Check(receive::Set(link,desktop.native()),"restore");
    Save(config,"savePath: ./\ntrustedRemoteHosts:\n  - 'test'\n");
    Check(receive::Read(link)==link.native(),"relative dot fallback");
    auto escaped=desktop.u8string();
    for(std::size_t i=0;(i=escaped.find('\\',i))!=escaped.npos;i+=2)escaped.insert(i,1,'\\');
    Save(config,"---\nsavePath: \""+escaped+"\"\nexternalIPs: []\n...\n");
    Check(receive::Read(link)==desktop.native()&&receive::Set(link,dest.native()),"double quoted path and list");
    const auto plain="savePath: "+desktop.u8string()+"\n";
    for(const std::string& fault:std::vector<std::string>{
        "", "serverPort: '6779'\n",plain+plain,plain+"'savePath': 'wrong'\n","  "+plain,plain+"  savePath: .\n",
        plain+"mode: ok\nmode: overwritten\n",plain+"bad line\n",plain+"malformed: 'open\n",plain+"other: [\n",
        "savePath: |\n  value\n","savePath: *name\n","savePath: 'unfinished\n","savePath: './' trailing\n",
        "savePath: \\\\server\\share\n","savePath: ..\\relative\n","savePath: C:\\..\\x\n","savePath: \xff\n",
        plain+std::string(1,'\0'),plain+std::string(512*1024,'a')}){
        Save(config,fault);
        Check(receive::Read(link).empty()&&!receive::Set(link,dest.native())&&Load(config)==fault,"reject unsafe YAML");
    }
    Save(config,plain);
    for(const std::wstring& bad:std::vector<std::wstring>{L"",L"relative",L"\\\\server\\share",L"\\\\?\\C:\\",
        L"shell:Downloads",L"C:foo",L"C:\\con.txt",L"C:\\fake:stream",L"C:\\dir.\\file",L"C:\\dir\\..",
        dest.native()+L"\\.",dest.native()+L" ",dest.native()+std::wstring(1,L'\0'),config.native(),(root/L"missing").native()}){
        Check(!receive::Valid(bad)&&!receive::Set(link,bad)&&Load(config)==plain,"reject invalid destination");
    }
    auto held=CreateFileW(config.c_str(),GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
    Check(held!=INVALID_HANDLE_VALUE,"hold original");
    Check(!receive::Set(link,dest.native())&&Load(config)==plain,"sharing violation leaves config unchanged");
    CloseHandle(held);
    Check(std::distance(fs::directory_iterator(link),fs::directory_iterator{})==1,"no staged credentials left");
    auto second=root/L"second.yaml";
    Check(!!CreateHardLinkW(second.c_str(),config.c_str(),nullptr),"create mock hardlink");
    Check(receive::Read(link).empty()&&!receive::Set(link,dest.native())&&Load(config)==plain,"reject hardlinked config");
    fs::remove(second);
    auto redirect=root/L"mock-symlink";
    if(CreateSymbolicLinkW(redirect.c_str(),profile.c_str(),SYMBOLIC_LINK_FLAG_DIRECTORY|SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE)){
        const auto indirect=(redirect/L"Desktop").native();
        Check(!receive::Valid(indirect)&&!receive::Set(link,indirect),"reject reparse parent");
        fs::remove(redirect);
    }
    Check(receive::Set(link,dest.native())&&receive::Read(link)==dest.native(),"recovery after rejected writes");
    fs::remove(config);fs::remove(link);fs::remove(dest);fs::remove(desktop);fs::remove(profile);
}
int main(){
    try{Verify();std::cout<<"PASS: WindSend receive folder, atomic preservation, invalid YAML, local-only paths, no UI or network.\n";return 0;}
    catch(const std::exception& e){std::cerr<<"FAIL: "<<e.what()<<"\n";return 1;}
}

#pragma once
// All settings, Explorer actions, picker selections and keyboard hooks are
// simulated. The two marker files are empty and only satisfy Ordinary() in
// the real host. No desktop, registry, clipboard, LAN, or profile is touched.
#include <windows.h>
#include <functional>
#include <optional>
#include <string>
#include <filesystem>
#include <fstream>
#include <utility>

namespace fixture {
constexpr char prefs[]="mock-settings.json";
std::string saved,stage;
bool writeFailure=false,renameFailure=false,hookFailure=false,rejectedFolder=false;
int enables=0,disables=0,configured=0,writes=0,opens=0;
constexpr wchar_t defaultFolder[]=L"X:\\Mock\\旧文件夹";
constexpr wchar_t newFolder[]=L"X:\\Mock\\手机的文件 #1";
constexpr wchar_t nextFolder[]=L"X:\\Mock\\D'Angelo";
std::wstring current=defaultFolder,opened,initial;
std::optional<std::wstring> picker;
}

namespace lume::platform::windows {
struct PasteAppearance {
    int position=0,material=0,offsetX=0,offsetY=0;
    int radius=15,fontSize=13,width=316,opacity=85,accent=0x6769ee;
};
inline int mockCount=0, mockLimit=5;
inline PasteAppearance lastStyle;
class PasteHistory final {
    bool enabled=false;
    std::function<void()> notify;
public:
    void SetChanged(std::function<void()> value){notify=std::move(value);}
    void SetLimit(int value){
        mockLimit=value;
        if(mockCount>value){mockCount=value;if(notify)notify();}
    }
    void Clear(){mockCount=0;if(notify)notify();}
    int Count() const{return enabled?mockCount:0;}
    void Configure(const PasteAppearance& value){lastStyle=value;++fixture::configured;}
    bool Enabled() const{return enabled;}
    bool Enable(){++fixture::enables;return enabled=!fixture::hookFailure;}
    void Disable(){if(enabled)++fixture::disables;enabled=false;mockCount=0;}
};
class LocalSettingsFileStore final {
public:
    bool ReadBounded(const std::string& path,std::size_t limit,std::string& value)const{
        if(path!=fixture::prefs||fixture::saved.size()>limit||fixture::saved.empty())return false;
        value=fixture::saved;
        return true;
    }
    bool Write(const std::string& path,const std::string& value){
        assert(path==std::string(fixture::prefs)+".new");
        fixture::stage=value;
        return !fixture::writeFailure;
    }
    bool Rename(const std::string& from,const std::string& to){
        assert(from==std::string(fixture::prefs)+".new"&&to==fixture::prefs);
        if(fixture::renameFailure)return false;
        fixture::saved=std::exchange(fixture::stage,{});
        return true;
    }
    bool Remove(const std::string& path){
        assert(path==std::string(fixture::prefs)+".new");
        fixture::stage.clear();
        return true;
    }
};
}

namespace lume::shell::link_receive {
inline bool Valid(const std::wstring& path){
    return path==fixture::defaultFolder||path==fixture::newFolder||path==fixture::nextFolder;
}
inline std::wstring Read(const std::filesystem::path& linkDir){
    assert(linkDir==std::filesystem::current_path()/L"Link");
    return fixture::current;
}
inline std::optional<std::wstring> Pick(HWND owner,const std::wstring& initial){
    assert(!owner);
    fixture::initial=initial;
    return fixture::picker;
}
inline bool Set(const std::filesystem::path& dir,const std::wstring& path){
    assert(dir==std::filesystem::current_path()/L"Link"&&Valid(path));
    if(fixture::rejectedFolder)return false;
    ++fixture::writes;
    fixture::current=path;
    return true;
}
inline bool Open(const std::wstring& path){
    ++fixture::opens;
    fixture::opened=path;
    return Valid(path);
}
} // namespace lume::shell::link_receive

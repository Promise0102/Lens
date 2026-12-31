#pragma once

// WindSend writes a UTF-8, top-level serde_yaml mapping. Only the byte range
// of its savePath scalar is edited. No other value is sent to the UI or logged.
#include <windows.h>
#include <shlobj.h>
#include <shellapi.h>
#include <wrl/client.h>
#include <algorithm>
#include <filesystem>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <vector>

#pragma comment(lib,"advapi32.lib")
#pragma comment(lib,"shell32.lib")
#pragma comment(lib,"ole32.lib")
#pragma comment(lib,"uuid.lib")

namespace lume::shell::link_receive {
namespace detail {
using Path=std::filesystem::path;
using View=std::string_view;
constexpr DWORD MaxBytes=512*1024;
struct CloseFile {void operator()(void* p)const noexcept{if(p&&p!=INVALID_HANDLE_VALUE)CloseHandle(p);}};
using File=std::unique_ptr<void,CloseFile>;
using Pins=std::vector<File>;
inline bool Disk(const File& file){return file&&file.get()!=INVALID_HANDLE_VALUE&&GetFileType(file.get())==FILE_TYPE_DISK;}
inline std::wstring Wide(View value){
    if(value.empty()||value.size()>MaxBytes)return {};
    const int size=static_cast<int>(value.size());
    const int count=MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,value.data(),size,nullptr,0);
    if(count<=0)return {};
    std::wstring result(static_cast<std::size_t>(count),L'\0');
    if(MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,value.data(),size,result.data(),count)!=count)return {};
    return result;
}
inline std::string Utf8(const std::wstring& value){
    if(value.empty()||value.size()>32760)return {};
    const int size=static_cast<int>(value.size());
    const int count=WideCharToMultiByte(CP_UTF8,WC_ERR_INVALID_CHARS,value.data(),size,nullptr,0,nullptr,nullptr);
    if(count<=0)return {};
    std::string result(static_cast<std::size_t>(count),'\0');
    if(WideCharToMultiByte(CP_UTF8,WC_ERR_INVALID_CHARS,value.data(),size,result.data(),count,nullptr,nullptr)!=count)return {};
    return result;
}
inline bool Segment(std::wstring_view part){
    if(part.empty()||part.size()>255||part.back()==L'.'||part.back()==L' ')return false;
    for(const auto c:part){
        if(c<32||(c>=127&&c<=159)||(c>=0x2028&&c<=0x202e)||(c>=0x2066&&c<=0x2069)||
           std::wstring_view(L"<>:\"|?*").find(c)!=std::wstring_view::npos)return false;
    }
    auto base=part.substr(0,part.find(L'.'));
    while(!base.empty()&&base.back()==L' ')base.remove_suffix(1);
    if(base.empty()||base.size()>7)return true;
    std::wstring upper(base);
    for(auto& c:upper)if(c>=L'a'&&c<=L'z')c=static_cast<wchar_t>(c-32);
    if(upper==L"CON"||upper==L"PRN"||upper==L"AUX"||upper==L"NUL"||
       upper==L"CONIN$"||upper==L"CONOUT$")return false;
    return !(upper.size()==4&&(upper.substr(0,3)==L"COM"||upper.substr(0,3)==L"LPT")&&
             std::wstring_view(L"0123456789¹²³").find(upper[3])!=std::wstring_view::npos);
}
// Validate syntax before any filesystem access. UNC, device names, alternate
// streams, parent traversal and Win32-normalized dot/space aliases are rejected.
inline std::wstring Local(std::wstring path){
    if(path.size()<3||path.size()>32760||path[1]!=L':'||
       !((path[0]>=L'A'&&path[0]<=L'Z')||(path[0]>=L'a'&&path[0]<=L'z')))return {};
    std::replace(path.begin(),path.end(),L'/',L'\\');
    if(path[2]!=L'\\'||Utf8(path).empty())return {};
    if(path.size()>3&&path.back()==L'\\')path.pop_back();
    if(path.size()>3&&path.back()==L'\\')return {};
    for(std::size_t start=3;start<path.size();){
        const auto end=path.find(L'\\',start);
        if(!Segment(std::wstring_view(path).substr(start,end-start)))return {};
        if(end==path.npos)break;
        start=end+1;
    }
    return path;
}
inline std::wstring Native(const std::wstring& path){return L"\\\\?\\"+path;}
inline bool Pin(const std::wstring& path,Pins& pins,bool write){
    if(path.empty())return false;
    const auto drive=GetDriveTypeW(path.substr(0,3).c_str());
    if(drive!=DRIVE_FIXED&&drive!=DRIVE_REMOVABLE&&drive!=DRIVE_RAMDISK)return false;
    // Keep each component open without delete sharing. A junction cannot be
    // swapped into a previously verified prefix during the config transaction.
    std::size_t end=3;
    for(;;){
        const bool last=end==path.size();
        DWORD access=FILE_READ_ATTRIBUTES;
        if(last&&write)access|=FILE_ADD_FILE;
        File file(CreateFileW(Native(path.substr(0,end)).c_str(),access,FILE_SHARE_READ|FILE_SHARE_WRITE,
            nullptr,OPEN_EXISTING,FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT,nullptr));
        BY_HANDLE_FILE_INFORMATION meta{};
        if(!Disk(file)||!GetFileInformationByHandle(file.get(),&meta)||
           !(meta.dwFileAttributes&FILE_ATTRIBUTE_DIRECTORY)||(meta.dwFileAttributes&FILE_ATTRIBUTE_REPARSE_POINT))return false;
        pins.push_back(std::move(file));
        if(last)return true;
        if(pins.size()>512)return false;
        const auto next=path.find(L'\\',end+1);
        end=next==path.npos?path.size():next;
    }
}
inline std::wstring Default(const std::wstring& folder){
    const DWORD count=GetEnvironmentVariableW(L"USERPROFILE",nullptr,0);
    if(count>1&&count<32760){
        std::wstring profile(count,L'\0');
        if(GetEnvironmentVariableW(L"USERPROFILE",profile.data(),count)==count-1){
            profile.resize(count-1);
            auto desktop=Local((Path(profile)/L"Desktop").native());
            Pins pins;
            if(Pin(desktop,pins,true))return desktop;
        }
    }
    return folder;
}
inline View Trim(View s){
    const auto i=s.find_first_not_of(" \t");
    return i==s.npos?View{}:s.substr(i,s.find_last_not_of(" \t")-i+1);
}
inline bool Space(char c){return c==' '||c=='\t';}
// WindSend uses plain scalars, apostrophe-escaped single quotes and (for
// control escapes) double quotes. Quotes in an unquoted path are literal.
inline bool Scalar(View line,View& raw,std::string* decoded){
    raw={};
    if(line.empty()||line[0]=='#')return true;
    if(line[0]=='\''||line[0]=='"'){
        const char q=line[0];
        for(std::size_t i=1;i<line.size();++i){
            char c=line[i];
            if(c==q){
                if(q=='\''&&i+1<line.size()&&line[i+1]=='\''){++i;}
                else{
                    raw=line.substr(0,i+1);
                    const auto rest=line.substr(i+1),tail=Trim(rest);
                    return rest.empty()||(Space(rest[0])&&(tail.empty()||tail[0]=='#'));
                }
            }else if(c=='\\'&&q=='"'){
                if(++i>=line.size())return false;
                c=line[i];
                if(decoded&&c!='\\'&&c!='"'&&c!='/')return false;
                if(View("0abtnvfre \"\\/N_LPuxU").find(c)==View::npos)return false;
            }
            if(decoded)decoded->push_back(c);
        }
        return false;
    }
    for(std::size_t i=1;i<line.size();++i){
        if(line[i]=='#'&&Space(line[i-1])){line=line.substr(0,i);break;}
    }
    raw=Trim(line);
    if(raw.empty()||raw.find(": ")!=raw.npos||raw.find(":\t")!=raw.npos||raw.back()==':')return false;
    if(View("&*!|>%@").find(raw.front())!=View::npos)return false;
    if(raw.front()=='{'||raw.front()=='['){
        // These are the only inline collections produced in this format.
        if(raw!="[]"&&raw!="{}")return false;
    }
    if(decoded)decoded->assign(raw);
    return true;
}
struct Document {
    std::string bytes;
    std::wstring path;
    std::size_t begin=0,length=0;
    ~Document(){if(!bytes.empty())SecureZeroMemory(bytes.data(),bytes.size());}
    bool Parse(const std::wstring& folder){
        if(bytes.empty()||bytes.size()>MaxBytes||
           !MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,bytes.data(),static_cast<int>(bytes.size()),nullptr,0))return false;
        const View input(bytes);
        // YAML also recognizes non-ASCII newlines. Do not silently merge keys.
        for(auto sep:{"\xc2\x85","\xe2\x80\xa8","\xe2\x80\xa9"})if(input.find(sep)!=input.npos)return false;
        std::set<View> keys;
        bool seq=false,opened=false,closed=false;
        std::size_t start=input.substr(0,3)=="\xef\xbb\xbf"?3:0;
        while(start<input.size()){
            const auto end=input.find('\n',start);
            auto row=input.substr(start,end-start);
            start=end==input.npos?input.size():end+1;
            if(!row.empty()&&row.back()=='\r')row.remove_suffix(1);
            for(unsigned char c:row)if((c<32&&c!='\t')||c==127)return false;
            const auto line=Trim(row);
            if(line.empty()||line[0]=='#')continue;
            if(closed)return false;
            if(line=="---"){if(opened||!keys.empty())return false;opened=true;continue;}
            if(line=="..."){closed=true;continue;}
            View raw;
            if(line.substr(0,2)=="- "){
                if(!seq||!Scalar(Trim(line.substr(2)),raw,nullptr)||raw.empty())return false;
                continue;
            }
            // WindSend writes unindented ASCII keys and flat scalar arrays.
            // Reject quoted or nested mappings rather than interpreting YAML.
            const auto colon=line.find(':');
            if(row.data()!=line.data()||colon==line.npos||!colon||colon>128||
               (colon+1<line.size()&&!Space(line[colon+1])))return false;
            const auto key=Trim(line.substr(0,colon));
            if(key.empty()||key.find_first_not_of("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-")!=key.npos||
               !keys.insert(key).second)return false;
            std::string value;
            if(!Scalar(Trim(line.substr(colon+1)),raw,key=="savePath"?&value:nullptr))return false;
            seq=raw.empty()&&(key=="trustedRemoteHosts"||key=="externalIPs");
            if(key!="savePath")continue;
            if(raw.empty()||value.empty())return false;
            begin=static_cast<std::size_t>(raw.data()-input.data());length=raw.size();
            path=value=="./"||value==".\\"||value=="."?folder:Local(Wide(value));
            if(path.empty())return false;
        }
        return length!=0;
    }
};
inline bool ReadFileData(const std::wstring& source,const std::wstring& folder,File& file,Document& doc,bool& missing){
    missing=false;
    file.reset(CreateFileW(source.c_str(),GENERIC_READ,FILE_SHARE_READ|FILE_SHARE_DELETE,
                          nullptr,OPEN_EXISTING,FILE_FLAG_OPEN_REPARSE_POINT|FILE_FLAG_SEQUENTIAL_SCAN,nullptr));
    if(file.get()==INVALID_HANDLE_VALUE){missing=GetLastError()==ERROR_FILE_NOT_FOUND;return false;}
    BY_HANDLE_FILE_INFORMATION meta{};
    if(!Disk(file)||!GetFileInformationByHandle(file.get(),&meta)||
       (meta.dwFileAttributes&(FILE_ATTRIBUTE_DIRECTORY|FILE_ATTRIBUTE_REPARSE_POINT))||
       meta.nNumberOfLinks!=1||meta.nFileSizeHigh||!meta.nFileSizeLow||meta.nFileSizeLow>MaxBytes)return false;
    doc.bytes.resize(meta.nFileSizeLow);DWORD count=0;
    return ReadFile(file.get(),doc.bytes.data(),meta.nFileSizeLow,&count,nullptr)&&count==meta.nFileSizeLow&&doc.Parse(folder);
}
inline bool WritePart(HANDLE file,View s){
    if(s.empty())return true;
    DWORD n=0;
    return WriteFile(file,s.data(),static_cast<DWORD>(s.size()),&n,nullptr)&&n==s.size();
}
inline bool SameFile(HANDLE a,HANDLE b){
    BY_HANDLE_FILE_INFORMATION x{},y{};
    return GetFileInformationByHandle(a,&x)&&GetFileInformationByHandle(b,&y)&&
        x.nNumberOfLinks==1&&y.nNumberOfLinks==1&&x.dwVolumeSerialNumber==y.dwVolumeSerialNumber&&
        x.nFileIndexHigh==y.nFileIndexHigh&&x.nFileIndexLow==y.nFileIndexLow;
}
inline bool Replace(const std::wstring& source,const File& original,const Document& doc,const std::wstring& path){
    // The temporary file contains the existing pairing data. Apply the original
    // DACL at creation, not after writing, and never produce a separate backup.
    std::string quoted="'";
    for(const auto c:Utf8(path)){quoted+=c;if(c=='\'')quoted+=c;}
    quoted+='\'';
    if(doc.bytes.size()-doc.length+quoted.size()>MaxBytes)return false;
    DWORD size=0;
    GetKernelObjectSecurity(original.get(),DACL_SECURITY_INFORMATION,nullptr,0,&size);
    if(!size||size>65536)return false;
    std::vector<BYTE> descriptor(size);
    if(!GetKernelObjectSecurity(original.get(),DACL_SECURITY_INFORMATION,descriptor.data(),size,&size))return false;
    SECURITY_ATTRIBUTES sa{sizeof(sa),descriptor.data(),FALSE};
    GUID guid{};wchar_t suffix[40]{};
    if(FAILED(CoCreateGuid(&guid))||!StringFromGUID2(guid,suffix,40))return false;
    const auto temp=source+L"."+suffix+L".tmp";
    File output(CreateFileW(temp.c_str(),GENERIC_WRITE,0,&sa,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,nullptr));
    if(!Disk(output))return false;
    const View input(doc.bytes);
    const bool written=WritePart(output.get(),input.substr(0,doc.begin))&&WritePart(output.get(),quoted)&&
        WritePart(output.get(),input.substr(doc.begin+doc.length))&&FlushFileBuffers(output.get());
    output.reset();
    File current(CreateFileW(source.c_str(),GENERIC_READ,FILE_SHARE_READ|FILE_SHARE_DELETE,
                             nullptr,OPEN_EXISTING,FILE_FLAG_OPEN_REPARSE_POINT,nullptr));
    if(written&&Disk(current)&&SameFile(original.get(),current.get())&&
       ReplaceFileW(source.c_str(),temp.c_str(),nullptr,0,nullptr,nullptr))return true;
    DeleteFileW(temp.c_str());
    return false;
}
struct Apartment {
    HRESULT hr=CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED|COINIT_DISABLE_OLE1DDE);
    ~Apartment(){if(SUCCEEDED(hr))CoUninitialize();}
};
} // namespace detail

inline bool Valid(const std::wstring& path){
    try{detail::Pins pins;return detail::Pin(detail::Local(path),pins,true);}
    catch(...){return false;}
}
inline std::wstring Read(const std::filesystem::path& linkDir){
    try{
        const auto folder=detail::Local(linkDir.native());
        detail::Pins pins;if(!detail::Pin(folder,pins,false))return {};
        detail::Document doc;detail::File file;bool missing=false;
        if(!detail::ReadFileData(detail::Native(folder+L"\\config.yaml"),folder,file,doc,missing))
            return missing?detail::Default(folder):std::wstring{};
        return doc.path;
    }catch(...){return {};}
}
inline bool Set(const std::filesystem::path& linkDir,const std::wstring& path){
    try{
        const auto folder=detail::Local(linkDir.native()),dest=detail::Local(path);
        detail::Pins pins;
        if(!detail::Pin(folder,pins,true)||!detail::Pin(dest,pins,true))return false;
        const auto source=detail::Native(folder+L"\\config.yaml");
        detail::Document doc;detail::File file;bool missing=false;
        if(!detail::ReadFileData(source,folder,file,doc,missing))return false;
        return doc.path==dest||detail::Replace(source,file,doc,dest);
    }catch(...){return false;}
}
inline std::optional<std::wstring> Pick(HWND owner,const std::wstring& initial){
    try{
        using Microsoft::WRL::ComPtr;
        detail::Apartment apartment;
        ComPtr<IFileOpenDialog> picker;
        if(FAILED(CoCreateInstance(CLSID_FileOpenDialog,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&picker))))return std::wstring{};
        DWORD flags=0;
        if(FAILED(picker->GetOptions(&flags))||
           FAILED(picker->SetOptions(flags|FOS_PICKFOLDERS|FOS_FORCEFILESYSTEM|FOS_PATHMUSTEXIST|
             FOS_DONTADDTORECENT|FOS_NODEREFERENCELINKS)))return std::wstring{};
        picker->SetTitle(L"选择手机文件接收位置");
        ComPtr<IShellItem> folder;
        if(Valid(initial)&&SUCCEEDED(SHCreateItemFromParsingName(initial.c_str(),nullptr,IID_PPV_ARGS(&folder))))
            picker->SetFolder(folder.Get());
        const auto hr=picker->Show(owner);
        if(hr==HRESULT_FROM_WIN32(ERROR_CANCELLED))return std::nullopt;
        if(FAILED(hr))return std::wstring{};
        ComPtr<IShellItem> item;
        if(FAILED(picker->GetResult(&item)))return std::wstring{};
        PWSTR raw=nullptr;
        if(FAILED(item->GetDisplayName(SIGDN_FILESYSPATH,&raw))||!raw)return std::wstring{};
        std::unique_ptr<wchar_t,decltype(&CoTaskMemFree)> release(raw,&CoTaskMemFree);
        auto chosen=detail::Local(raw);
        return Valid(chosen)?chosen:std::wstring{};
    }catch(...){return std::wstring{};}
}
inline bool Open(const std::wstring& path){
    try{
        const auto folder=detail::Local(path);
        detail::Pins pins;if(!detail::Pin(folder,pins,false))return false;
        SHELLEXECUTEINFOW request{};request.cbSize=sizeof(request);
        request.fMask=SEE_MASK_FLAG_NO_UI|SEE_MASK_NOASYNC;
        request.lpVerb=L"open";request.lpFile=folder.c_str();request.nShow=SW_SHOWNORMAL;
        return ShellExecuteExW(&request)!=FALSE;
    }catch(...){return false;}
}
} // namespace lume::shell::link_receive

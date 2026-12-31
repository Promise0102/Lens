#pragma once
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <shlobj.h>
#include <cstring>
#include <filesystem>
#include <memory>
#include <string>
#pragma comment(lib, "shell32.lib")
#pragma comment(lib, "ole32.lib")

namespace lume::platform::windows {
namespace brim {
// .NET native hosting ABI (hostfxr.h and coreclr_delegates.h). Use the
// machine's x64 Desktop Runtime. Never search the working directory for DLLs.
using Entry = char* (WINAPI *)(const char*);
using Initialize = int (__cdecl *)(const wchar_t*, const void*, void**);
using GetDelegate = int (__cdecl *)(void*, int, void**);
using Close = int (__cdecl *)(void*);
using Load = int (WINAPI *)(const wchar_t*, const wchar_t*, const wchar_t*, const wchar_t*, void*, void**);
template<class T> inline T Export(HMODULE module, const char* name) {
    auto func=GetProcAddress(module,name);
    T result{};
    static_assert(sizeof(func)==sizeof(result));
    std::memcpy(&result,&func,sizeof(result));
    return result;
}
inline Entry Bind() {
    namespace fs=std::filesystem;
    wchar_t exe[32768]{};
    auto length=GetModuleFileNameW(nullptr,exe,ARRAYSIZE(exe));
    if(!length || length>=ARRAYSIZE(exe))return nullptr;
    auto folder=fs::path(exe).parent_path()/L"Brim";
    auto config=folder/L"Lens.Brim.runtimeconfig.json";
    auto assembly=folder/L"Lens.Brim.dll";
    if(!fs::is_regular_file(config)||!fs::is_regular_file(assembly))return nullptr;
    PWSTR programs=nullptr;
    if(FAILED(SHGetKnownFolderPath(FOLDERID_ProgramFilesX64,0,nullptr,&programs)))return nullptr;
    const auto runtime=fs::path(programs)/L"dotnet";
    CoTaskMemFree(programs);
    fs::path library;
    int best=-1;
    for(auto& dir:fs::directory_iterator(runtime/L"host"/L"fxr")){
        const auto version=dir.path().filename().wstring();
        int patch=0;
        if(swscanf_s(version.c_str(),L"10.0.%d",&patch)==1 && patch>best &&
           version==L"10.0."+std::to_wstring(patch) && fs::is_regular_file(dir.path()/L"hostfxr.dll")){
            best=patch;library=dir.path()/L"hostfxr.dll";
        }
    }
    if(library.empty())return nullptr;
    auto module=LoadLibraryExW(library.c_str(),nullptr,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32);
    if(!module)return nullptr;
    auto init=Export<Initialize>(module,"hostfxr_initialize_for_runtime_config");
    auto get=Export<GetDelegate>(module,"hostfxr_get_runtime_delegate");
    auto close=Export<Close>(module,"hostfxr_close");
    if(!init||!get||!close)return nullptr;
    void* context=nullptr;
    struct Parameters { size_t size; const wchar_t* host; const wchar_t* root; };
    const Parameters params{sizeof(Parameters),exe,runtime.c_str()};
    if(init(config.c_str(),&params,&context)<0||!context)return nullptr;
    void* loader=nullptr;
    const int rc=get(context,5 /* hdt_load_assembly_and_get_function_pointer */,&loader);
    close(context);
    if(rc<0||!loader)return nullptr;
    void* entry=nullptr;
    constexpr auto type=L"Lens.Brim.Entry, Lens.Brim";
    if(reinterpret_cast<Load>(loader)(assembly.c_str(),type,L"Invoke",
        reinterpret_cast<const wchar_t*>(-1),nullptr,&entry)!=0)return nullptr;
    return reinterpret_cast<Entry>(entry);
}
} // namespace brim
inline nlohmann::json InvokeBrim(const nlohmann::json& request) noexcept {
    try {
        static const auto invoke=[]() noexcept -> brim::Entry {
            try{return brim::Bind();}catch(...){return nullptr;}
        }();
        if(invoke){
            std::unique_ptr<char,decltype(&CoTaskMemFree)> result(invoke(request.dump().c_str()),&CoTaskMemFree);
            if(result){
                auto value=nlohmann::json::parse(result.get(),nullptr,false);
                if(value.is_object())return value;
            }
        }
    } catch(...) {}
    return nlohmann::json::object();
}
} // namespace lume::platform::windows

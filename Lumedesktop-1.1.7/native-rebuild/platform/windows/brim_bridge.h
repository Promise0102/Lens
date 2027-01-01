#pragma once
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <cstring>
#include <filesystem>
#include <memory>
#include <string>

namespace lume::platform::windows {
namespace brim {
using Invoke = char* (__cdecl *)(const char*,size_t);
using Release = void (__cdecl *)(char*);
template<class T> inline T Export(HMODULE module, const char* name) {
    auto func=GetProcAddress(module,name);
    T result{};
    static_assert(sizeof(func)==sizeof(result));
    std::memcpy(&result,&func,sizeof(result));
    return result;
}

struct Api { Invoke parse,invoke; Release release; };

// Bind only the co-installed Rust DLL, never a copy from the current working
// directory. Its workers and deallocator stay loaded for the process lifetime.
inline Api Bind() {
    wchar_t exe[32768]{};
    const auto length=GetModuleFileNameW(nullptr,exe,ARRAYSIZE(exe));
    if(!length || length>=ARRAYSIZE(exe))return {};
    const auto path=std::filesystem::path(exe).parent_path()/L"Brim"/L"lens_brim.dll";
    auto module=LoadLibraryExW(path.c_str(),nullptr,LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_SYSTEM32);
    if(!module)return {};
    return {Export<Invoke>(module,"lens_brim_parse"),Export<Invoke>(module,"lens_brim_invoke"),
            Export<Release>(module,"lens_brim_free")};
}
} // namespace brim

inline nlohmann::json InvokeBrim(const nlohmann::json& request) noexcept {
    try {
        static const auto api=brim::Bind();
        const bool local=request.at("op")=="parse";
        const auto invoke=local?api.parse:api.invoke;
        if(invoke&&api.release){
            // Local text is already UTF-8 and needs no request serialization.
            std::string packed;
            if(!local)packed=request.dump();
            const auto& input=local?request.at("text").get_ref<const std::string&>():packed;
            std::unique_ptr<char,brim::Release> result(invoke(input.data(),input.size()),api.release);
            if(result){
                auto value=nlohmann::json::parse(result.get(),nullptr,false);
                if(value.is_object())return value;
            }
        }
    } catch(...) {}
    return nlohmann::json::object();
}
} // namespace lume::platform::windows

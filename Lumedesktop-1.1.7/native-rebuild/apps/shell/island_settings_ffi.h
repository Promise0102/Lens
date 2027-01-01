#pragma once
#include "core/settings/file_store.h"
#include <string>
#include <string_view>

namespace lume::shell::island_settings {
struct Bytes {
    const char* data;
    std::size_t size;
    std::string_view View()const{return {data,size};}
};
struct Text {const wchar_t* data;std::size_t size;};
struct Writer {void* ctx;void (*send)(void*,Bytes) noexcept;};
inline Bytes Borrow(std::string_view value){return {value.data(),value.size()};}
inline Writer Write(std::string& output){
    return {&output,[](void* ctx,Bytes data)noexcept{*static_cast<std::string*>(ctx)=data.View();}};
}
inline bool Replace(settings::IFileStore& files,const std::string& path,const std::string& data,std::size_t limit){
    if(path.empty()||data.empty()||data.size()>limit)return false;
    const auto temporary=path+".tmp";
    if(files.Write(temporary,data)&&files.Rename(temporary,path))return true;
    files.Remove(temporary);return false;
}
}

#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>

// Mirrors rust/lens-core/src/link/ffi.rs. Strings are borrowed UTF-8 except Wide views.
// No callback may throw across Rust or retain its input.
namespace lume::shell::link {
struct Session;
struct Progress;
struct Frame;
struct Channel;
struct Wide {const wchar_t* ptr;std::size_t len;};
enum class Read:std::int32_t {End,Buffered,Notify};
struct Text {
    const char* ptr;
    std::size_t len;
    explicit Text(std::string_view value) noexcept:ptr(value.data()),len(value.size()){}
    std::string Copy()const{return len?std::string(ptr,len):std::string{};}
};
struct Output {
    void* context;
    bool (*write)(void*,Text) noexcept;
    explicit Output(std::string& dest) noexcept:context(&dest),write([](void* ctx,Text value) noexcept {
        try{*static_cast<std::string*>(ctx)=value.Copy();return true;}catch(...){return false;}
    }){}
};
struct Span {std::size_t begin,length;};
struct Address {Text ip,name;};
struct Look {int position,material,offsetX,offsetY,radius,fontSize,width,opacity,accent;};
static_assert(sizeof(Look)==36&&sizeof(Text)==2*sizeof(std::size_t));
enum class Op:std::int32_t {
    Active,HasDrop,ExitStatus,Stop,StartDrop,DropFailed,RefreshAddresses,ClearAddresses,
    Enqueue,Ordinary,Save,PasteEnabled,PasteEnable,PasteDisable,PasteClear,PasteCount,Limit,Configure,
    Scan,Watch,ProgressStop,OrdinaryDirectory,MissingConfig,OtherInstance,ValidFolder,SetFolder,
};
enum class Query:std::int32_t {Folder,Start};
enum class Dialog:std::int32_t {Rejected,Handled,Pick,Open,Apk};
enum class Reset:std::int32_t {Stop,Scan,Scanned,Failed};
enum class ResultKind:std::int32_t {Ignored,Updated,Lost,Completed};
struct Host {
    void* context;
    int (*invoke)(void*,Op,Text,int,const Look*) noexcept;
    Text (*query)(void*,Query) noexcept;
};
extern "C" {
extern const unsigned lens_link_port;
bool lens_link_local(Text,Output) noexcept;
bool lens_link_config(Text,Text,Span*,Output) noexcept;
bool lens_link_quote(Text,std::size_t,Span,Output) noexcept;
bool lens_link_local_address(std::uint8_t,std::uint8_t,bool) noexcept;
Session* lens_link_new(bool) noexcept;
void lens_link_free(Session*) noexcept;
void lens_link_shutdown(Session*,const Host*) noexcept;
void lens_link_restore(Session*,const Host*,Text) noexcept;
Dialog lens_link_receive(Session*,const Host*,Wide) noexcept;
bool lens_link_interface(Wide,bool,Output) noexcept;
bool lens_link_path(const Session*,Output) noexcept;
void lens_link_dialog(Session*,const Host*,Dialog,bool,Text) noexcept;
bool lens_link_state(const Session*,const Host*,const Progress*,const Address*,std::size_t,Output) noexcept;
Frame* lens_link_frame(Text) noexcept;
void lens_link_frame_free(Frame*) noexcept;
bool lens_link_drain(Session*,const Host*,bool,Frame*) noexcept;
bool lens_link_devices(const Session*,void*,bool(*)(void*,Text,Text,bool) noexcept) noexcept;
bool lens_link_notify(const Session*,const Host*,Text,Text) noexcept;
void lens_link_notify_failed(Session*) noexcept;
bool lens_link_send(const Session*,const Host*,Text,const void*,std::size_t,Wide(*)(const void*,std::size_t) noexcept) noexcept;
Channel* lens_link_channel_new() noexcept;
void lens_link_channel_free(Channel*) noexcept;
bool lens_link_channel_stop(Channel*) noexcept;
bool lens_link_channel_fail(Channel*) noexcept;
Frame* lens_link_channel_take(Channel*,bool*) noexcept;
bool lens_link_channel_send(Channel*,Text) noexcept;
Read lens_link_channel_read(Channel*,const unsigned char*,std::size_t) noexcept;
bool lens_link_channel_write(Channel*,void*,bool(*)(void*,Text) noexcept) noexcept;
int lens_link_percent(double,double,double) noexcept;
Progress* lens_link_progress_new() noexcept;
void lens_link_progress_free(Progress*) noexcept;
bool lens_link_progress_reset(Progress*,Reset) noexcept;
bool lens_link_progress_add(Progress*,Text,Text,int) noexcept;
std::size_t lens_link_progress_select(Progress*,Text) noexcept;
ResultKind lens_link_progress_update(Progress*,int,std::size_t*) noexcept;
}
} // namespace lume::shell::link

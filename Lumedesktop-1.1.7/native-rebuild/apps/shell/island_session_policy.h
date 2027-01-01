#pragma once
#include "core/dynamic_island/island_ffi.h"

namespace lume::shell::island_session {
using dynamic_island::ffi::Text;
using dynamic_island::ffi::View;
enum class Op : unsigned { Ignore, Invalid, Snapshot, Watch, Clipboard, Stash, Limit, Copy, Remove, Preview, Missing };
struct Command { std::uint64_t id; unsigned request; Op op; unsigned value,result; };
struct Pending { bool sameId,sameGroup,message,immediate; };
struct Queue { Pending rows[30]; unsigned count; bool message,immediate; };
struct Enqueue { std::uint64_t expiry; unsigned remove; bool accept,front; };
struct Playback { dynamic_island::Action action; bool external,available,caption,preview,command,control,shared,legacy; };
enum class Port : unsigned { Ignore,Command,Control,Request,Set,External };
struct Send { Port port; bool optimistic; };
static_assert(sizeof(Command)==24&&sizeof(Queue)==128&&sizeof(Enqueue)==16);
static_assert(sizeof(Playback)==12&&sizeof(Send)==8&&static_cast<int>(dynamic_island::Action::CycleRepeat)==4);
extern "C" {
Command lens_island_tool_command(Text,bool visible,bool enabled,std::uint64_t revision) noexcept;
Enqueue lens_island_enqueue(const Queue*,std::uint64_t now,std::uint64_t lifetime) noexcept;
unsigned lens_island_off_work(Text,unsigned current,std::uint64_t now,std::uint64_t due) noexcept;
Send lens_island_playback_port(Playback) noexcept;
}
}

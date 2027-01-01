#pragma once
#include <cstddef>
#include <cstdint>

// Mirrored in rust/lens-core/src/paste.rs. All UTF-16 views expire on return.
namespace lume::paste {
struct Selection;
enum class Effect : std::int32_t {None, Show, ShortPaste, Insert, Cancel};
struct Text {const wchar_t* data;std::size_t len;};
struct Retention {std::size_t capacity,duplicate;};
static_assert(sizeof(wchar_t)==2);
enum class SelectorKey:std::uint32_t {Escape,Control,Other,LetterV};
struct Keys {bool consume=false,escape=false;};
struct Action {Effect effect;bool consume,start;};
enum class Field:std::uint32_t {Missing,Pending,Secret,Clear};
enum class Gate:std::uint32_t {Proceed,Inspect,Placeholder,Wait,Abort};
enum class Delivery:std::uint32_t {Cancel,Native,Selected};
static_assert(sizeof(Action)==8&&sizeof(Keys)==2);
extern "C" {
Action lens_paste_key(Selection*,Keys*,SelectorKey,bool,bool,bool,bool,bool) noexcept;
Gate lens_paste_poll(std::uint64_t,Field,bool,bool,bool) noexcept;
Gate lens_paste_recheck(bool,Field,Field,std::uint64_t,bool,bool) noexcept;
Delivery lens_paste_delivery(Effect,bool,bool,bool,std::size_t,bool) noexcept;
unsigned lens_paste_retry(unsigned) noexcept;
std::size_t lens_paste_batch(Text,std::size_t*,wchar_t*) noexcept;
extern const int lens_paste_default_limit,lens_paste_min_limit,lens_paste_max_limit;
extern const std::size_t lens_paste_text_limit;
extern const std::uint64_t lens_paste_hold_ms;
int lens_paste_clamp_limit(int) noexcept;
Retention lens_paste_retention(Text,int,const void*,std::size_t,Text(*)(const void*,std::size_t)) noexcept;
void lens_paste_begin(Selection*,std::uint64_t,std::size_t,bool) noexcept;
void lens_paste_refresh(Selection*,std::size_t,bool) noexcept;
Effect lens_paste_cancel(Selection*) noexcept;
Effect lens_paste_tick(Selection*,std::uint64_t,bool) noexcept;
Effect lens_paste_press_v(Selection*,bool) noexcept;
Effect lens_paste_wheel(Selection*,int,bool) noexcept;
Effect lens_paste_release_v(Selection*,bool) noexcept;
Effect lens_paste_release_ctrl(Selection*) noexcept;
}
}

#pragma once
#include "platform/windows/dynamic_island/island_media_paint.h"
namespace lume::platform::windows::island_dispatch {
struct Click {
    island_paint::Tabs tabs;
    island_paint::Controls controls;
    unsigned actions,clips,files,reminders;
    bool link,copy,focused,leftFiles,rightFiles,message,transient,activate,update,resume;
};
enum class Op : unsigned {
    Ignore,Link,ShowClipboard,Page,ResetHistory,History,Refresh,Interval,Source,Focus,
    ClearClips,ClearFiles,CopyFiles,RemoveFile,OpenFile,RemoveClip,CopyClip,Widget,
    Calendar,NewTodo,EditTodo,ToggleTodo,FileMenu,Toggle,Activate,Detail,Reminders,Exit,
    ClearReminders,OpenTask,ToggleTask,Session,Face,Font,CloseMenu
};
struct Command {Op op;unsigned index;};
enum class Gesture : unsigned { Hover,Size,Scrub,Begin,BeginOutside,Cancel,Drag,Outside,CancelPress };
struct Move {
    int pressed,dx,dy,thresholdX,thresholdY;
    bool capture,down,sizing,dragging,files,outside;
};
static_assert(sizeof(Click)==60&&sizeof(Command)==8&&sizeof(Move)==28);
static_assert(static_cast<unsigned>(dynamic_island::Action::NotificationSettings)==18);
extern "C" {
Command lens_island_click(const Click*,int) noexcept;
Command lens_island_menu(unsigned,bool) noexcept;
bool lens_island_hand(const Click*,int) noexcept;
Gesture lens_island_move(Move) noexcept;
}
}

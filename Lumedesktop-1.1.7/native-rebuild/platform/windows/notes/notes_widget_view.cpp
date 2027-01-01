#include "platform/windows/notes/notes_widget_view.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include <utility>

namespace lume::platform::windows {
namespace {
using namespace widget_paint;
struct Foreground {
    WidgetCanvas* ctx;
    decltype(Canvas::measure) measure;
    decltype(Canvas::label) label;
};
Foreground SurfacePort(WidgetCanvas& canvas) {
    const auto paint = Port(canvas);
    return {paint.ctx, paint.measure, paint.label};
}
using Lines = std::vector<std::wstring>;
extern "C" {
void lens_notes_wrap(const Foreground*, Wide, float, float, std::size_t, Lines*, void (*)(Lines*, Wide));
void lens_notes_draw(const Foreground*, float, float, Wide, Wide, Wide, bool);
}
} // namespace

void NotesWidgetView::Set(std::wstring title, std::wstring body, std::wstring date, bool any) {
    title_ = std::move(title);
    body_ = std::move(body);
    date_ = std::move(date);
    any_ = any;
}
std::vector<std::wstring> NotesWidgetView::Wrap(WidgetCanvas& canvas, const std::wstring& text, float width,
                                               float size, std::size_t maxLines) {
    Lines lines;
    const auto port = SurfacePort(canvas);
    lens_notes_wrap(&port, Borrow(text), width, size, maxLines, &lines, [](Lines* out, Wide value) noexcept {
        try { out->push_back(value.Copy()); } catch (...) {}
    });
    return lines;
}
void NotesWidgetView::Draw(WidgetCanvas& canvas, float width, float height) {
    const auto port = SurfacePort(canvas);
    lens_notes_draw(&port, width, height, Borrow(title_), Borrow(body_), Borrow(date_), any_);
}
} // namespace lume::platform::windows

#include "core/ui/page_lifecycle_protocol.h"
#include "core/ui/page_wire.h"

namespace lume::ui {
static_assert(sizeof(LifecyclePageCommand) == 12);
extern "C" bool lens_page_lifecycle(wire::Input, LifecyclePageCommand*) noexcept;

std::optional<LifecyclePageCommand> ParseLifecyclePageJson(const wchar_t* text) noexcept {
    return text ? ParseLifecyclePageJson(std::wstring_view(text)) : std::nullopt;
}

std::optional<LifecyclePageCommand> ParseLifecyclePageJson(std::wstring_view input) noexcept {
    LifecyclePageCommand value;
    if (!lens_page_lifecycle(input, &value)) return {};
    return value;
}
} // namespace lume::ui

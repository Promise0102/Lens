#include "core/ui/account_page_protocol.h"
#include "core/ui/page_wire.h"

namespace lume::ui {
namespace {
struct Account {
    AccountAction action;
    wire::Text<128> value;
};
extern "C" bool lens_page_account(wire::Input, Account*) noexcept;
}
std::optional<AccountPageCommand> ParseAccountPageJson(std::wstring_view input) noexcept {
    Account result;
    if (!lens_page_account(input, &result)) return {};
    try { return AccountPageCommand{result.action, result.value.str()}; }
    catch (...) { return {}; }
}
} // namespace lume::ui

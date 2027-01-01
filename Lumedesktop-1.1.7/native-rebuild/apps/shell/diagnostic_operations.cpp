#include "apps/shell/diagnostic_operations.h"
#include "core/diagnostics/diagnostic_wire.h"

namespace lume::shell {
namespace {
using diagnostics::wire::Text;
using diagnostics::wire::Copy;
using ui::PageCommand;
static_assert(int(PageCommand::ClockEnable) == 11 && int(PageCommand::CalendarTextColor) == 37 &&
              int(PageCommand::TaskbarReset) == 253 && int(PageCommand::RadialShortcutLast) == 11321 &&
              int(PageCommand::DockLaunchpadIconScaleLast) == 16069 &&
              int(PageCommand::DockAnimationDurationLast) == 30711 &&
              int(PageCommand::MomentsInstanceLast) == 5897952,
              "Update the diagnostic PageCommand allowlist in lens-core");
extern "C" {
void lens_diagnostic_module(int, void*, decltype(&Copy)) noexcept;
void lens_diagnostic_module_for_message(Text, void*, decltype(&Copy)) noexcept;
void lens_diagnostic_latest(Text, void*, decltype(&Copy)) noexcept;
}
}  // namespace

std::optional<std::string> DiagnosticModule(ui::PageCommand command) {
    std::string module;
    lens_diagnostic_module(static_cast<int>(command), &module, Copy);
    if (module.empty()) return {};
    return module;
}

std::string DiagnosticModuleForMessage(const nlohmann::json& message) {
    std::string module;
    lens_diagnostic_module_for_message(message.dump(), &module, Copy);
    return module;
}

std::string LatestEventIdentity(const nlohmann::json& state) {
    std::string identity;
    lens_diagnostic_latest(state.dump(), &identity, Copy);
    return identity;
}

void DiagnosticOperations::Begin(ui::PageCommand command, const std::function<std::uint64_t()>& taskbarRevision) {
    if (!diagnostics::FeatureEnabled) return;
    const auto module = DiagnosticModule(command);
    if (!module) return;
    std::lock_guard<std::mutex> lock(mutex_);
    collector_.BeginConfiguration(*module, *module == "taskbar" ? taskbarRevision() : 0);
}

void DiagnosticOperations::Record(std::string_view bytes) {
    if (!diagnostics::FeatureEnabled) return;
    std::lock_guard<std::mutex> lock(mutex_);
    collector_.Observe(bytes, true);
}

void DiagnosticOperations::Clear() {
    std::lock_guard<std::mutex> lock(mutex_);
    collector_.Clear();
}
}  // namespace lume::shell

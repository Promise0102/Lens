#include "core/taskbar/taskbar_journal.h"
#include "core/widget/widget_bridge.h"

namespace lume::taskbar {
namespace wire=widget::bridge;
static_assert(int(Error::FrameworkInstall)==22 && int(Error::CoreAttachTimeout)==25 &&
              int(Error::CoreEffectUnconfirmed)==26 && int(Error::CoreFailure)==27);
extern "C" {
const char* lens_taskbar_error(Error);
const char* lens_taskbar_mode(Mode);
bool lens_taskbar_encode(const JournalData*,wire::Sink);
bool lens_taskbar_decode(wire::Str,JournalData*);
LoadState lens_taskbar_load(const wire::Files*,wire::Str,JournalData*);
bool lens_taskbar_save(const wire::Files*,wire::Str,const JournalData*);
}

const char* ErrorName(Error error) {return lens_taskbar_error(error);}
const char* ModeName(Mode mode) {return lens_taskbar_mode(mode);}
bool Encode(const Record& record,std::string& out){
    JournalData journal{};
    return journal.Copy(record)&&lens_taskbar_encode(&journal,wire::To(out));
}
bool Decode(std::string_view text,Record& out){
    JournalData journal{};
    if(!lens_taskbar_decode(wire::Text(text),&journal))return false;
    out=journal.Export();
    return true;
}
LoadedRecord RecordStore::Load(const std::string& path)const{
    LoadedRecord result;
    const auto files=wire::Port(files_);
    JournalData journal{};
    result.state=lens_taskbar_load(&files,wire::Text(path),&journal);
    if(result.state==LoadState::Loaded)result.record=journal.Export();
    return result;
}
bool RecordStore::Save(const std::string& path,const Record& value){
    const auto files=wire::Port(files_);
    JournalData journal{};
    return journal.Copy(value)&&lens_taskbar_save(&files,wire::Text(path),&journal);
}
} // namespace lume::taskbar

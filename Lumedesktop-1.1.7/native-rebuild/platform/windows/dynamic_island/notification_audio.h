#pragma once
namespace lume::platform::windows {
struct ReminderOutput;
struct VoiceHooks {
    void* source;
    void (*play)(void*,bool) noexcept;
    float (*level)(void*) noexcept;
    bool (*position)(void*,unsigned*) noexcept;
};
extern "C" {
ReminderOutput* lens_voice_new(VoiceHooks);
void lens_voice_free(ReminderOutput*);
unsigned lens_voice_present(const ReminderOutput*,bool);
float lens_voice_level(const ReminderOutput*);
bool lens_voice_playing(const ReminderOutput*);
unsigned lens_voice_position(const ReminderOutput*);
}
}

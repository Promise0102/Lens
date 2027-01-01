#pragma once
#include <stdint.h>

// Private render-thread state. material_motion.rs advances the springs.
namespace lume_glass {
struct InteractionInput { uint32_t pressed, reducedMotion; float x, y; };
struct Spring { float value, velocity; };
struct GlassInteraction {
  Spring pressure{}, x{}, y{}, motionX{}, motionY{};
  Spring lightX{-.62f, 0}, lightY{-.85f, 0};
  float light = 0;
};
} // namespace lume_glass

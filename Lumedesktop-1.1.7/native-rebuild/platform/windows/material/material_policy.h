#pragma once
#include "material_api.h"
#include "glass-interaction.h"

// Private x64 ABI between material_engine.cpp and material_policy.rs.
// No handles, allocations or references outlive a call. All flags are uint32_t.
namespace lume_glass {
struct Pixels { int x, y, width, height; };
struct Box { float x, y, width, height; };
struct Placement { Pixels lens, stage; Box precise; };
struct Timeline { const LumeMaterialKeyframe* frames; size_t count; };
struct Sample { LumeMaterialKeyframe frame; float island; uint32_t active; };
struct Motion { float pressure, speed; uint32_t dirty; };
struct Style { uint32_t studio, frost, panel, wide; };

struct Canvas {
  Pixels lens, stage;
  RECT dock, desktop, monitor;
  int extent;
  POINT origin;
  uint32_t dpi;
  Box precise;
};
struct Tracking { RECT region; uint32_t moved, fixed; };
struct Region { RECT target, outer, hole; uint32_t publish, annular; };
struct Layout {
  Pixels lens, stage;
  RECT desktop, canvas, region;
  SIZE buffer;
  int extent;
  uint32_t dock, fixed, moving;
};
struct Render { SIZE size; POINT origin, visual; };
struct Scene { RECT region; int scale; };
struct Texture { SIZE size; RECT scissor; };
struct Content { Box viewport; float alpha; uint32_t visible; };
struct Draw {
  Box lens;
  Pixels surface;
  RECT output, samples;
  int extent;
  uint32_t dpi, profile, readability, light;
  float corner, inner, island;
  Style style;
  float tint, blur, brightness;
};
// First nine float4 rows of the existing HLSL cbuffer.
struct Uniforms {
  float surface[4], output[4], lens[4], effect[4], samples[4];
  float interaction[4], motion[4], readability[4], optical[4];
};
struct DrawPlan { Uniforms uniforms; RECT scissor; uint32_t visible, studio, contour; };

static_assert(sizeof(LumeMaterialKeyframe) == 208 && offsetof(LumeMaterialKeyframe, panels) == 44);
static_assert(sizeof(GlassInteraction) == 60 && sizeof(Sample) == 216);
static_assert(sizeof(Canvas) == 112 && sizeof(Layout) == 104);
static_assert(sizeof(Draw) == 124 && sizeof(DrawPlan) == 172);

// Pure Rust scene policy. Keep the per-worker state off the shared device.
struct Presentation {
  uint64_t monitor, generation, nextCheck, dockRetry;
  uint32_t output, timeouts;
};
enum class Probe : uint32_t { None, Check, Bind };
struct Demand {
  uint32_t frames, replacing, presentable, moving, changed, dirty, revision, rendered, events;
};
struct FrameWait { uint32_t delay, releaseStandby, waitForScene; };
enum class Slot : uint32_t { Render, End, Again, ReplacementTimeout, Recover, Failed };
struct LayerInput {
  uint32_t enabled, width, height, revision, view, textureWidth, textureHeight, uploaded;
};
enum class LayerStep : uint32_t { Empty, Drop, Reuse, Upload, Allocate };
enum class Shader : uint32_t { Liquid, Frost, Studio };
struct Composite { Shader shader; uint32_t publish; RECT bounds, scissor; POINT sample; };
struct Commit { uint32_t submit, opacityEffect; };
enum class Surface : uint32_t { Keep, Show, Hide };
enum class Restart : uint32_t { Reopen, Retire, Permission, Retry };
struct Recovery { Restart mode; uint32_t delay, interval; };
enum class Lease : uint32_t { Keep, Retire, Idle };
static_assert(sizeof(Presentation)==40 && sizeof(Composite)==48 && sizeof(LayerInput)==32 && sizeof(Demand)==36);
static_assert(sizeof(FrameWait)==12 && sizeof(Commit)==8 && sizeof(Recovery)==12);

struct Coverage { RECT interior; uint32_t visible, needed, subtract; };
struct Pieces { RECT rects[4]; uint32_t count; };
struct Counts { uint32_t sources, ready, icons, readyIcons, waiting; };
enum class SceneStep : uint32_t { Defer, Reuse, Redraw };
struct Backdrop { int width, height; uint32_t allocate; };
struct CapturePlan { uint32_t resize, direct, allocateCopy; };
static_assert(sizeof(Coverage)==28 && sizeof(Pieces)==68 && sizeof(Counts)==20);
static_assert(sizeof(Backdrop)==12 && sizeof(CapturePlan)==12);

// Offsets also asserted by the Rust V1..V9 parser. Legacy callers supply
// only their own prefix, which can end exactly on a page boundary.
static_assert(LumeMaterialParametersV1Size==208 && LumeMaterialParametersV2Size==216 &&
    LumeMaterialParametersV3Size==224 && LumeMaterialParametersV4Size==232 &&
    LumeMaterialParametersV5Size==240 && LumeMaterialParametersV6Size==248 &&
    LumeMaterialParametersV7Size==336 && LumeMaterialParametersV8Size==352 &&
    sizeof(LumeMaterialParameters)==360 && offsetof(LumeMaterialParameters,contentPixels)==288 &&
    offsetof(LumeMaterialParameters,timeline)==312);
struct Previous { int64_t start; size_t count; uint32_t generation, width, height; };
struct Changes { uint32_t copyPixels, replaceFrames, anchored; };
static_assert(sizeof(Previous)==32 && sizeof(Changes)==12);

struct StudioShape {
  float horizontal[4], vertical[4], info[4], points[128][4];
};
struct ShapeCache { StudioShape shape; float key[4]; };
struct StudioConstants { StudioShape shape; float controls[8][4]; };
static_assert(sizeof(ShapeCache)==2112 && sizeof(StudioConstants)==2224);
static_assert(sizeof(LumeStudioSettings)==132 && offsetof(LumeStudioSettings,blurEdge)==40 &&
              offsetof(LumeStudioSettings,frostBrightness)==128);

extern "C" {
LumeStudioSettings glass_sanitize(LumeStudioSettings);
float glass_shadow(const LumeStudioSettings*);
void glass_studio(ShapeCache*, const DrawPlan*, float radiusDip, const LumeStudioSettings*,
                  uint32_t dock, uint32_t wide, StudioConstants*);
uint32_t glass_parameters(const LumeMaterialParameters* input, LumeMaterialParameters* output);
Changes glass_changes(const LumeMaterialParameters*, Previous);
void glass_prepare_frames(LumeMaterialKeyframe*, size_t count);
Coverage glass_coverage(RECT lens, RECT bounds, uint32_t native, uint32_t owner, uint32_t layered,
                        const RECT* uncovered, size_t count);
Pieces glass_subtract(RECT source, RECT cut);
void glass_feed(Counts*, uint32_t needed, uint32_t icons, uint32_t view, uint32_t liveCapture, uint64_t ageMs);
SceneStep glass_scene_step(const Counts*, uint32_t changed, uint32_t frames, uint32_t previousFrames, uint32_t previousReady);
Backdrop glass_backdrop(int width, int height, int scale, int priorWidth, int priorHeight, uint32_t cached);
CapturePlan glass_capture_plan(int width, int height, int oldWidth, int oldHeight, uint32_t shaderResource,
                               uint32_t textureWidth, uint32_t textureHeight, uint32_t previousWidth, uint32_t previousHeight);
uint64_t glass_capture_retry(uint64_t now);
uint32_t glass_capture_reopen(uint64_t now, uint64_t retry, uint32_t failed, uint32_t alone);
Probe glass_probe(const Presentation*, uint64_t monitor, uint64_t generation, uint64_t now);
double glass_timing(Presentation*, uint64_t monitor, uint64_t generation, uint64_t now,
                    uint32_t available, uint32_t hertz, double previous);
uint32_t glass_retry_submit(Presentation*, uint64_t now, int32_t error, uint32_t dock, uint32_t ready, uint32_t stopped);
FrameWait glass_demand(Demand);
Slot glass_slot(Presentation*, uint32_t wait, uint32_t owner, uint32_t active, uint32_t wasVisible, uint32_t replacing);
LayerStep glass_layer(LayerInput);
Composite glass_composite(Style, Pixels surface, Pixels lens, uint32_t replacing);
Commit glass_commit(POINT origin, POINT old, float opacity, float prior, uint32_t frames, uint32_t replacing);
Surface glass_surface(uint32_t stop, uint32_t ready, uint32_t visible, uint32_t iconic, uint32_t suppressed, uint32_t shown);
Recovery glass_recovery(int32_t error, uint32_t persistent, uint32_t compatibility, uint32_t failed);
Lease glass_lease(uint64_t now, uint64_t last, uint64_t retry, uint32_t failed, uint32_t alone, uint32_t valid);
size_t glass_lease_excess(size_t count);
Style glass_style(uint32_t material, float inner);
int glass_extent(float reach, uint32_t dpi);
Placement glass_place(RECT client, POINT origin, uint32_t dpi, int inset, const Box* lens,
                      uint32_t anchored, POINT anchor, RECT stage);
RECT glass_anchor(Timeline frames, POINT origin, uint32_t dpi);
Sample glass_sample(Timeline frames, const float* islands, int64_t now, int64_t vblank,
                    int64_t frequency, int64_t start, float step, double refresh);
Motion glass_interact(GlassInteraction* state, InteractionInput input, uint32_t frost,
                      float seconds, int dx, int dy, uint32_t dpi);
RECT glass_dock(RECT icons, Pixels lens, uint32_t vertical);
RECT glass_canvas(const Canvas* canvas, Timeline frames, const Box* content, const RECT* existing);
Tracking glass_track(Pixels lens, RECT desktop, int extent, RECT previous, int stageWidth,
                     float inner, uint32_t moved, uint32_t dock);
Region glass_region(RECT local, RECT published, uint32_t replacing, uint32_t changed,
                    uint32_t presented, uint32_t settled, uint32_t dock, uint32_t vertical,
                    float inner, uint32_t dpi, Pixels lens);
SIZE glass_buffers(Pixels lens, RECT canvas, int extent, uint32_t dock, uint32_t fixed);
Render glass_render(const Layout* layout);
Scene glass_scene(Pixels lens, uint32_t dpi, int extent, uint32_t wide, uint32_t profile,
                  const RECT* anchor, const Pixels* client);
Texture glass_texture(RECT lens);
RECT glass_presentation(Pixels texture, RECT lens, RECT previous, uint32_t pending);
Box glass_viewport(RECT bounds, POINT origin);
Content glass_content(Box lens, Box content, uint32_t dpi, POINT render, float opacity, float net);
DrawPlan glass_draw(const Draw* draw, const GlassInteraction* state, const LumeMaterialPanel* disc);
}
} // namespace lume_glass

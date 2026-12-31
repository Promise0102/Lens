#pragma once
#include "platform/windows/widget_ui/widget_canvas.h"
#include <algorithm>
#include <array>
#include <cmath>

namespace lume::platform::windows {
inline constexpr std::uint32_t NoCoverAccent=0xd8d8d8;
// Vote by visible area, once for each new decoded PBGRA cover. Neutral pixels
// are a real candidate: a small colourful logo should not recolour a B&W album.
inline std::uint32_t AlbumAccent(const std::shared_ptr<const WidgetBitmap>& cover){
    if(!cover||!cover->width||!cover->height||
       cover->width>cover->pixels.size()/cover->height)return NoCoverAccent;
    struct Bin {
        double weight=0,r=0,g=0,b=0;
        void Add(const Bin& other,double factor){
            weight+=other.weight*factor;
            r+=other.r*factor;g+=other.g*factor;b+=other.b*factor;
        }
    };
    constexpr unsigned bins=24;
    std::array<Bin,bins> votes{};
    Bin neutral{};
    const unsigned w=cover->width,h=cover->height;
    const unsigned cols=std::min(w,48u),rows=std::min(h,48u);
    for(unsigned j=0;j<rows;++j)for(unsigned i=0;i<cols;++i){
        const auto x=(static_cast<std::size_t>(2*i+1)*w)/(2*cols);
        const auto y=(static_cast<std::size_t>(2*j+1)*h)/(2*rows);
        const auto pixel=cover->pixels[y*w+x];
        const unsigned a=pixel>>24;
        if(a<96)continue;
        const auto component=[&](unsigned shift){
            return static_cast<double>(std::min((pixel>>shift)&255u,a))/a;
        };
        const double r=component(16),g=component(8),b=component(0);
        const double high=std::max({r,g,b}),low=std::min({r,g,b}),chroma=high-low;
        const bool rim=i<cols/12||i>=cols-cols/12||j<rows/12||j>=rows-rows/12;
        const double area=(rim?.55:1.)*(a/255.);
        const Bin sample{area,area*r,area*g,area*b};
        // Near-neutral compression noise is not a reliable hue. Smooth the
        // threshold so a small change in artwork quality cannot tint the text.
        const double strength=std::clamp((chroma-.035)/.055,0.,1.);
        neutral.Add(sample,1.-strength);
        if(strength<=0)continue;
        double hue=high==r?(g-b)/chroma:high==g?2+(b-r)/chroma:4+(r-g)/chroma;
        if(hue<0)hue+=6;
        const auto index=static_cast<unsigned>(hue*(bins/6.)+.5)%bins;
        votes[index].Add(sample,strength);
    }
    Bin best{};
    for(unsigned i=0;i<bins;++i){
        if(votes[i].weight<=0)continue;
        Bin candidate=votes[i];
        candidate.Add(votes[(i+bins-1)%bins],.85);
        candidate.Add(votes[(i+1)%bins],.85);
        if(candidate.weight>best.weight)best=candidate;
    }
    if(neutral.weight>=best.weight){
        if(!neutral.weight)return NoCoverAccent;
        // A dark photographic cover yields silver ink, a bright one white.
        const double luminance=(.2126*neutral.r+.7152*neutral.g+.0722*neutral.b)/neutral.weight;
        const auto grey=static_cast<unsigned>(std::lround(205+50*std::clamp(luminance,0.,1.)));
        return grey*0x010101u;
    }
    const double r=best.r/best.weight,g=best.g/best.weight,b=best.b/best.weight;
    const double high=std::max({r,g,b}),low=std::min({r,g,b}),chroma=high-low;
    if(chroma<=0)return NoCoverAccent;
    // Raise brightness for legibility without forcing pale and muted covers
    // into the same highly saturated colour. Apply one affine map to all RGB.
    const double peak=std::clamp(.88+.14*high,.92,1.);
    const double range=std::min(peak-.47,chroma*std::min(1.65,peak/high));
    const auto channel=[&](double value){
        return static_cast<unsigned>(std::lround(255*(peak-(high-value)*range/chroma)));
    };
    return (channel(r)<<16)|(channel(g)<<8)|channel(b);
}
} // namespace lume::platform::windows

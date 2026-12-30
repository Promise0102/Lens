#pragma once
#include "platform/windows/widget_ui/widget_canvas.h"
#include <algorithm>
#include <array>
#include <cmath>

namespace lume::platform::windows {
// Sample the premultiplied BGRA bitmap once per decoded cover. A hue vote
// keeps complementary parts of the image from averaging into dirty grey.
inline std::uint32_t AlbumAccent(const std::shared_ptr<const WidgetBitmap>& cover){
    constexpr std::uint32_t fallback=0xb8b1ff;
    if(!cover||!cover->width||!cover->height||
       cover->width>cover->pixels.size()/cover->height)return fallback;
    struct Bin { double weight=0,r=0,g=0,b=0; };
    constexpr int bins=24;
    std::array<Bin,bins> votes{};
    const auto w=cover->width,h=cover->height;
    const auto cols=std::min(w,40u),rows=std::min(h,40u);
    for(unsigned j=0;j<rows;++j)for(unsigned i=0;i<cols;++i){
        const auto x=(static_cast<std::size_t>(2*i+1)*w)/(2*cols);
        const auto y=(static_cast<std::size_t>(2*j+1)*h)/(2*rows);
        const auto pixel=cover->pixels[y*w+x];
        const auto a=pixel>>24;
        if(a<96)continue;
        const auto component=[&](unsigned shift){
            return static_cast<double>(std::min((pixel>>shift)&255u,a))/a;
        };
        const double r=component(16),g=component(8),b=component(0);
        const double high=std::max({r,g,b}),low=std::min({r,g,b}),chroma=high-low;
        if(high<.13||low>.90||chroma<.065)continue;
        double hue=high==r?(g-b)/chroma:high==g?2+(b-r)/chroma:4+(r-g)/chroma;
        if(hue<0)hue+=6;
        const auto index=static_cast<unsigned>(hue*(bins/6.)+.5)%bins;
        const bool rim=i<cols/10||i>=cols-cols/10||j<rows/10||j>=rows-rows/10;
        const double light=(high+low)*.5;
        const double vivid=chroma/std::max(.12,1-std::abs(2*light-1));
        const double weight=(rim?.23:1.)*(a/255.)*std::sqrt(chroma)*(.4+.6*vivid)*
            std::min({1.,high*3.,(1.-low)*4.});
        auto& bucket=votes[index];
        bucket.weight+=weight;
        bucket.r+=weight*r;bucket.g+=weight*g;bucket.b+=weight*b;
    }
    Bin dominant{};
    for(int i=0;i<bins;++i){
        if(!votes[i].weight)continue;
        auto c=votes[i];
        for(int d:{-1,1}){
            const auto& n=votes[(i+bins+d)%bins];
            c.weight+=n.weight*.65;c.r+=n.r*.65;c.g+=n.g*.65;c.b+=n.b*.65;
        }
        if(c.weight>dominant.weight)dominant=c;
    }
    if(dominant.weight<.002*cols*rows)return fallback;
    const double r=dominant.r/dominant.weight,g=dominant.g/dominant.weight,b=dominant.b/dominant.weight;
    const double high=std::max({r,g,b}),low=std::min({r,g,b}),chroma=high-low;
    if(chroma<.045)return fallback;
    // Raise the darkest channel instead of clipping the brightest one. This
    // preserves the original hue and gives dark blue/purple readable contrast.
    const double peak=std::clamp(.88+.14*high,.92,1.);
    const double floor=std::clamp(.74-.45*chroma,.47,.69);
    const auto channel=[&](double value){
        return static_cast<std::uint32_t>(std::lround(255*(floor+(value-low)/chroma*(peak-floor))));
    };
    return (channel(r)<<16)|(channel(g)<<8)|channel(b);
}
} // namespace lume::platform::windows

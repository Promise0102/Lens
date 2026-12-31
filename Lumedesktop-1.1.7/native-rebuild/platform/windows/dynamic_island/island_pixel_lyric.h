#pragma once
#include "platform/windows/dynamic_island/island_clock_card.h"

namespace lume::platform::windows {
// One strip per colour for the current compact cue. The moving highlight
// clips the same raster, so neither glyphs nor word edges shift mid-line.
struct IslandPixelLyric {
    static constexpr unsigned Ink=0xf1f2ff, Sung=0xb8fff0;
    std::shared_ptr<WidgetBitmap> ink,sung;
    std::vector<float> edges;
    float width=0,height=0;
    unsigned dpi=0;

    void Prepare(const std::wstring& text,float size,unsigned targetDpi){
        *this={};
        dpi=targetDpi;
        if(text.empty()||text.size()>512||!dpi)return;
        // The clock supplies numbers only. Use the Windows bitmap strikes
        // for letters and CJK, retaining DirectWrite for unsupported scripts.
        constexpr int rows=12;
        struct Raster {
            HDC dc=CreateCompatibleDC(nullptr);
            HFONT font=CreateFontW(-rows,0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,NONANTIALIASED_QUALITY,DEFAULT_PITCH,L"SimSun");
            HBITMAP bitmap=nullptr;
            ~Raster(){if(dc)DeleteDC(dc);if(font)DeleteObject(font);if(bitmap)DeleteObject(bitmap);}
        } mask;
        if(!mask.dc||!mask.font||!SelectObject(mask.dc,mask.font))return;
        const auto n=static_cast<int>(text.size());
        std::vector<WORD> glyphs(n);
        if(GetGlyphIndicesW(mask.dc,text.data(),n,glyphs.data(),GGI_MARK_NONEXISTING_GLYPHS)==GDI_ERROR||
            std::find(glyphs.begin(),glyphs.end(),0xffff)!=glyphs.end())return;
        std::vector<int> stops(n);
        SIZE extent{};
        if(!GetTextExtentExPointW(mask.dc,text.data(),n,0,nullptr,stops.data(),&extent)||extent.cx<1||
           stops.front()<0||stops.back()!=extent.cx||!std::is_sorted(stops.begin(),stops.end()))return;
        const float pitch=size/10.f;
        edges.reserve(n+1);edges.push_back(0);
        for(int i=0;i<n;++i){
            const int advance=text[i]==L':'?3:text[i]>=L'0'&&text[i]<=L'9'?7:stops[i]-(i?stops[i-1]:0);
            edges.push_back(edges.back()+advance*pitch);
        }
        width=edges.back();height=rows*pitch;
        WidgetCanvas strip;
        if(!strip.Begin(width,height,dpi))return;
        BITMAPINFO info{};
        info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth=extent.cx;info.bmiHeader.biHeight=-rows;
        info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;
        void* data=nullptr;
        mask.bitmap=CreateDIBSection(mask.dc,&info,DIB_RGB_COLORS,&data,nullptr,0);
        if(!mask.bitmap||!data||!SelectObject(mask.dc,mask.bitmap))return;
        SetTextColor(mask.dc,RGB(255,255,255));SetBkColor(mask.dc,0);
        if(!TextOutW(mask.dc,0,0,text.data(),n))return;
        GdiFlush();
        const auto bits=static_cast<const unsigned*>(data);
        const float cell=pitch*IslandPixelFill;
        for(int i=0;i<n;++i){
            if(text[i]==L':'||(text[i]>=L'0'&&text[i]<=L'9')){
                DrawIslandPixelNumber(strip,text[i],edges[i],pitch,pitch,0xffffff,1);
                continue;
            }
            const int begin=i?stops[i-1]:0;
            for(int y=0;y<rows;++y)for(int x=0;x<stops[i]-begin;++x){
                if(bits[y*extent.cx+begin+x]&0xff)strip.Rounded({edges[i]+x*pitch,y*pitch,cell,cell},0,0xffffff);
            }
        }
        auto line=std::make_shared<WidgetBitmap>();
        if(!strip.Finish(*line))return;
        ink=std::move(line);sung=std::make_shared<WidgetBitmap>(*ink);
        for(auto pair:{std::make_pair(ink.get(),Ink),std::make_pair(sung.get(),Sung)}){
            const auto color=pair.second;
            for(auto& pixel:pair.first->pixels){
                const auto a=pixel>>24;
                const auto channel=[&](unsigned shift){return ((color>>shift&255)*a/255)<<shift;};
                pixel=(a<<24)|channel(16)|channel(8)|channel(0);
            }
        }
    }
    bool Draw(WidgetCanvas& canvas,WidgetRect area,unsigned color,float alpha)const{
        const float scale=dpi/96.f;
        const auto snap=[&](float v){return std::round(v*scale)/scale;};
        return canvas.ImageFrame(color==Sung?sung:ink,
            {snap(area.x),snap(area.y+(area.height-height)/2),ink->width/scale,ink->height/scale},alpha);
    }
};
}

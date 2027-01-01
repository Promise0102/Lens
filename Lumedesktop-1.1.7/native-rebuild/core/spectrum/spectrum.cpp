#include "core/spectrum/spectrum.h"
#include "core/widget/widget_bridge.h"
namespace lume::spectrum {
using namespace widget::bridge;
static_assert(sizeof(Preferences)==84 && sizeof(BarStyle)==16 && FrameSize==8192);
struct Samples{const float* data;std::size_t n;};
static Samples Borrow(const std::vector<float>& v){return {v.data(),v.size()};}
extern "C" {
bool lens_spectrum_decode(Str,Preferences*);
bool lens_spectrum_encode(const Preferences*,Sink);
widget::LoadState lens_spectrum_load(const Files*,Str,Preferences*);
bool lens_spectrum_save(const Files*,Str,const Preferences*);
std::size_t lens_spectrum_count(float,int,int);
void lens_spectrum_fft(Samples,float*);
void lens_spectrum_bins(std::size_t,std::size_t,unsigned,std::size_t,std::size_t*);
void lens_spectrum_bands(Samples,const Samples*,unsigned,float*,std::size_t);
void* lens_spectrum_motion();
void lens_spectrum_free(void*);
void lens_spectrum_step(void*,Samples,const Samples*,unsigned,float*,std::size_t,float);
}
const char* StyleName(Style s){return s==Style::Pulse?"pulse":s==Style::Blocks?"blocks":"waves";}
int ScalePercent(const widget::Preferences& w){return widget::ScalePercent(w,WindowLimits.defaultWidth);}
widget::Preferences Scaled(widget::Preferences w,int pct){return widget::Scaled(w,pct,WindowLimits.defaultWidth,WindowLimits);}
bool DecodePreferences(const std::string& text,Preferences& p){return lens_spectrum_decode(Text(text),&p);}
bool EncodePreferences(const Preferences& p,std::string& out){return lens_spectrum_encode(&p,To(out));}
LoadedPreferences PreferencesStore::Load(const std::string& path)const{
    LoadedPreferences result;
    const auto io=Port(files_);
    result.state=lens_spectrum_load(&io,Text(path),&result.value);
    return result;
}
bool PreferencesStore::Save(const std::string& path,const Preferences& p){
    const auto io=Port(files_);
    return lens_spectrum_save(&io,Text(path),&p);
}
std::size_t BarCount(float w,int width,int gap){return lens_spectrum_count(w,width,gap);}
void Magnitudes(const std::vector<float>& input,std::vector<float>& out){
    if(&input==&out){out=Magnitudes(input);return;}
    out.resize(FrameSize/2);lens_spectrum_fft(Borrow(input),out.data());
}
std::vector<float> Magnitudes(const std::vector<float>& v){std::vector<float> out;Magnitudes(v,out);return out;}
std::pair<std::size_t,std::size_t> BandBins(std::size_t i,std::size_t n,unsigned rate,std::size_t bins){
    std::size_t edges[2]{};
    lens_spectrum_bins(i,n,rate,bins,edges);
    return {edges[0],edges[1]};
}
std::vector<float> Bands(const std::vector<float>& data,unsigned rate,std::size_t n){
    std::vector<float> out(n);lens_spectrum_bands(Borrow(data),nullptr,rate,out.data(),n);return out;
}
std::vector<float> StereoBands(const std::vector<float>& left,const std::vector<float>& right,unsigned rate,std::size_t n){
    const auto r=Borrow(right);
    std::vector<float> out(n);lens_spectrum_bands(Borrow(left),&r,rate,out.data(),n);return out;
}
Motion::Motion():state_(lens_spectrum_motion()){}
Motion::~Motion(){lens_spectrum_free(state_);}
void Motion::Step(std::vector<float>& shown,const std::vector<float>& bands,float seconds){
    shown.resize(bands.size());
    lens_spectrum_step(state_,Borrow(bands),nullptr,0,shown.data(),shown.size(),seconds);
}
void Motion::Frame(std::vector<float>& shown,const std::vector<float>& left,const std::vector<float>& right,unsigned rate,float seconds){
    const auto r=Borrow(right);
    lens_spectrum_step(state_,Borrow(left),&r,rate,shown.data(),shown.size(),seconds);
}
}

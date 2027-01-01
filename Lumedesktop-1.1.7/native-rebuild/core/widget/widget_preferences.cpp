#include "core/widget/widget_bridge.h"
namespace lume::widget {
using namespace bridge;
extern "C" {
Preferences lens_widget_default(Limits);
bool lens_widget_valid(const Preferences*,Limits);
void lens_widget_clamp(Preferences*,Limits);
int lens_widget_percent(const Preferences*,int);
void lens_widget_scale(Preferences*,int,int,Limits);
bool lens_widget_decode(Str,Preferences*,Limits);
bool lens_widget_encode(const Preferences*,Sink,Limits);
}
Preferences Defaults(Limits l){return lens_widget_default(l);}
bool Valid(const Preferences& p,Limits l){return lens_widget_valid(&p,l);}
Preferences Clamped(Preferences p,Limits l){lens_widget_clamp(&p,l);return p;}
int ScalePercent(const Preferences& p,int base){return lens_widget_percent(&p,base);}
Preferences Scaled(Preferences p,int pct,int base,Limits l){lens_widget_scale(&p,pct,base,l);return p;}
bool Decode(const std::string& text,Preferences& p,Limits l){return lens_widget_decode(Text(text),&p,l);}
bool Encode(const Preferences& p,std::string& out,Limits l){return lens_widget_encode(&p,To(out),l);}
}

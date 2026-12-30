#pragma once
#include "core/dynamic_island/island_model.h"
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

namespace lume::shell {
// A missing clock is never replaced by time since the song was discovered.
// A matching *visible* row supplies a coarse anchor only for that same row.
class CaptionClock final {
    using Media=dynamic_island::Media;
    using Cues=dynamic_island::LyricCues;
    struct Match { double start=0, end=0; };
    static constexpr std::uint64_t GraceMs=1600;
    static constexpr double MaxTime=604800.;
    std::uint64_t session_=0,tick_=0,budget_=0;
    std::string app_,id_;
    std::wstring title_,artist_,line_;
    std::weak_ptr<const std::vector<dynamic_island::LyricCue>> rows_;
    std::optional<Match> match_;
    double position_=0,boundary_=MaxTime;
    bool anchored_=false,running_=false,fromText_=false;

    static std::wstring_view Trim(std::wstring_view text){
        constexpr auto spaces=L" \t\r\n\u00a0\u3000";
        const auto begin=text.find_first_not_of(spaces);
        if(begin==text.npos)return {};
        return text.substr(begin,text.find_last_not_of(spaces)-begin+1);
    }
    static bool Valid(double at){return std::isfinite(at)&&at>=0&&at<=MaxTime;}
    static std::optional<Match> FindUnique(const Cues& rows,std::wstring_view text){
        text=Trim(text);
        if(!rows||text.empty()||text.size()>512)return {};
        std::optional<Match> found;
        for(std::size_t i=0;i<rows->size();++i){
            const auto& cue=(*rows)[i];
            if(Trim(cue.text)!=text)continue;
            if(found||!Valid(cue.start))return {}; // Repeated chorus, no unique timestamp.
            const double next=i+1<rows->size()?(*rows)[i+1].start:
                cue.end>cue.start?cue.end:cue.start+static_cast<double>(GraceMs)/1000.;
            const double end=cue.end>cue.start?std::min(cue.end,next):next;
            if(!Valid(end)||end<=cue.start)return {};
            found=Match{cue.start,end};
        }
        return found;
    }
public:
    void Clear(){*this=CaptionClock{};}
    void Apply(Media& media,Cues cues,std::wstring visible,std::uint64_t nowMs){
        const bool real=media.positionKnown&&!media.estimatedPosition&&Valid(media.position)&&
            (!(media.duration>0)||media.position<=media.duration+.05);
        const auto measured=media.position;
        media.lyrics.reset();media.untimedPreview.reset();
        media.liveLyric.clear();media.liveLyricNext.clear();
        media.position=0;media.positionKnown=false;media.estimatedPosition=false;
        if(!media.available||!media.session||media.id.empty()){Clear();return;}
        if(session_!=media.session||id_!=media.id||app_!=media.app||
           title_!=media.title||artist_!=media.artist||nowMs<tick_){
            Clear();session_=media.session;id_=media.id;app_=media.app;
            title_=media.title;artist_=media.artist;tick_=nowMs;
        }
        const auto delta=nowMs-tick_;
        tick_=nowMs;
        if(cues&&cues->empty())cues.reset();
        if(Trim(visible).empty())visible.clear();
        if(visible.size()>512){
            visible.resize(512);
            if(visible.back()>=0xd800&&visible.back()<=0xdbff)visible.pop_back();
        }
        const bool newRows=rows_.lock()!=cues;
        if(newRows&&fromText_)anchored_=false;
        if(anchored_&&running_&&media.playing){
            if(delta>budget_)anchored_=false;
            else{
                budget_-=delta;
                position_+=static_cast<double>(delta)/1000.;
                if(position_>=boundary_||!Valid(position_))anchored_=false;
            }
        }
        const bool changed=visible!=line_||newRows;
        if(changed){
            rows_=cues;
            line_=visible;
            match_=FindUnique(cues,visible);
        }
        if(real){
            position_=measured;anchored_=true;fromText_=false;
            budget_=GraceMs;boundary_=MaxTime;
        }else if(!visible.empty()){
            // A visible ambiguous or untranslated row is still useful, but
            // cannot pin a seek or certify a timestamp.
            if(!match_)anchored_=false;
            else if(media.duration>0&&match_->start>=media.duration)anchored_=false;
            else if(changed||anchored_){
                if(!anchored_||position_<match_->start||position_>=match_->end){
                    if(changed){position_=match_->start;anchored_=true;}
                    else anchored_=false;
                }
                if(anchored_){
                    boundary_=match_->end;fromText_=true;budget_=GraceMs;
                }
            }
        }
        running_=media.playing;
        if(anchored_&&media.duration>0&&position_>media.duration+.05)anchored_=false;
        if(anchored_){
            media.position=position_;media.positionKnown=true;media.estimatedPosition=!real;
            media.lyrics=std::move(cues);
        }else media.untimedPreview=std::move(cues);
        if(!media.lyrics)media.liveLyric=std::move(visible);
    }
};
} // namespace lume::shell
